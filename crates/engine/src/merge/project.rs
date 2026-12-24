//! A merge project lives on its catalog master. Sources are stable catalog
//! identifiers plus content hashes, never persisted paths or executable actions.
use super::{ByteReader, MergeFinish, MergeKind, parse};
use crate::{EngineError, Result, Session};
use lightcraft_catalog::{MergeProject, PhotoId, Source};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};

fn settings(kind: &MergeKind, finish: &MergeFinish) -> (String, Value) {
    let mut params = json!(finish);
    // Sequence export is a one-time delivery action.
    params["sequence"] = json!(false);
    let mut extend = |options: Value| {
        if let (Value::Object(dst), Value::Object(src)) = (&mut params, options) {
            dst.extend(src);
        }
    };
    let command = match kind {
        MergeKind::Stack { options } => {
            extend(json!(options));
            "merge.stack"
        }
        MergeKind::Hdr { hdr } => {
            extend(json!(hdr));
            "merge.hdr"
        }
        MergeKind::Panorama { pano } => {
            extend(json!(pano));
            "merge.panorama"
        }
        MergeKind::HdrPanorama { hdr, pano, bracket } => {
            extend(json!(hdr));
            extend(json!(pano));
            params["bracket"] = json!(bracket);
            "merge.hdrPanorama"
        }
    };
    (command.into(), params)
}

pub(super) fn capture(
    s: &Session,
    kind: &MergeKind,
    finish: &MergeFinish,
    sources: &[(PhotoId, String)],
    read: ByteReader,
) -> (MergeProject, ByteReader) {
    let (command, params) = settings(kind, finish);
    let mut checks = HashMap::new();
    let sources = sources
        .iter()
        .map(|(id, path)| {
            let hash = s
                .catalog
                .photo(*id)
                .and_then(|p| crate::cmd::missing::stored_hash(p))
                .filter(|h| lightcraft_preview::Hash128::parse(h).is_some())
                .map(str::to_owned);
            if let Some(hash) = &hash {
                checks.insert(path.clone(), hash.clone());
            }
            (*id, hash)
        })
        .collect();
    let checked = move |path: &str| {
        let bytes = read(path)?;
        if let Some(expected) = checks.get(path)
            && lightcraft_preview::hash_bytes(&bytes).to_string() != *expected
        {
            return Err(format!("A merge source changed on disk. Reload the original before starting a new merge: {path}"));
        }
        Ok(bytes)
    };
    (MergeProject { version: 1, command, params, sources }, Arc::new(checked))
}

pub(super) fn import(s: &mut Session, path: &str, project: &MergeProject) -> Result<crate::import::ImportReport> {
    use crate::import::{ImportJob, ImportMode, ImportOptions, commit_prepared};
    let opts = ImportOptions { mode: ImportMode::Add, ..Default::default() };
    let mut job = ImportJob::new(s, opts.clone())?;
    let mut prepared = job.prepare(&[path.to_owned()], &std::sync::atomic::AtomicBool::new(false));
    prepared.merge_project = Some(Arc::new(project.clone()));
    commit_prepared(s, &opts, job.now(), prepared)
}

impl Session {
    /// Resolve sources by ID after moves and library restores. Re-parse and
    /// rebuild only the typed options supported by the original merge type.
    pub fn merge_project(&self, id: PhotoId) -> Result<Value> {
        let p = self
            .catalog
            .photo(id)
            .filter(|p| !p.deleted)
            .and_then(|p| p.merge_project.as_ref())
            .ok_or_else(|| EngineError::Other("Select a master with a saved merge project".into()))?;
        if p.version != 1 || !matches!(p.command.as_str(), "merge.stack" | "merge.hdr" | "merge.panorama" | "merge.hdrPanorama") {
            return Err(EngineError::Other("Unsupported merge project".into()));
        }
        let (kind, finish) = parse(&p.command, &p.params)?;
        let mut ids = Vec::new();
        for (source, expected) in &p.sources {
            let photo = self
                .catalog
                .photo(*source)
                .filter(|p| !p.deleted && matches!(p.source, Source::File { .. }))
                .ok_or_else(|| EngineError::Other(format!("Restore missing merge source {}", source.0)))?;
            if let Some(hash) = expected
                && crate::cmd::missing::stored_hash(photo) != Some(hash.as_str())
            {
                return Err(EngineError::Other(format!("Merge source {} changed since the project was saved", source.0)));
            }
            ids.push(*source);
        }
        self.plan_merge(kind.clone(), finish.clone(), &ids, true)?;
        let (command, params) = settings(&kind, &finish);
        Ok(json!({"id":id,"command":command,"ids":ids,"params":params}))
    }
}
