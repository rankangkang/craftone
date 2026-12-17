//! Auto Settings has one target policy, estimator and undo path. A window
//! takes the plan to a worker; command-line callers run it on the calling thread.
use super::{bad, names_photos};
use crate::{
    EngineError, Result, Session,
    activity::TaskHandle,
    media::{DecodedSource, SourceLevel, SourceRef, source_identity},
};
use lightcraft_catalog::{Op, PhotoId};
use lightcraft_develop::DevelopSettings;
use lightcraft_pipeline::{
    SourceInfo,
    auto::{AutoTone, apply_tone, estimate_tone},
};
use lightcraft_preview::Hash128;
use serde_json::{Value, json};
use std::sync::Arc;

pub const COMMAND: &str = "develop.auto";

struct Target {
    id: PhotoId,
    before: Arc<DevelopSettings>,
    source: Hash128,
    profile: u64,
}

impl Target {
    fn changed(&self, s: &Session) -> bool {
        s.catalog.photo(self.id).is_none_or(|p| {
            p.develop != self.before || source_identity(p) != self.source || s.media.camera_profile_salt(&p.develop.profile.id) != self.profile
        })
    }
}

struct Input {
    target: Target,
    reader: SourceRef,
    level: SourceLevel,
    info: SourceInfo,
}

struct Request {
    journal: Option<Value>,
    library: u64,
    commits: u64,
    interaction: Option<u64>,
    suggest_color: bool,
}

/// Owns the source references for this selection. The worker never borrows the session.
pub struct Prepared {
    request: Request,
    inputs: Vec<Input>,
}

/// Only small per-photo results cross back to the main thread, even for tight crops of large originals.
pub struct Completed {
    request: Request,
    changes: Vec<(Target, AutoTone)>,
    skipped: Vec<Value>,
    learned: Vec<(PhotoId, (f64, f64))>,
    progress: Option<TaskHandle>,
}

/// The same command gate is used before scheduling work and at synchronous dispatch.
pub fn prepare(s: &mut Session, params: &Value) -> Result<Prepared> {
    let spec = s.checked_command(COMMAND, params)?;
    let mut job = plan(s, params)?;
    if spec.journal {
        // The user may select a different photo before this command is recorded.
        // Replaying it must not transfer the edit (or change its color policy).
        job.request.journal = Some(if names_photos(params) {
            params.clone()
        } else {
            let ids: Vec<_> = job.inputs.iter().map(|i| i.target.id).collect();
            json!({"ids":ids, "colorPolicy":if job.request.suggest_color {"suggest"} else {"preserve"}})
        });
    }
    Ok(job)
}

fn plan(s: &mut Session, params: &Value) -> Result<Prepared> {
    if !params.is_null() && !params.is_object() {
        return Err(bad(COMMAND, "expected an object of Auto settings"));
    }
    let suggest_color = match params.get("colorPolicy") {
        None => names_photos(params),
        Some(v) if v == "preserve" => false,
        Some(v) if v == "suggest" => true,
        _ => return Err(bad(COMMAND, "colorPolicy must be preserve or suggest")),
    };
    let mut ids = s.targets(params).map_err(|e| match e {
        EngineError::BadParams { msg, .. } => bad(COMMAND, msg),
        other => other,
    })?;
    if ids.is_empty() {
        return Err(bad(COMMAND, "`ids` names no photos"));
    }
    // A repeated id must not introduce a second history entry for one edit.
    let mut seen = std::collections::HashSet::new();
    ids.retain(|id| seen.insert(*id));
    let mut inputs = Vec::with_capacity(ids.len());
    for id in ids {
        let photo = s.catalog.photo(id).ok_or_else(|| bad(COMMAND, format!("no such photo: {}", id.0)))?;
        let level = SourceLevel::for_analysis(photo, &photo.develop);
        let target = Target {
            id,
            before: photo.develop.clone(),
            source: source_identity(photo),
            profile: s.media.camera_profile_salt(&photo.develop.profile.id),
        };
        inputs.push(Input { target, level, info: s.source_info(id), reader: s.media.source_ref(photo, level) });
    }
    Ok(Prepared {
        request: Request { journal: None, library: s.library_generation(), commits: s.commits(), interaction: s.interaction_serial(), suggest_color },
        inputs,
    })
}

