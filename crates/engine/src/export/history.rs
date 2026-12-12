//! Resumable rendered folder exports. One immutable plan per job and one atomic
//! receipt per attempted output. A receipt is never trusted without re-reading the file.
use super::{Conflict, Destination, DestinationMode, ExportOptions, PreparedExport};
use crate::Session;
use lightcraft_catalog::{OpenedFolder, PhotoId, Source, safe_file};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
};

const ROOT: &str = "Export History";
const PLAN: &str = "job.json";
const MAX_PLAN: u64 = 64 * 1024 * 1024;
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct Input {
    pub(super) id: PhotoId,
    signature: String,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Plan {
    version: u32,
    created: String,
    pub(super) dir: String,
    pub(super) inputs: Vec<Input>,
    pub(super) outputs: Vec<ExportOptions>,
}

pub(super) struct Origin {
    library: OpenedFolder,
    input: Input,
    source: Option<(String, String)>,
}

impl Origin {
    pub(super) fn capture(s: &Session, id: PhotoId) -> Option<Self> {
        let library = s.library.as_ref()?.folder.clone()?;
        let p = s.catalog.photo(id)?;
        let bytes =
            serde_json::to_vec(&(&p.source, &p.file_name, &p.content_hash, p.develop.hash64(), &p.meta, p.rating, p.flag, p.label, &p.captured))
                .ok()?;
        let input = Input { id, signature: lightcraft_preview::hash_bytes(&bytes).to_string() };
        let source = match (&p.source, crate::cmd::missing::stored_hash(p)) {
            (Source::File { path }, Some(hash)) if lightcraft_preview::Hash128::parse(hash).is_some() => Some((path.clone(), hash.to_owned())),
            _ => None,
        };
        Some(Self { library, input, source })
    }
}

#[derive(Serialize, Deserialize)]
struct Summary {
    written: usize,
    verified: usize,
    failed: usize,
    cancelled: bool,
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    file: String,
    bytes: u64,
    digest: String,
}

pub(super) struct Job {
    folder: OpenedFolder,
    pub(super) id: String,
    inputs: usize,
    resumed: bool,
}

fn ordinary_dir(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(()),
        _ => Err("Expected a regular export history folder".into()),
    }
}

fn read<T: serde::de::DeserializeOwned>(path: &Path, max: u64) -> Result<T> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
        return Err("Missing or invalid export record".into());
    }
    let bytes = crate::read_file::read_regular(path, max).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

fn supported(opt: &ExportOptions) -> bool {
    opt.format.is_rendered()
        && opt.destination_mode == DestinationMode::SpecificFolder
        && opt.conflict == Conflict::Unique
        && !opt.add_to_photos
        && !opt.watermark.as_ref().is_some_and(|w| !w.image.is_empty())
        && !opt.subfolder.contains(['{', '}', '/', '\\'])
        && super::clean_subfolder(&opt.subfolder) == opt.subfolder
}

fn root(library: &OpenedFolder) -> Result<PathBuf> {
    library.check().map_err(|e| e.to_string())?;
    let root = library.path().join(ROOT);
    if root.try_exists().map_err(|e| e.to_string())? {
        ordinary_dir(&root)?;
    }
    Ok(root)
}

fn absolute(dir: &str) -> Result<String> {
    std::path::absolute(dir).map_err(|e| e.to_string())?.into_os_string().into_string().map_err(|_| "Invalid output path".into())
}

fn allowed_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit())
}

pub(super) fn load(s: &Session, id: &str, dir: &str) -> Result<(Job, Plan)> {
    if !allowed_id(id) {
        return Err("Invalid export record ID".into());
    }
    let library = s.library.as_ref().and_then(|l| l.folder.as_ref()).ok_or("Open the original desktop library")?;
    let path = root(library)?.join(id);
    ordinary_dir(&path)?;
    let plan: Plan = read(&path.join(PLAN), MAX_PLAN)?;
    if plan.version != 1 || plan.inputs.is_empty() || plan.outputs.is_empty() || plan.outputs.iter().any(|o| !supported(o)) {
        return Err("Unsupported export record".into());
    }
    if absolute(dir)? != plan.dir {
        return Err("Choose the original export destination".into());
    }
    for o in &plan.outputs {
        ExportOptions::validate("app.export", &o.to_json()).map_err(|e| e.to_string())?;
        super::variants::check_folder(dir, &o.subfolder)?;
    }
    let job = Job { folder: OpenedFolder::at(&path).map_err(|e| e.to_string())?, id: id.into(), inputs: plan.inputs.len(), resumed: true };
    Ok((job, plan))
}

/// Return job descriptions, without following any of their recorded output paths.
pub fn records(s: &Session) -> Result<Value> {
    let Some(library) = s.library.as_ref().and_then(|l| l.folder.as_ref()) else {
        return Ok(json!({"available":false,"jobs":[]}));
    };
    let path = root(library)?;
    let mut jobs = Vec::new();
    let mut unreadable = 0;
    if path.try_exists().map_err(|e| e.to_string())? {
        for item in fs::read_dir(path).map_err(|e| e.to_string())? {
            let item = item.map_err(|e| e.to_string())?;
            let id = item.file_name().to_string_lossy().into_owned();
            if !allowed_id(&id) || !item.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let Ok(plan) = read::<Plan>(&item.path().join(PLAN), MAX_PLAN) else {
                unreadable += 1;
                continue;
            };
            let last = read::<Summary>(&item.path().join("last.json"), 4096).ok();
            jobs.push(json!({"last":last,"id":id,"created":plan.created,"dir":plan.dir,"photos":plan.inputs.len(),"outputs":plan.outputs.len(),
                "total":plan.inputs.len().saturating_mul(plan.outputs.len())}));
        }
    }
    jobs.sort_by(|a, b| b["id"].as_str().cmp(&a["id"].as_str()));
    Ok(json!({"available":true,"jobs":jobs,"unreadable":unreadable}))
}

impl Job {
    pub(super) fn begin(to: &Destination, items: &[PreparedExport], outputs: Vec<ExportOptions>) -> Result<Option<Self>> {
        let Some(origin) = items.first().and_then(|p| p.origin.as_ref()) else { return Ok(None) };
        if to.exact.is_some() || to.dir.trim().is_empty() || outputs.iter().any(|o| !supported(o)) {
            return Ok(None);
        }
        let inputs = items
            .iter()
            .map(|p| p.origin.as_ref().map(|o| o.input.clone()).ok_or("No original library"))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let plan = Plan { version: 1, created: crate::import::system_clock(), dir: absolute(&to.dir)?, inputs, outputs };
        let data = serde_json::to_vec(&plan).map_err(|e| e.to_string())?;
        if data.len() as u64 > MAX_PLAN {
            return Err("Export plan too large to record".into());
        }
        let root = root(&origin.library)?;
        if !root.try_exists().map_err(|e| e.to_string())? {
            fs::create_dir(&root).map_err(|e| e.to_string())?;
        }
        ordinary_dir(&root)?;
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos();
        let id = format!("{nanos:032x}");
        let path = root.join(&id);
        fs::create_dir(&path).map_err(|e| e.to_string())?;
        let folder = OpenedFolder::at(&path).map_err(|e| e.to_string())?;
        safe_file::write_new(&path.join(PLAN), &data).map_err(|e| e.to_string())?;
        Ok(Some(Self { folder, id, inputs: items.len(), resumed: false }))
    }

    pub(super) fn check_inputs(&self, plan: &Plan, items: &[PreparedExport]) -> Result<()> {
        for (item, expected) in items.iter().zip(&plan.inputs) {
            let Some(origin) = &item.origin else {
                return Err("No original library".into());
            };
            if &origin.input != expected {
                return Err("Source settings or metadata changed. Start a new export.".into());
            }
        }
        Ok(())
    }

    pub(super) fn finish(&self, rows: &[Value], cancelled: bool) -> Result<()> {
        self.folder.check().map_err(|e| e.to_string())?;
        let verified = rows.iter().filter(|v| v["verified"] == true).count();
        let failed = rows.iter().filter(|v| v.get("error").is_some()).count();
        let summary = Summary { written: rows.len().saturating_sub(verified + failed), verified, failed, cancelled };
        let bytes = serde_json::to_vec(&summary).map_err(|e| e.to_string())?;
        safe_file::write_atomic(&self.folder.path().join("last.json"), &bytes).map_err(|e| e.to_string())
    }