fn check_cancel(progress: Option<&TaskHandle>) -> Result<()> {
    if progress.is_some_and(TaskHandle::is_cancelled) {
        return Err(EngineError::Cancelled("Auto Settings cancelled".into()));
    }
    Ok(())
}

impl Prepared {
    pub fn photo_count(&self) -> usize {
        self.inputs.len()
    }

    pub fn run(self, progress: Option<TaskHandle>) -> Result<Completed> {
        self.analyze(progress, |_, _, _| {})
    }

    fn analyze(self, progress: Option<TaskHandle>, mut cache: impl FnMut(PhotoId, SourceLevel, DecodedSource)) -> Result<Completed> {
        let total = self.inputs.len() as u64;
        let mut changes = Vec::new();
        let mut skipped = Vec::new();
        let mut learned = Vec::new();
        let mut failure = None;
        for (index, Input { target, reader, level, info }) in self.inputs.into_iter().enumerate() {
            check_cancel(progress.as_ref())?;
            let id = target.id;
            match reader.load_source() {
                Err(e) => {
                    failure.get_or_insert(e);
                    skipped.push(json!({"photo":id,"reason":"unavailable"}));
                }
                Ok(src) => {
                    let positive = lightcraft_pipeline::negative::positive(&src.image, &target.before);
                    if let Some(tone) = estimate_tone(&positive, &src.info_or(info), &target.before) {
                        if let Some(wb) = src.info.as_ref().and_then(Session::decoded_as_shot_wb) {
                            learned.push((id, wb));
                        }
                        changes.push((target, tone));
                    } else {
                        failure.get_or_insert_with(|| "No measurable light in this crop. Settings unchanged.".into());
                        skipped.push(json!({"photo":id,"reason":"noLight"}));
                    }
                    cache(id, level, src);
                }
            }
            if let Some(p) = &progress {
                p.progress(index as u64 + 1, total);
            }
        }
        check_cancel(progress.as_ref())?;
        if changes.is_empty()
            && let Some(error) = failure
        {
            return Err(bad(COMMAND, error));
        }
        Ok(Completed { request: self.request, changes, skipped, learned, progress })
    }
}

impl Completed {
    /// A worker finishes outside Session::execute. Use the same journal, save,
    /// sidecar and queue handling, exactly once. Do not retarget a changed selection.
    pub fn finish(mut self, s: &mut Session) -> Result<Value> {
        let params = self.request.journal.take();
        let result = s.run_command(COMMAND, params.as_ref(), |s| self.apply(s));
        s.start_waiting();
        result
    }

    fn apply(self, s: &mut Session) -> Result<Value> {
        let Self { request, changes, skipped, learned, progress } = self;
        if let Some(p) = &progress {
            p.set_cancellable(false);
        }
        check_cancel(progress.as_ref())?;
        if s.library_generation() != request.library
            || s.commits() != request.commits
            || s.interaction_serial() != request.interaction
            || changes.iter().any(|(target, _)| target.changed(s))
        {
            return Err(bad(COMMAND, "Auto Settings was not applied because the library changed; try again"));
        }
        let mut result = json!(changes.first().map(|(_, tone)| tone));
        let mut ops = Vec::new();
        for (target, tone) in changes {
            let mut next = (*target.before).clone();
            apply_tone(&mut next, tone);
            if request.suggest_color {
                next.color.saturation = tone.saturation;
                next.color.vibrance = tone.vibrance;
            }
            if next != *target.before {
                ops.push(s.develop_op(target.id, next, "Auto").ok_or_else(|| bad(COMMAND, "missing Auto target"))?);
            }
        }
        for (id, wb) in learned {
            s.record_as_shot_wb(id, wb);
        }
        result["changed"] = json!(ops.len());
        result["skipped"] = json!(skipped);
        if !ops.is_empty() {
            s.commit("Auto", Op::Batch { ops })?;
        }
        Ok(result)
    }
}

/// Already inside Session::execute: keep the synchronous source cache warm as each decode finishes.
pub(super) fn execute(s: &mut Session, params: &Value) -> Result<Value> {
    plan(s, params)?.analyze(None, |id, level, src| s.media.insert_source(id, level, src))?.apply(s)
}