    fn receipt(&self, variant: usize, index: usize) -> PathBuf {
        self.folder.path().join(format!("{variant}-{index}.json"))
    }

    fn verified(&self, to: &Destination, opt: &ExportOptions, index: usize, variant: usize) -> Option<Value> {
        if !self.resumed {
            return None;
        }
        let entry: Receipt = read(&self.receipt(variant, index), 65536).ok()?;
        let name = Path::new(&entry.file);
        if name.file_name()?.to_str()? != entry.file || entry.file.contains(['/', '\\', ':']) {
            return None;
        }
        let path = Path::new(&to.dir).join(&opt.subfolder).join(name);
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() != entry.bytes || crate::cmd::missing::file_hash(path.to_str()?)? != entry.digest {
            return None;
        }
        Some(json!({"path":path,"bytes":entry.bytes,"verified":true,"skipped":path}))
    }

    fn record(&self, variant: usize, index: usize, path: &str, bytes: &[u8]) -> Result<()> {
        self.folder.check().map_err(|e| e.to_string())?;
        let file = Path::new(path).file_name().and_then(|s| s.to_str()).ok_or("Missing export file name")?.to_owned();
        let receipt = Receipt { file, bytes: bytes.len() as u64, digest: lightcraft_preview::hash_bytes(bytes).to_string() };
        safe_file::write_atomic(&self.receipt(variant, index), &serde_json::to_vec(&receipt).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }
}

pub(super) struct Delivery<'a> {
    pub job: &'a Job,
    pub variant: usize,
    pub destination: &'a Destination,
    pub options: &'a ExportOptions,
}

impl Delivery<'_> {
    pub fn run(
        &self,
        items: Vec<PreparedExport>,
        write: &mut dyn FnMut(&str, &[u8]) -> Result<()>,
        exists: &dyn Fn(&str) -> bool,
        stop: bool,
        progress: &mut dyn FnMut(usize, &str) -> bool,
    ) -> Result<Vec<Value>> {
        self.job.folder.check().map_err(|e| e.to_string())?;
        let mut pending = Vec::new();
        let mut positions = Vec::new();
        let mut outcomes = vec![None; items.len()];
        for (i, item) in items.into_iter().enumerate() {
            if self.job.resumed {
                if !progress(i - pending.len(), &item.file_name) {
                    return Ok(outcomes.into_iter().flatten().collect());
                }
                if let Some(mut row) = self.job.verified(self.destination, self.options, i, self.variant) {
                    row["position"] = json!(self.variant * self.job.inputs + i);
                    row["job"] = json!(self.job.id);
                    outcomes[i] = Some(row);
                    continue;
                }
                if let Some((path, hash)) = item.origin.as_ref().and_then(|o| o.source.as_ref())
                    && crate::cmd::missing::file_hash(path).as_ref() != Some(hash)
                {
                    return Err("An original is missing or changed. Reconnect it or start a new export.".into());
                }
            }
            positions.push(i);
            pending.push(item);
        }
        let verified = outcomes.len() - pending.len();
        let current = Cell::new(0);
        let mut next = |i: usize, name: &str| {
            current.set(positions[i]);
            progress(verified + i, name)
        };
        let mut save = |path: &str, bytes: &[u8]| {
            self.job.record(self.variant, current.get(), path, bytes)?;
            write(path, bytes)
        };
        let results = super::batch::run_unrecorded(pending, self.options, self.destination, &mut save, exists, stop, &mut next)?;
        for (index, row) in positions.into_iter().zip(results) {
            outcomes[index] = Some(row);
        }
        let mut files = Vec::new();
        for (i, entry) in outcomes.into_iter().enumerate() {
            if let Some(mut entry) = entry {
                entry["job"] = json!(self.job.id);
                entry["position"] = json!(self.variant * self.job.inputs + i);
                files.push(entry);
            }
        }
        Ok(files)
    }
}
