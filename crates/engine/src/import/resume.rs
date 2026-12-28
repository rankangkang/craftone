//! Crash-resilient copy-import jobs: one versioned, atomically written manifest in the
//! library folder, with a receipt for every copied file. A receipt is never trusted without
//! re-reading the destination file, and resuming never overwrites an existing destination.

use super::job::{Prepared, PreparedItem, ReadyFile};
use super::types::{ImportMode, ImportOptions, OnDeleted, Organize};
use crate::Session;
use lightcraft_catalog::{MediaKind, Photo, PhotoId, Source, safe_file};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

const MANIFEST_FILE: &str = "import-jobs.json";
const MANIFEST_VERSION: u32 = 1;
const MAX_JOBS: usize = 20;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;

type JobResult<T> = std::result::Result<T, String>;

static MANIFEST_LOCK: Mutex<()> = Mutex::new(());
static JOB_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum JobStatus {
    #[default]
    Running,
    Interrupted,
    Completed,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemState {
    #[default]
    Pending,
    Copied,
    Cataloged,
    Skipped,
    Failed,
}

/// One source file in a copy import. `source_hash` is the lowercase SHA-256 and `source_len` the
/// byte length of the verified destination copy once it exists.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyImportItem {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub destination: Option<String>,
    #[serde(default, alias = "sourceHash")]
    pub source_hash: Option<String>,
    #[serde(default, alias = "sourceLen")]
    pub source_len: Option<u64>,
    #[serde(default)]
    pub state: ItemState,
    #[serde(default, alias = "photoId")]
    pub photo_id: Option<u64>,
    #[serde(default)]
    pub error: Option<String>,
}

/// A persisted copy-import job with the options needed to finish it after a restart.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CopyImportJob {
    #[serde(default)]
    pub id: String,
    #[serde(default, alias = "createdAt")]
    pub created_at: String,
    #[serde(default)]
    pub status: JobStatus,
    #[serde(default)]
    pub destination: String,
    #[serde(default = "default_organize")]
    pub organize: String,
    #[serde(default)]
    pub rename: Option<String>,
    #[serde(default)]
    pub album: Option<u64>,
    #[serde(default)]
    pub preset: Option<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub dng: bool,
    #[serde(default)]
    pub items: Vec<CopyImportItem>,
}

fn default_organize() -> String {
    "date".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Manifest {
    version: u32,
    #[serde(default)]
    jobs: Vec<CopyImportJob>,
}

#[derive(Deserialize)]
struct VersionProbe {
    version: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum VerifyAction {
    AlreadyDone,
    CatalogExisting,
    CopyNew,
    Failed,
    Skipped,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyItem {
    pub index: usize,
    pub source: String,
    pub destination: Option<String>,
    pub state: ItemState,
    pub action: VerifyAction,
    pub ok: bool,
    pub tampered: bool,
    pub photo_id: Option<u64>,
    pub error: Option<String>,
    #[serde(skip)]
    source_hash: Option<String>,
    #[serde(skip)]
    source_len: Option<u64>,
}

/// Read-only verification of a persisted copy-import job.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyReport {
    pub job_id: String,
    pub status: JobStatus,
    pub total: usize,
    pub cataloged: usize,
    pub copied: usize,
    pub pending: usize,
    pub skipped: usize,
    pub failed: usize,
    pub tampered: usize,
    pub already_done: usize,
    pub ready_existing: usize,
    pub ready_copy: usize,
    pub cataloged_existing: usize,
    pub copied_new: usize,
    pub items: Vec<VerifyItem>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeFailure {
    pub source: String,
    pub error: String,
}

/// The outcome of `library.resumeImport`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeReport {
    pub job_id: String,
    pub resumed: usize,
    pub cataloged_existing: usize,
    pub copied_new: usize,
    pub already_done: usize,
    pub failed: usize,
    pub status: JobStatus,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<ResumeFailure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification: Option<VerifyReport>,
}

#[derive(Clone, Debug)]
pub(super) enum CommitUpdate {
    Cataloged { source: String, destination: String, photo_id: u64 },
    Skipped { source: String, photo_id: Option<u64>, reason: String },
    Failed { source: String, error: String },
}

impl CommitUpdate {
    fn source(&self) -> &str {
        match self {
            Self::Cataloged { source, .. } | Self::Skipped { source, .. } | Self::Failed { source, .. } => source,
        }
    }
}

/// Collects batch outcomes for on-disk Copy imports without adding branches to `commit_prepared`.
pub(super) struct CommitJournal {
    updates: Option<Vec<CommitUpdate>>,
}

impl CommitJournal {
    pub(super) fn new(s: &Session, opts: &ImportOptions) -> Self {
        let tracked = opts.mode == ImportMode::Copy && disk_library(s).is_some();
        Self { updates: tracked.then(Vec::new) }
    }

    pub(super) fn cataloged(&mut self, source: &str, destination: &str, photo_id: u64) {
        if let Some(updates) = &mut self.updates {
            updates.push(CommitUpdate::Cataloged { source: source.to_string(), destination: destination.to_string(), photo_id });
        }
    }

    pub(super) fn duplicate(&mut self, source: &str, photo_id: Option<u64>, reason: &str) {
        if let Some(updates) = &mut self.updates {
            updates.push(CommitUpdate::Skipped { source: source.to_string(), photo_id, reason: reason.to_string() });
        }
    }

    pub(super) fn failed(&mut self, source: &str, error: &str) {
        if let Some(updates) = &mut self.updates {
            updates.push(CommitUpdate::Failed { source: source.to_string(), error: error.to_string() });
        }
    }

    pub(super) fn kept(&mut self, source: &str, reason: &str) {
        if let Some(updates) = &mut self.updates {
            updates.push(CommitUpdate::Skipped { source: source.to_string(), photo_id: None, reason: reason.to_string() });
        }
    }

    pub(super) fn finish(&self, s: &Session, opts: &ImportOptions) -> JobResult<()> {
        if let Some(updates) = &self.updates {
            record_commit_updates(s, opts, updates)?;
        }
        Ok(())
    }

    pub(super) fn failed_commit(&self, s: &Session, opts: &ImportOptions) {
        if self.updates.is_some() {
            record_commit_failure(s, opts);
        }
    }
}

#[derive(Clone, Debug)]
enum PreparedOutcome {
    Copied { source: String, destination: String, hash: Option<String>, len: Option<u64> },
    Skipped { source: String, photo_id: Option<u64>, reason: String },
    Failed { source: String, error: String },
}

fn manifest_path(dir: &Path) -> PathBuf {
    dir.join(MANIFEST_FILE)
}

fn disk_library(s: &Session) -> Option<&crate::library::Library> {
    s.library.as_ref().filter(|lib| lib.on_disk)
}

fn check_library_folder(lib: &crate::library::Library) -> JobResult<()> {
    if let Some(folder) = &lib.folder {
        folder.check().map_err(|e| format!("The library folder is no longer available: {e}"))?;
    }
    Ok(())
}

fn lock_manifest() -> std::sync::MutexGuard<'static, ()> {
    MANIFEST_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn validate_manifest(manifest: &Manifest) -> JobResult<()> {
    if manifest.jobs.iter().any(|job| {
        job.id.is_empty()
            || job.created_at.is_empty()
            || job.destination.is_empty()
            || parse_organize(&job.organize).is_none()
            || job.items.iter().any(|item| item.source.is_empty())
    }) {
        return Err("The import job manifest contains an invalid job record; it was left untouched.".into());
    }
    Ok(())
}

fn load_manifest_at(dir: &Path) -> JobResult<Manifest> {
    let path = manifest_path(dir);
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Manifest { version: MANIFEST_VERSION, jobs: Vec::new() }),
        Err(e) => return Err(format!("Can't inspect {}: {e}", path.display())),
    };
    if !meta.is_file() {
        return Err(format!("{} is not a regular import job manifest", path.display()));
    }
    let bytes = crate::read_file::read_regular(&path, MAX_MANIFEST_BYTES).map_err(|e| format!("Can't read {}: {e}", path.display()))?;
    let probe: VersionProbe = serde_json::from_slice(&bytes).map_err(|e| format!("The import job manifest {} is damaged: {e}", path.display()))?;
    if probe.version > MANIFEST_VERSION {
        return Err(format!(
            "The import job manifest uses schema version {}; this app supports version {MANIFEST_VERSION}. The file was left untouched.",
            probe.version
        ));
    }
    if probe.version != MANIFEST_VERSION {
        return Err(format!(
            "Unsupported import job manifest schema version {}; this app supports version {MANIFEST_VERSION}. The file was left untouched.",
            probe.version
        ));
    }
    let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|e| format!("The import job manifest {} is damaged: {e}", path.display()))?;
    if manifest.version != MANIFEST_VERSION {
        return Err(format!(
            "Unsupported import job manifest schema version {}; this app supports version {MANIFEST_VERSION}. The file was left untouched.",
            manifest.version
        ));
    }
    validate_manifest(&manifest)?;
    Ok(manifest)
}

fn prune_finished_jobs(jobs: &mut Vec<CopyImportJob>) {
    while jobs.len() > MAX_JOBS {
        let Some(index) = jobs.iter().position(|job| matches!(job.status, JobStatus::Completed | JobStatus::Failed)) else {
            break;
        };
        jobs.remove(index);
    }
}

fn save_manifest_at(dir: &Path, manifest: &mut Manifest) -> JobResult<()> {
    prune_finished_jobs(&mut manifest.jobs);
    let bytes = serde_json::to_vec(manifest).map_err(|e| format!("Can't encode the import job manifest: {e}"))?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("The import job manifest is too large to save".into());
    }
    let path = manifest_path(dir);
    safe_file::write_atomic(&path, &bytes).map_err(|e| format!("Can't write {}: {e}", path.display()))
}

fn with_manifest<T>(dir: &Path, change: impl FnOnce(&mut Manifest) -> JobResult<(bool, T)>) -> JobResult<T> {
    let _guard = lock_manifest();
    let mut manifest = load_manifest_at(dir)?;
    let (dirty, result) = change(&mut manifest)?;
    if dirty {
        save_manifest_at(dir, &mut manifest)?;
    }
    Ok(result)
}

fn new_job_id() -> String {
    let sequence = JOB_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|duration| duration.as_nanos()).unwrap_or(0);
    format!("{nanos:032x}{sequence:016x}")
}

fn absolute_path(path: &Path) -> String {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()).to_string_lossy().into_owned()
}

fn organize_name(organize: &Organize) -> String {
    match organize {
        Organize::ByDay => "date".into(),
        Organize::ByMonth => "month".into(),
        Organize::Flat => "flat".into(),
        Organize::Template(template) => template.clone(),
    }
}

fn parse_organize(organize: &str) -> Option<Organize> {
    match organize {
        "ByDay" => Some(Organize::ByDay),
        "ByMonth" => Some(Organize::ByMonth),
        "Flat" => Some(Organize::Flat),
        value => Organize::parse(value),
    }
}

fn same_path(a: &str, b: &str) -> bool {
    crate::import_move::compare_key(Path::new(a)) == crate::import_move::compare_key(Path::new(b))
}

fn within(root: &Path, path: &Path) -> bool {
    crate::import_move::compare_key(path).starts_with(crate::import_move::compare_key(root))
}

fn copy_root(s: &Session, opts: &ImportOptions) -> Option<PathBuf> {
    opts.destination
        .as_deref()
        .filter(|destination| !destination.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| disk_library(s).map(|lib| lib.dir.join("Originals")))
}

/// Create and persist a running copy-import job before any file is copied.
pub(super) fn begin_job(s: &Session, opts: &ImportOptions, root: &Path, created_at: &str) -> JobResult<String> {
    let lib = disk_library(s).ok_or("Copy import jobs need an open library on disk")?;
    check_library_folder(lib)?;
    let job = CopyImportJob {
        id: new_job_id(),
        created_at: created_at.to_string(),
        status: JobStatus::Running,
        destination: absolute_path(root),
        organize: organize_name(&opts.organize),
        rename: opts.rename.clone().filter(|name| !name.trim().is_empty()),
        album: None,
        preset: opts.preset.as_ref().map(|preset| preset.id.clone()),
        keywords: opts.keywords.clone(),
        dng: opts.convert_dng,
        items: Vec::new(),
    };
    let id = job.id.clone();
    with_manifest(&lib.dir, |manifest| {
        manifest.jobs.push(job);
        Ok((true, id))
    })
}

/// Record every file an expanded copy import will process before copying begins.
pub(super) fn note_sources(dir: &Path, job_id: &str, files: &[String]) -> JobResult<()> {
    if files.is_empty() {
        return Ok(());
    }
    with_manifest(dir, |manifest| {
        let job = manifest.jobs.iter_mut().find(|job| job.id == job_id).ok_or_else(|| format!("Import job {job_id} is no longer in the manifest"))?;
        let mut changed = false;
        for file in files {
            if file.is_empty() || job.items.iter().any(|item| same_path(&item.source, file)) {
                continue;
            }
            job.items.push(CopyImportItem {
                source: file.clone(),
                destination: None,
                source_hash: None,
                source_len: None,
                state: ItemState::Pending,
                photo_id: None,
                error: None,
            });
            changed = true;
        }
        if changed && job.status != JobStatus::Running {
            job.status = JobStatus::Running;
        }
        Ok((changed, ()))
    })
}

/// Store the digest and size of pending sources before their transfers start.
pub(super) fn note_source_facts(dir: &Path, job_id: &str, facts: &[(String, Option<String>, u64)]) -> JobResult<()> {
    if facts.is_empty() {
        return Ok(());
    }
    with_manifest(dir, |manifest| {
        let job = manifest.jobs.iter_mut().find(|job| job.id == job_id).ok_or_else(|| format!("Import job {job_id} is no longer in the manifest"))?;
        let mut changed = false;
        for (source, hash, len) in facts {
            let Some(item) = job.items.iter_mut().find(|item| same_path(&item.source, source)) else { continue };
            if item.state != ItemState::Pending {
                continue;
            }
            let next_len = Some(*len);
            if item.source_hash != *hash || item.source_len != next_len {
                item.source_hash = hash.clone();
                item.source_len = next_len;
                changed = true;
            }
        }
        Ok((changed, ()))
    })
}

/// Record the planned target of each pending transfer before copying so a crash mid-copy can
/// verify and reuse a completed destination without copying it again.
pub(super) fn note_planned_destinations(dir: &Path, job_id: &str, planned: &[(String, String)]) -> JobResult<()> {
    if planned.is_empty() {
        return Ok(());
    }
    with_manifest(dir, |manifest| {
        let job = manifest.jobs.iter_mut().find(|job| job.id == job_id).ok_or_else(|| format!("Import job {job_id} is no longer in the manifest"))?;
        let mut changed = false;
        for (source, destination) in planned {
            let Some(item) = job.items.iter_mut().find(|item| same_path(&item.source, source)) else { continue };
            if item.state == ItemState::Pending && item.destination.as_deref() != Some(destination) {
                item.destination = Some(destination.clone());
                changed = true;
            }
        }
        Ok((changed, ()))
    })
}

fn converted_dng(source: &str, destination: &str, format: &str) -> bool {
    format.eq_ignore_ascii_case("DNG")
        && Path::new(destination).extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("dng"))
        && Path::new(source).extension().and_then(|ext| ext.to_str()).is_none_or(|ext| !ext.eq_ignore_ascii_case("dng"))
}

fn is_sha256(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn sha256_file(path: &str) -> Option<String> {
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    lightcraft_denoise_core::hash::sha256_file(Path::new(path)).ok()
}

fn ready_receipt(ready: &ReadyFile) -> (Option<String>, Option<u64>) {
    let actual_len = fs::metadata(&ready.stored).ok().filter(|meta| meta.is_file()).map(|meta| meta.len());
    let hash = sha256_file(&ready.stored);
    let len = actual_len.or_else(|| Some(ready.info.file_size).filter(|len| *len > 0));
    (hash, len)
}

fn prepared_outcomes(items: &[PreparedItem]) -> Vec<PreparedOutcome> {
    items
        .iter()
        .filter_map(|item| match item {
            PreparedItem::Ready(ready) => {
                let (hash, len) = ready_receipt(ready);
                Some(PreparedOutcome::Copied { source: ready.path.clone(), destination: ready.stored.clone(), hash, len })
            }
            PreparedItem::Duplicate { path, existing, reason, .. } => {
                Some(PreparedOutcome::Skipped { source: path.clone(), photo_id: existing.map(|id| id.0), reason: (*reason).to_string() })
            }
            PreparedItem::Failed(path, error) => Some(PreparedOutcome::Failed { source: path.clone(), error: error.clone() }),
            PreparedItem::Kept(kept) => Some(PreparedOutcome::Skipped { source: kept.path.clone(), photo_id: None, reason: kept.reason.clone() }),
            PreparedItem::Promote(..) => None,
        })
        .collect()
}

/// Flush the batch's delivery receipts into the persisted job.
pub(super) fn note_prepared(dir: &Path, job_id: &str, items: &[PreparedItem]) -> JobResult<()> {
    let outcomes = prepared_outcomes(items);
    if outcomes.is_empty() {
        return Ok(());
    }
    with_manifest(dir, |manifest| {
        let job = manifest.jobs.iter_mut().find(|job| job.id == job_id).ok_or_else(|| format!("Import job {job_id} is no longer in the manifest"))?;
        let mut changed = false;
        for outcome in outcomes {
            match outcome {
                PreparedOutcome::Copied { source, destination, hash, len } => {
                    let Some(item) = job.items.iter_mut().find(|item| same_path(&item.source, &source)) else { continue };
                    if !matches!(item.state, ItemState::Pending | ItemState::Copied) {
                        continue;
                    }
                    let next = (Some(destination), hash, len, ItemState::Copied, None);
                    if item.destination != next.0 || item.source_hash != next.1 || item.source_len != next.2 || item.state != next.3 {
                        item.destination = next.0;
                        item.source_hash = next.1;
                        item.source_len = next.2;
                        item.state = next.3;
                        item.error = next.4;
                        changed = true;
                    }
                }
                PreparedOutcome::Skipped { source, photo_id, reason } => {
                    let Some(item) = job.items.iter_mut().find(|item| same_path(&item.source, &source)) else { continue };
                    if item.state != ItemState::Pending {
                        continue;
                    }
                    item.state = ItemState::Skipped;
                    item.photo_id = photo_id;
                    item.error = Some(reason);
                    changed = true;
                }
                PreparedOutcome::Failed { source, error } => {
                    let Some(item) = job.items.iter_mut().find(|item| same_path(&item.source, &source)) else { continue };
                    if item.state != ItemState::Pending {
                        continue;
                    }
                    item.state = ItemState::Failed;
                    item.error = Some(error);
                    changed = true;
                }
            }
        }
        Ok((changed, ()))
    })
}

fn derive_status(job: &CopyImportJob) -> JobStatus {
    if job.items.iter().any(|item| matches!(item.state, ItemState::Pending | ItemState::Copied)) {
        JobStatus::Running
    } else if job.items.iter().any(|item| item.state == ItemState::Failed) {
        JobStatus::Failed
    } else {
        JobStatus::Completed
    }
}

fn find_running_job<'a>(manifest: &'a mut Manifest, root: &str, updates: &[CommitUpdate]) -> Option<&'a mut CopyImportJob> {
    manifest.jobs.iter_mut().rev().find(|job| {
        if job.status != JobStatus::Running {
            return false;
        }
        if updates.is_empty() {
            same_path(&job.destination, root)
        } else {
            updates.iter().any(|update| job.items.iter().any(|item| same_path(&item.source, update.source())))
        }
    })
}

fn apply_commit_update(item: &mut CopyImportItem, update: &CommitUpdate) {
    match update {
        CommitUpdate::Cataloged { destination, photo_id, .. } => {
            item.destination = Some(destination.clone());
            item.photo_id = Some(*photo_id);
            item.state = ItemState::Cataloged;
            item.error = None;
        }
        CommitUpdate::Skipped { photo_id, reason, .. } => {
            if item.state == ItemState::Cataloged {
                return;
            }
            item.photo_id = *photo_id;
            item.state = ItemState::Skipped;
            item.error = Some(reason.clone());
        }
        CommitUpdate::Failed { error, .. } => {
            if item.state == ItemState::Cataloged {
                return;
            }
            item.state = ItemState::Failed;
            item.error = Some(error.clone());
        }
    }
}

/// Apply one committed batch to its running copy-import job.
pub(super) fn record_commit_updates(s: &Session, opts: &ImportOptions, updates: &[CommitUpdate]) -> JobResult<()> {
    if opts.mode != ImportMode::Copy {
        return Ok(());
    }
    let Some(lib) = disk_library(s) else { return Ok(()) };
    let Some(root) = copy_root(s, opts) else { return Ok(()) };
    let root = absolute_path(&root);
    with_manifest(&lib.dir, |manifest| {
        let Some(job) = find_running_job(manifest, &root, updates) else { return Ok((false, ())) };
        for update in updates {
            if let Some(item) = job.items.iter_mut().find(|item| same_path(&item.source, update.source())) {
                apply_commit_update(item, update);
            }
        }
        job.status = derive_status(job);
        Ok((true, ()))
    })
}

/// Keep a failed catalog commit resumable: copied files remain on disk with their receipts.
pub(super) fn record_commit_failure(s: &Session, opts: &ImportOptions) {
    if opts.mode != ImportMode::Copy {
        return;
    }
    let Some(lib) = disk_library(s) else { return };
    let Some(root) = copy_root(s, opts) else { return };
    let root = absolute_path(&root);
    if let Err(e) = with_manifest(&lib.dir, |manifest| {
        let Some(job) = find_running_job(manifest, &root, &[]) else { return Ok((false, ())) };
        job.status = JobStatus::Interrupted;
        Ok((true, ()))
    }) {
        log::error!("import: could not mark the copy job interrupted: {e}");
    }
}

fn file_len(path: &str) -> JobResult<u64> {
    let meta = fs::symlink_metadata(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound { format!("file is missing ({path})") } else { format!("can't inspect {path}: {e}") }
    })?;
    if !meta.is_file() {
        return Err(format!("{path} is not a regular file"));
    }
    Ok(meta.len())
}

fn engine_digest(path: &str) -> JobResult<(String, u64)> {
    let len = file_len(path)?;
    let hash = crate::cmd::missing::file_hash(path).ok_or_else(|| format!("can't read {path}"))?;
    Ok((hash, len))
}

fn sha256_digest(path: &str) -> JobResult<(String, u64)> {
    let len = file_len(path)?;
    let hash = sha256_file(path).ok_or_else(|| format!("can't read {path}"))?;
    Ok((hash, len))
}

fn digest_for(path: &str, expected_hash: Option<&str>) -> JobResult<(String, u64)> {
    match expected_hash {
        Some(hash) if is_sha256(hash) => sha256_digest(path),
        Some(hash) if hash.len() == 32 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()) => engine_digest(path),
        Some(_) => Err("recorded content hash is not SHA-256 or the import content hash".into()),
        None => sha256_digest(path),
    }
}

fn verify_receipt(path: &str, expected_hash: Option<&str>, expected_len: Option<u64>) -> JobResult<()> {
    let (expected_hash, expected_len) = match (expected_hash, expected_len) {
        (Some(hash), Some(len)) => (hash, len),
        _ => return Err("no recorded content hash and length".into()),
    };
    let (hash, len) = digest_for(path, Some(expected_hash))?;
    if len != expected_len {
        return Err(format!("size mismatch (recorded {expected_len}, found {len})"));
    }
    if !hash.eq_ignore_ascii_case(expected_hash) {
        return Err(format!("content hash mismatch (recorded {expected_hash}, found {hash})"));
    }
    Ok(())
}

fn verify_source(path: &str, expected_hash: Option<&str>, expected_len: Option<u64>) -> JobResult<(String, u64)> {
    let (hash, len) = digest_for(path, expected_hash)?;
    if let Some(expected) = expected_len
        && len != expected
    {
        return Err(format!("source file changed (size recorded {expected}, found {len})"));
    }
    if let Some(expected) = expected_hash
        && !hash.eq_ignore_ascii_case(expected)
    {
        return Err(format!("source file changed (content hash recorded {expected}, found {hash})"));
    }
    Ok((hash, len))
}

fn failed_verify(index: usize, item: &CopyImportItem, error: String) -> VerifyItem {
    VerifyItem {
        index,
        source: item.source.clone(),
        destination: item.destination.clone(),
        state: item.state,
        action: VerifyAction::Failed,
        ok: false,
        tampered: false,
        photo_id: item.photo_id,
        error: Some(error),
        source_hash: None,
        source_len: None,
    }
}

fn verify_cataloged(s: &Session, root: &Path, index: usize, item: &CopyImportItem) -> VerifyItem {
    let Some(photo_id) = item.photo_id else {
        return failed_verify(index, item, "cataloged item has no photo ID".into());
    };
    if s.catalog.photo(PhotoId(photo_id)).is_none() {
        return failed_verify(index, item, format!("catalog photo {photo_id} no longer exists"));
    }
    let Some(destination) = item.destination.as_deref() else {
        return failed_verify(index, item, "cataloged item has no recorded destination".into());
    };
    if !within(root, Path::new(destination)) {
        return failed_verify(index, item, "cataloged destination is outside the copy-import destination".into());
    }
    match verify_receipt(destination, item.source_hash.as_deref(), item.source_len) {
        Ok(()) => VerifyItem {
            index,
            source: item.source.clone(),
            destination: item.destination.clone(),
            state: item.state,
            action: VerifyAction::AlreadyDone,
            ok: true,
            tampered: false,
            photo_id: Some(photo_id),
            error: None,
            source_hash: None,
            source_len: None,
        },
        Err(error) => {
            let exists = fs::symlink_metadata(destination).is_ok();
            VerifyItem { tampered: exists, ..failed_verify(index, item, format!("cataloged destination file failed verification: {error}")) }
        }
    }
}

fn verify_copied(root: &Path, index: usize, item: &CopyImportItem) -> VerifyItem {
    let Some(destination) = item.destination.as_deref() else {
        return failed_verify(index, item, "copied item has no recorded destination".into());
    };
    if !within(root, Path::new(destination)) {
        return failed_verify(index, item, "copied destination is outside the copy-import destination".into());
    }
    match verify_receipt(destination, item.source_hash.as_deref(), item.source_len) {
        Ok(()) => VerifyItem {
            index,
            source: item.source.clone(),
            destination: item.destination.clone(),
            state: item.state,
            action: VerifyAction::CatalogExisting,
            ok: true,
            tampered: false,
            photo_id: item.photo_id,
            error: None,
            source_hash: None,
            source_len: None,
        },
        Err(destination_error) => {
            let tampered = fs::symlink_metadata(destination).is_ok();
            let converted = converted_dng(&item.source, destination, "DNG");
            let expected = if converted { (None, None) } else { (item.source_hash.as_deref(), item.source_len) };
            match verify_source(&item.source, expected.0, expected.1) {
                Ok((hash, len)) => VerifyItem {
                    index,
                    source: item.source.clone(),
                    destination: item.destination.clone(),
                    state: item.state,
                    action: VerifyAction::CopyNew,
                    ok: false,
                    tampered,
                    photo_id: item.photo_id,
                    error: Some(format!("destination copy failed verification ({destination_error}); it will be copied again")),
                    source_hash: Some(hash),
                    source_len: Some(len),
                },
                Err(source_error) => VerifyItem {
                    index,
                    source: item.source.clone(),
                    destination: item.destination.clone(),
                    state: item.state,
                    action: VerifyAction::Failed,
                    ok: false,
                    tampered,
                    photo_id: item.photo_id,
                    error: Some(format!("destination copy failed verification ({destination_error}) and source is unavailable ({source_error})")),
                    source_hash: None,
                    source_len: None,
                },
            }
        }
    }
}

fn verify_item(s: &Session, root: &Path, index: usize, item: &CopyImportItem) -> VerifyItem {
    match item.state {
        ItemState::Cataloged => verify_cataloged(s, root, index, item),
        ItemState::Copied => verify_copied(root, index, item),
        ItemState::Pending | ItemState::Failed => match verify_source(&item.source, item.source_hash.as_deref(), item.source_len) {
            Ok((hash, len)) => VerifyItem {
                index,
                source: item.source.clone(),
                destination: item.destination.clone(),
                state: item.state,
                action: VerifyAction::CopyNew,
                ok: true,
                tampered: false,
                photo_id: item.photo_id,
                error: None,
                source_hash: Some(hash),
                source_len: Some(len),
            },
            Err(error) => failed_verify(index, item, error),
        },
        ItemState::Skipped => VerifyItem {
            index,
            source: item.source.clone(),
            destination: item.destination.clone(),
            state: item.state,
            action: VerifyAction::Skipped,
            ok: true,
            tampered: false,
            photo_id: item.photo_id,
            error: item.error.clone(),
            source_hash: None,
            source_len: None,
        },
    }
}

/// Inspect every item without changing the catalog, destination files, or manifest.
pub fn verify_job(s: &Session, job: &CopyImportJob) -> VerifyReport {
    let mut report = VerifyReport {
        job_id: job.id.clone(),
        status: if job.status == JobStatus::Running { JobStatus::Interrupted } else { job.status },
        total: job.items.len(),
        cataloged: 0,
        copied: 0,
        pending: 0,
        skipped: 0,
        failed: 0,
        tampered: 0,
        already_done: 0,
        ready_existing: 0,
        ready_copy: 0,
        cataloged_existing: 0,
        copied_new: 0,
        items: Vec::with_capacity(job.items.len()),
    };
    let root = PathBuf::from(&job.destination);
    for (index, item) in job.items.iter().enumerate() {
        let verified = verify_item(s, &root, index, item);
        match verified.action {
            VerifyAction::AlreadyDone => report.cataloged += 1,
            VerifyAction::CatalogExisting => {
                report.copied += 1;
                report.ready_existing += 1;
                report.cataloged_existing += 1;
            }
            VerifyAction::CopyNew => {
                report.pending += 1;
                report.ready_copy += 1;
                report.copied_new += 1;
            }
            VerifyAction::Skipped => report.skipped += 1,
            VerifyAction::Failed => {}
        }
        if verified.tampered {
            report.tampered += 1;
        }
        if !verified.ok || verified.action == VerifyAction::Failed {
            report.failed += 1;
        }
        report.items.push(verified);
    }
    report.already_done = report.cataloged + report.skipped;
    report
}

fn normalized_jobs(manifest: Manifest) -> Vec<CopyImportJob> {
    manifest
        .jobs
        .into_iter()
        .map(|mut job| {
            if job.status == JobStatus::Running {
                job.status = JobStatus::Interrupted;
            }
            job
        })
        .collect()
}

fn load_jobs(s: &Session) -> JobResult<Vec<CopyImportJob>> {
    let Some(lib) = disk_library(s) else { return Ok(Vec::new()) };
    check_library_folder(lib)?;
    let _guard = lock_manifest();
    Ok(normalized_jobs(load_manifest_at(&lib.dir)?))
}

pub fn available(s: &Session) -> bool {
    disk_library(s).is_some()
}

/// List persisted jobs newest first, reporting any job left running as interrupted.
pub fn jobs(s: &Session) -> JobResult<Vec<CopyImportJob>> {
    let mut jobs = load_jobs(s)?;
    jobs.reverse();
    Ok(jobs)
}

pub fn job(s: &Session, id: &str) -> JobResult<CopyImportJob> {
    load_jobs(s)?.into_iter().find(|job| job.id == id).ok_or_else(|| format!("No copy-import job {id} was found in this library"))
}

fn latest_resumable(s: &Session) -> JobResult<CopyImportJob> {
    load_jobs(s)?
        .into_iter()
        .rev()
        .find(|job| job.status != JobStatus::Completed)
        .ok_or_else(|| "There is no resumable copy-import job in this library".into())
}

pub fn resolve_job(s: &Session, id: Option<&str>) -> JobResult<CopyImportJob> {
    match id {
        Some(id) if !id.is_empty() => job(s, id),
        _ => latest_resumable(s),
    }
}

/// Remove a finished or abandoned job record without touching its photos or files.
pub fn dismiss(s: &mut Session, id: &str) -> JobResult<()> {
    if id.is_empty() {
        return Err("An import job id is required".into());
    }
    let lib = disk_library(s).ok_or("Dismissing an import job needs an open library on disk")?;
    check_library_folder(lib)?;
    with_manifest(&lib.dir, |manifest| {
        let Some(index) = manifest.jobs.iter().position(|job| job.id == id) else {
            return Err(format!("No copy-import job {id} was found in this library"));
        };
        manifest.jobs.remove(index);
        Ok((true, ()))
    })
}

fn check_destination(root: &Path, touch: bool) -> JobResult<()> {
    let meta = fs::metadata(root).map_err(|e| format!("The copy-import destination {} is no longer available: {e}", root.display()))?;
    if !meta.is_dir() {
        return Err(format!("The copy-import destination {} is not a folder", root.display()));
    }
    if meta.permissions().readonly() {
        return Err(format!("The copy-import destination {} is not writable", root.display()));
    }
    if !touch {
        return Ok(());
    }
    let probe = root.join(format!(".lightcraft-import-write-{}.tmp", new_job_id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .map_err(|e| format!("The copy-import destination {} is not writable: {e}", root.display()))?;
    let wrote = file.write_all(b"probe");
    drop(file);
    let _ = fs::remove_file(&probe);
    wrote.map_err(|e| format!("The copy-import destination {} is not writable: {e}", root.display()))
}

fn options_from_job(s: &Session, job: &CopyImportJob) -> JobResult<ImportOptions> {
    let organize = parse_organize(&job.organize).ok_or_else(|| format!("The recorded organize option `{}` is not valid", job.organize))?;
    let preset = match job.preset.as_deref() {
        Some(id) => Some(
            s.presets
                .iter()
                .find(|preset| preset.id == id || preset.name == id)
                .cloned()
                .ok_or_else(|| format!("The preset recorded for this import (`{id}`) is no longer available"))?,
        ),
        None => None,
    };
    Ok(ImportOptions {
        mode: ImportMode::Copy,
        destination: Some(job.destination.clone()),
        organize,
        rename: job.rename.clone(),
        convert_dng: job.dng,
        preset,
        keywords: job.keywords.clone(),
        ..ImportOptions::default()
    })
}

fn read_sidecar(s: &Session, source: &str, info: &mut crate::media::ProbeInfo) -> Option<crate::sidecar::SidecarData> {
    info.reframe_regions(s.xmp.region_frame);
    let target = crate::crs::Target::for_file(info.kind, &info.format, info.preview_only.is_some(), &info.meta.camera);
    let mut embedded = info.xmp.as_deref().and_then(|xmp| match crate::sidecar::parse_sidecar_with(xmp, target, s.xmp.region_frame) {
        Ok(sidecar) => Some(sidecar),
        Err(e) => {
            log::warn!("import resume {source}: embedded XMP: {e}");
            None
        }
    });
    if info.kind != MediaKind::Raw
        && let Some(sidecar) = &mut embedded
    {
        sidecar.develop = None;
        sidecar.warnings.clear();
    }
    let external = crate::sidecar::find_sidecar(source, s.xmp.naming).and_then(|path| fs::read_to_string(path).ok()).and_then(|xmp| {
        match crate::sidecar::parse_sidecar_with(&xmp, target, s.xmp.region_frame) {
            Ok(sidecar) => Some(sidecar),
            Err(e) => {
                log::warn!("import resume {source}: XMP: {e}");
                None
            }
        }
    });
    let sidecar = match (embedded, external) {
        (Some(mut embedded), Some(external)) => {
            embedded.override_with(external);
            Some(embedded)
        }
        (Some(embedded), None) => Some(embedded),
        (None, Some(external)) => Some(external),
        (None, None) => None,
    };
    if info.captured.is_none() {
        info.captured = sidecar.as_ref().and_then(|sidecar| sidecar.captured.clone()).or_else(|| info.file_modified.clone());
    }
    sidecar
}

fn probe_one(s: &Session, path: &str) -> JobResult<crate::media::ProbeInfo> {
    let paths = [path.to_string()];
    super::probe_paths(s, &paths).into_iter().next().unwrap_or_else(|| Err("file was not probed".into()))
}

fn planned_target(
    job: &CopyImportJob,
    source: &str,
    info: &crate::media::ProbeInfo,
    sidecar: Option<&crate::sidecar::SidecarData>,
    now: &str,
    seq: usize,
) -> JobResult<(PathBuf, String)> {
    let root = PathBuf::from(&job.destination);
    let organize = parse_organize(&job.organize).ok_or_else(|| format!("The recorded organize option `{}` is not valid", job.organize))?;
    let own = Path::new(source).file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_else(|| "photo".into());
    let mut photo = Photo::new(PhotoId(0), Source::File { path: source.to_string() }, &own, &info.format, 0, 0, now);
    photo.captured = info.captured.clone();
    photo.meta = info.meta.clone();
    if let Some(sidecar) = sidecar {
        crate::sidecar::merge_into(&mut photo, sidecar, now);
    }
    let name = match job.rename.as_deref().map(str::trim).filter(|template| !template.is_empty()) {
        Some(template) => crate::rename::expand(template, &photo, seq),
        None => own,
    };
    let dir = organize.folders(&photo).into_iter().fold(root.to_path_buf(), |dir, folder| dir.join(folder));
    if !within(&root, &dir) {
        return Err(format!("The copy-import destination {} leaves the job destination", dir.display()));
    }
    Ok((dir, name))
}

struct CopyOutcome {
    destination: String,
    info: crate::media::ProbeInfo,
    sidecar: Option<crate::sidecar::SidecarData>,
    hash: String,
    len: u64,
}

fn destination_parts(root: &Path, recorded: &str, source: &str) -> JobResult<(PathBuf, String)> {
    let path = Path::new(recorded);
    if !within(root, path) {
        return Err(format!("Recorded destination {recorded} is outside the copy-import destination"));
    }
    let parent = path.parent().ok_or_else(|| format!("Recorded destination {recorded} has no parent folder"))?;
    let name = path.file_name().and_then(|name| name.to_str()).ok_or_else(|| format!("Recorded destination {recorded} has no file name"))?;
    let fallback = Path::new(source).file_name().and_then(|name| name.to_str()).unwrap_or("photo");
    Ok((parent.to_path_buf(), if name.is_empty() { fallback.to_string() } else { name.to_string() }))
}

fn copy_to_destination(
    s: &Session,
    job: &CopyImportJob,
    item: &CopyImportItem,
    verified: &VerifyItem,
    seq: usize,
    now: &str,
) -> JobResult<CopyOutcome> {
    let mut info = probe_one(s, &item.source)?;
    let engine_hash = info.content_hash.clone().or_else(|| crate::cmd::missing::file_hash(&item.source));
    let receipt_hash = match verified.source_hash.as_deref().filter(|hash| is_sha256(hash)) {
        Some(hash) => hash.to_string(),
        None => sha256_file(&item.source).ok_or_else(|| format!("Can't read the source file {}", item.source))?,
    };
    let source_len = verified
        .source_len
        .or_else(|| fs::metadata(&item.source).ok().map(|meta| meta.len()))
        .ok_or_else(|| format!("Can't read the source file {}", item.source))?;
    if !converted_dng(&item.source, item.destination.as_deref().unwrap_or(""), "DNG")
        && let Some(expected) = item.source_hash.as_deref()
    {
        let unchanged = if is_sha256(expected) {
            receipt_hash.eq_ignore_ascii_case(expected)
        } else {
            engine_hash.as_deref().is_some_and(|hash| hash.eq_ignore_ascii_case(expected))
        };
        if !unchanged {
            return Err("The source file changed since the import job was recorded".into());
        }
    }
    let sidecar = read_sidecar(s, &item.source, &mut info);
    let root = PathBuf::from(&job.destination);
    let (dir, name) = match item.destination.as_deref().filter(|destination| !destination.is_empty()) {
        Some(recorded) => {
            let (parent, name) = destination_parts(&root, recorded, &item.source)?;
            if fs::symlink_metadata(recorded).is_ok()
                && fs::metadata(recorded).is_ok_and(|meta| meta.is_file() && meta.len() == source_len)
                && sha256_file(recorded).is_some_and(|hash| hash.eq_ignore_ascii_case(&receipt_hash))
            {
                let mut existing = probe_one(s, recorded)?;
                existing.content_hash = crate::cmd::missing::file_hash(recorded).or(engine_hash);
                existing.file_size = source_len;
                let mut existing_sidecar = sidecar;
                if existing_sidecar.is_none() {
                    existing_sidecar = read_sidecar(s, recorded, &mut existing);
                }
                return Ok(CopyOutcome {
                    destination: recorded.to_string(),
                    info: existing,
                    sidecar: existing_sidecar,
                    hash: receipt_hash,
                    len: source_len,
                });
            }
            (parent, name)
        }
        None => planned_target(job, &item.source, &info, sidecar.as_ref(), now, seq)?,
    };
    let mut destination = super::files::copy_into(&dir, &item.source, Some(&name), engine_hash.as_deref())?;
    if job.dng && info.kind == MediaKind::Raw && !info.format.eq_ignore_ascii_case("DNG") {
        let weight = usize::try_from(source_len).unwrap_or(usize::MAX).saturating_mul(6);
        let _permit = crate::memory::work_gate().acquire(weight);
        match crate::cmd::convert::write_dng_with(s.media.file_bytes.as_ref(), &destination, String::new()) {
            Ok(dng) => {
                let _ = fs::remove_file(&destination);
                destination = dng;
            }
            Err(e) => log::warn!("import resume {}: copy as DNG: {e}", item.source),
        }
    }
    let len = fs::metadata(&destination).map_err(|e| format!("Can't inspect copied file {destination}: {e}"))?.len();
    let hash = sha256_file(&destination).ok_or_else(|| format!("Can't read copied file {destination}"))?;
    let engine_hash = crate::cmd::missing::file_hash(&destination);
    let mut final_info = probe_one(s, &destination).unwrap_or_else(|_| {
        let mut fallback = info.clone();
        fallback.file_size = len;
        fallback.file_modified = fs::metadata(&destination).ok().as_ref().and_then(crate::files::modified_iso);
        fallback
    });
    final_info.file_size = len;
    if engine_hash.is_some() {
        final_info.content_hash = engine_hash;
    }
    Ok(CopyOutcome { destination, info: final_info, sidecar, hash, len })
}

fn ready_from_copy(source: &str, destination: &str, info: crate::media::ProbeInfo, sidecar: Option<crate::sidecar::SidecarData>) -> PreparedItem {
    PreparedItem::Ready(Box::new(ReadyFile { path: source.to_string(), stored: destination.to_string(), info, sidecar, placed: None, backup: None }))
}

fn find_catalog_photo(s: &Session, path: Option<&str>, hash: Option<&str>) -> Option<(PhotoId, bool)> {
    if let Some(path) = path
        && let Some(photo) = s.catalog.photos().find(|photo| match &photo.source {
            Source::File { path: existing } => same_path(existing, path),
            _ => false,
        })
    {
        return Some((photo.id, photo.deleted));
    }
    hash.and_then(|wanted| {
        s.catalog
            .photos()
            .find(|photo| photo.content_hash.as_deref().and_then(|hash| hash.split(':').next()).is_some_and(|hash| hash.eq_ignore_ascii_case(wanted)))
    })
    .map(|photo| (photo.id, photo.deleted))
}

fn catalog_match_action(s: &Session, path: Option<&str>, hash: Option<&str>, policy: OnDeleted) -> CatalogMatch {
    let Some((id, deleted)) = find_catalog_photo(s, path, hash) else { return CatalogMatch::None };
    if !deleted {
        return CatalogMatch::AlreadyDone(id);
    }
    match policy {
        OnDeleted::Restore => CatalogMatch::Restore(id),
        OnDeleted::Skip => CatalogMatch::AlreadyDone(id),
        OnDeleted::Fresh => CatalogMatch::None,
    }
}

enum CatalogMatch {
    None,
    AlreadyDone(PhotoId),
    Restore(PhotoId),
}

fn copy_ready(item: &CopyImportItem, outcome: &CopyOutcome) -> PreparedItem {
    ready_from_copy(&item.source, &outcome.destination, outcome.info.clone(), outcome.sidecar.clone())
}

fn ready_from_existing(s: &Session, item: &CopyImportItem, destination: &str, len: u64) -> JobResult<PreparedItem> {
    let mut info = probe_one(s, destination)?;
    info.file_size = len;
    if let Some(hash) = crate::cmd::missing::file_hash(destination) {
        info.content_hash = Some(hash);
    }
    let sidecar = read_sidecar(s, &item.source, &mut info);
    Ok(ready_from_copy(&item.source, destination, info, sidecar))
}

#[derive(Clone, Copy)]
enum ResumeKind {
    CatalogExisting,
    CopiedNew,
}

struct ResumeBuild {
    prepared: Prepared,
    catalog_plan: Vec<(usize, ResumeKind)>,
    receipts: Vec<(usize, String, String, u64)>,
    existing_updates: Vec<(usize, u64)>,
    restore: Vec<PhotoId>,
    failures: Vec<ResumeFailure>,
    already_done: usize,
    restored: usize,
}

fn apply_catalog_match(build: &mut ResumeBuild, index: usize, matched: CatalogMatch) -> bool {
    match matched {
        CatalogMatch::AlreadyDone(photo_id) => {
            build.existing_updates.push((index, photo_id.0));
            build.already_done += 1;
            true
        }
        CatalogMatch::Restore(photo_id) => {
            build.existing_updates.push((index, photo_id.0));
            build.restore.push(photo_id);
            build.restored += 1;
            true
        }
        CatalogMatch::None => false,
    }
}

fn prepare_existing(s: &Session, item: &CopyImportItem, index: usize, policy: OnDeleted, build: &mut ResumeBuild) -> JobResult<()> {
    let Some(destination) = item.destination.as_deref() else {
        build.failures.push(ResumeFailure { source: item.source.clone(), error: "verified copy has no destination".into() });
        return Ok(());
    };
    let catalog_hash = crate::cmd::missing::file_hash(destination);
    if apply_catalog_match(build, index, catalog_match_action(s, Some(destination), catalog_hash.as_deref(), policy)) {
        return Ok(());
    }
    let (Some(_), Some(len)) = (item.source_hash.as_deref(), item.source_len) else {
        build.failures.push(ResumeFailure { source: item.source.clone(), error: "verified copy has no recorded content hash and length".into() });
        return Ok(());
    };
    match ready_from_existing(s, item, destination, len) {
        Ok(item) => {
            build.prepared.items.push(item);
            build.catalog_plan.push((index, ResumeKind::CatalogExisting));
        }
        Err(error) => build.failures.push(ResumeFailure { source: item.source.clone(), error }),
    }
    Ok(())
}

struct ResumeContext<'a> {
    session: &'a Session,
    job: &'a CopyImportJob,
    now: &'a str,
}

fn prepare_copy_new(
    context: &ResumeContext<'_>,
    item: &CopyImportItem,
    verified: &VerifyItem,
    index: usize,
    seq: usize,
    build: &mut ResumeBuild,
) -> JobResult<()> {
    let catalog_hash = crate::cmd::missing::file_hash(&item.source);
    if apply_catalog_match(build, index, catalog_match_action(context.session, Some(&item.source), catalog_hash.as_deref(), OnDeleted::Restore)) {
        return Ok(());
    }
    match copy_to_destination(context.session, context.job, item, verified, seq, context.now) {
        Ok(outcome) => {
            let ready = copy_ready(item, &outcome);
            build.prepared.items.push(ready);
            build.catalog_plan.push((index, ResumeKind::CopiedNew));
            build.receipts.push((index, outcome.destination, outcome.hash, outcome.len));
        }
        Err(error) => build.failures.push(ResumeFailure { source: item.source.clone(), error }),
    }
    Ok(())
}

fn build_resume(s: &Session, job: &CopyImportJob, verification: &VerifyReport, now: &str) -> JobResult<ResumeBuild> {
    let context = ResumeContext { session: s, job, now };
    let mut build = ResumeBuild {
        prepared: Prepared { scanned: job.items.len(), ..Prepared::default() },
        catalog_plan: Vec::new(),
        receipts: Vec::new(),
        existing_updates: Vec::new(),
        restore: Vec::new(),
        failures: Vec::new(),
        already_done: 0,
        restored: 0,
    };
    let policy = OnDeleted::Restore;
    let mut seq = 1usize.saturating_add(job.items.iter().filter(|item| item.state == ItemState::Cataloged).count());
    for verified in &verification.items {
        let item = job.items.get(verified.index).ok_or("Import job verification index is out of range")?;
        match verified.action {
            VerifyAction::AlreadyDone | VerifyAction::Skipped => {
                if let Some(photo_id) = item.photo_id.map(PhotoId)
                    && s.catalog.photo(photo_id).is_some_and(|photo| photo.deleted)
                    && policy == OnDeleted::Restore
                {
                    build.restore.push(photo_id);
                    build.restored += 1;
                } else {
                    build.already_done += 1;
                }
            }
            VerifyAction::CatalogExisting => prepare_existing(s, item, verified.index, policy, &mut build)?,
            VerifyAction::CopyNew => {
                prepare_copy_new(&context, item, verified, verified.index, seq, &mut build)?;
                seq = seq.saturating_add(1);
            }
            VerifyAction::Failed => build
                .failures
                .push(ResumeFailure { source: item.source.clone(), error: verified.error.clone().unwrap_or_else(|| "verification failed".into()) }),
        }
    }
    Ok(build)
}

/// Mark a running copy-import job interrupted after a journal write failed.
pub(super) fn mark_interrupted(dir: &Path, job_id: &str) {
    if let Err(e) = update_job(dir, job_id, |job| {
        if matches!(job.status, JobStatus::Running | JobStatus::Interrupted) {
            job.status = JobStatus::Interrupted;
        }
    }) {
        log::error!("import: could not mark the copy job interrupted after a journal failure: {e}");
    }
}

fn update_job(dir: &Path, id: &str, change: impl FnOnce(&mut CopyImportJob)) -> JobResult<()> {
    with_manifest(dir, |manifest| {
        let job = manifest.jobs.iter_mut().find(|job| job.id == id).ok_or_else(|| format!("Import job {id} is no longer in the manifest"))?;
        change(job);
        Ok((true, ()))
    })
}

fn persist_precommit(dir: &Path, id: &str, build: &ResumeBuild) -> JobResult<()> {
    update_job(dir, id, |job| {
        if job.status == JobStatus::Running {
            job.status = JobStatus::Interrupted;
        }
        for (index, destination, hash, len) in &build.receipts {
            if let Some(item) = job.items.get_mut(*index) {
                item.destination = Some(destination.clone());
                item.source_hash = Some(hash.clone());
                item.source_len = Some(*len);
                item.state = ItemState::Copied;
                item.error = None;
            }
        }
        for (index, photo_id) in &build.existing_updates {
            if let Some(item) = job.items.get_mut(*index) {
                item.photo_id = Some(*photo_id);
                item.state = ItemState::Cataloged;
                item.error = None;
            }
        }
        for failure in &build.failures {
            if let Some(item) = job.items.iter_mut().find(|item| same_path(&item.source, &failure.source)) {
                item.state = ItemState::Failed;
                item.error = Some(failure.error.clone());
            }
        }
    })
}

fn finalize_job(dir: &Path, id: &str, cataloged: &[(usize, ResumeKind, u64)], failures: &[ResumeFailure]) -> JobResult<JobStatus> {
    with_manifest(dir, |manifest| {
        let job = manifest.jobs.iter_mut().find(|job| job.id == id).ok_or_else(|| format!("Import job {id} is no longer in the manifest"))?;
        for (index, _, photo_id) in cataloged {
            if let Some(item) = job.items.get_mut(*index) {
                item.photo_id = Some(*photo_id);
                item.state = ItemState::Cataloged;
                item.error = None;
            }
        }
        for failure in failures {
            if let Some(item) = job.items.iter_mut().find(|item| same_path(&item.source, &failure.source)) {
                item.state = ItemState::Failed;
                item.error = Some(failure.error.clone());
            }
        }
        let has_pending = job.items.iter().any(|item| matches!(item.state, ItemState::Pending | ItemState::Copied));
        let has_failed = job.items.iter().any(|item| item.state == ItemState::Failed);
        job.status = if has_pending {
            JobStatus::Interrupted
        } else if has_failed {
            JobStatus::Failed
        } else {
            JobStatus::Completed
        };
        Ok((true, job.status))
    })
}

/// Verify, deduplicate, copy, and catalog the unfinished items of one persisted job.
pub fn resume_job(s: &mut Session, job_id: &str) -> JobResult<ResumeReport> {
    let Some(lib) = disk_library(s) else {
        return Err("Resuming a copy import needs an open library on disk".into());
    };
    check_library_folder(lib)?;
    let dir = lib.dir.clone();
    let job = job(s, job_id)?;
    if job.status == JobStatus::Completed {
        return Err(format!("Copy-import job {job_id} is already completed"));
    }
    let root = PathBuf::from(&job.destination);
    check_destination(&root, true)?;
    let opts = options_from_job(s, &job)?;
    let verification = verify_job(s, &job);
    let now = (s.clock)();
    let mut build = build_resume(s, &job, &verification, &now)?;
    persist_precommit(&dir, job_id, &build)?;
    let mut failures = build.failures.clone();
    let mut cataloged = Vec::new();
    if !build.restore.is_empty() {
        let ops: Vec<lightcraft_catalog::Op> =
            build.restore.iter().copied().map(|id| lightcraft_catalog::Op::SetDeleted { id, deleted: false }).collect();
        if let Err(e) = s.commit("Restore Photos", lightcraft_catalog::Op::Batch { ops }) {
            let _ = update_job(&dir, job_id, |job| job.status = JobStatus::Interrupted);
            return Err(format!("Could not restore photos from Recently Deleted: {e}"));
        }
    }
    if !build.prepared.items.is_empty() {
        let prepared = std::mem::take(&mut build.prepared);
        let report = match super::commit_prepared(s, &opts, &now, prepared) {
            Ok(report) => report,
            Err(e) => {
                let _ = update_job(&dir, job_id, |job| job.status = JobStatus::Interrupted);
                return Err(format!("Could not catalog the resumed copies; verified copies were kept for another retry: {e}"));
            }
        };
        for (fallback_index, (index, kind)) in build.catalog_plan.iter().copied().enumerate() {
            match report.imported.get(fallback_index) {
                Some(photo_id) => cataloged.push((index, kind, *photo_id)),
                None => {
                    let source = job.items.get(index).map(|item| item.source.clone()).unwrap_or_default();
                    failures.push(ResumeFailure { source, error: "the catalog commit did not add this photo".into() });
                }
            }
        }
    }
    let status = finalize_job(&dir, job_id, &cataloged, &failures)?;
    let cataloged_existing = cataloged.iter().filter(|(_, kind, _)| matches!(kind, ResumeKind::CatalogExisting)).count();
    let copied_new = cataloged.iter().filter(|(_, kind, _)| matches!(kind, ResumeKind::CopiedNew)).count();
    Ok(ResumeReport {
        job_id: job_id.to_string(),
        resumed: cataloged_existing + copied_new + build.restored,
        cataloged_existing,
        copied_new,
        already_done: build.already_done,
        failed: failures.len(),
        status,
        dry_run: false,
        failures,
        verification: None,
    })
}

/// Check a job and report what resuming it would do without changing any file or record.
pub fn dry_run_job(s: &Session, job_id: &str) -> JobResult<ResumeReport> {
    let Some(lib) = disk_library(s) else {
        return Err("Verifying a copy import needs an open library on disk".into());
    };
    check_library_folder(lib)?;
    let job = job(s, job_id)?;
    if job.status == JobStatus::Completed {
        return Err(format!("Copy-import job {job_id} is already completed"));
    }
    let root = PathBuf::from(&job.destination);
    check_destination(&root, false)?;
    let verification = verify_job(s, &job);
    let failures = verification
        .items
        .iter()
        .filter(|item| !item.ok)
        .map(|item| ResumeFailure { source: item.source.clone(), error: item.error.clone().unwrap_or_else(|| "verification failed".into()) })
        .collect::<Vec<_>>();
    Ok(ResumeReport {
        job_id: job_id.to_string(),
        resumed: 0,
        cataloged_existing: verification.ready_existing,
        copied_new: verification.ready_copy,
        already_done: verification.already_done,
        failed: verification.failed,
        status: verification.status,
        dry_run: true,
        failures,
        verification: Some(verification),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lc-import-resume-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn open(dir: &Path) -> Session {
        let mut session = Session::new().with_fs();
        session.open_library(dir, false).unwrap();
        session
    }

    fn write_png(path: &Path, seed: u8) {
        let (width, height) = (24usize, 16usize);
        let data: Vec<[u8; 4]> = (0..width * height).map(|index| [(index % width * 7) as u8, (index / width * 9) as u8, seed, 255]).collect();
        let image = lightcraft_raster::Rgba8 { width, height, data };
        let bytes = lightcraft_codecs::encode_png(&lightcraft_codecs::EncodeImage::rgba8(&image), &lightcraft_codecs::EncodeMeta::default()).unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn item(source: &Path, destination: Option<&Path>, state: ItemState, photo_id: Option<u64>, receipt: Option<(String, u64)>) -> CopyImportItem {
        let (source_hash, source_len) = match receipt {
            Some((hash, len)) => (Some(hash), Some(len)),
            None => (None, None),
        };
        CopyImportItem {
            source: source.to_string_lossy().into_owned(),
            destination: destination.map(|path| path.to_string_lossy().into_owned()),
            source_hash,
            source_len,
            state,
            photo_id,
            error: None,
        }
    }

    fn receipt(path: &Path) -> (String, u64) {
        let path = path.to_string_lossy();
        (super::sha256_file(&path).unwrap(), fs::metadata(path.as_ref()).unwrap().len())
    }

    fn job(id: &str, destination: &Path, items: Vec<CopyImportItem>) -> CopyImportJob {
        CopyImportJob {
            id: id.into(),
            created_at: "2026-01-14T05:58:48".into(),
            status: JobStatus::Running,
            destination: absolute_path(destination),
            organize: "flat".into(),
            rename: None,
            album: None,
            preset: None,
            keywords: Vec::new(),
            dng: false,
            items,
        }
    }

    fn write_job(library: &Path, job: CopyImportJob) {
        let mut manifest = Manifest { version: MANIFEST_VERSION, jobs: vec![job] };
        save_manifest_at(library, &mut manifest).unwrap();
    }

    #[test]
    fn normal_copy_import_records_completed_job_and_receipts() {
        let base = temp_dir("normal");
        let (src, library) = (base.join("src"), base.join("library"));
        let (first, second) = (src.join("one.png"), src.join("two.png"));
        write_png(&first, 1);
        write_png(&second, 2);
        let mut session = open(&library);
        let report = session.execute("library.import", &json!({"paths": [src.to_string_lossy()], "mode": "copy", "organize": "flat"})).unwrap();
        assert_eq!(report["imported"].as_array().unwrap().len(), 2);
        assert_eq!(session.catalog.len(), 2);
        assert_eq!(session.undo.len(), 1, "the copy import is one undo step");

        let manifest = load_manifest_at(&library).unwrap();
        assert_eq!(manifest.version, MANIFEST_VERSION);
        assert_eq!(manifest.jobs.len(), 1);
        let job = &manifest.jobs[0];
        assert_eq!(job.status, JobStatus::Completed);
        assert_eq!(job.items.len(), 2);
        for item in &job.items {
            assert_eq!(item.state, ItemState::Cataloged);
            assert!(item.photo_id.is_some());
            let destination = item.destination.as_deref().unwrap();
            assert!(Path::new(destination).is_file());
            assert_eq!(item.source_len, Some(fs::metadata(destination).unwrap().len()));
            assert_eq!(item.source_hash.as_deref(), super::sha256_file(destination).as_deref());
            assert_eq!(item.source_hash.as_deref().unwrap().len(), 64, "receipts use SHA-256");
        }

        let listed = session.execute("library.importJobs", &json!({"verify": true})).unwrap();
        assert_eq!(listed["available"], true);
        assert_eq!(listed["jobs"][0]["status"], "Completed");
        assert_eq!(listed["jobs"][0]["verification"]["cataloged"], 2);
        assert_eq!(listed["jobs"][0]["verification"]["failed"], 0);
        let id = job.id.clone();
        assert!(session.execute("library.resumeImport", &json!({"id": id})).is_err(), "completed jobs are refused");
        drop(session);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn interrupted_job_reopens_and_resumes_without_recopying_a_verified_destination() {
        let base = temp_dir("crash");
        let (src, library, destination) = (base.join("src"), base.join("library"), base.join("destination"));
        fs::create_dir_all(&destination).unwrap();
        let sources = [src.join("a.png"), src.join("b.png"), src.join("c.png"), src.join("d.png")];
        for (index, source) in sources.iter().enumerate() {
            write_png(source, (index + 10) as u8);
        }
        let destinations = [destination.join("a.png"), destination.join("b.png"), destination.join("c.png"), destination.join("d.png")];
        fs::copy(&sources[0], &destinations[0]).unwrap();
        fs::copy(&sources[1], &destinations[1]).unwrap();

        let mut first = open(&library);
        let cataloged = first.execute("library.import", &json!({"paths": [destinations[0].to_string_lossy()]})).unwrap();
        let cataloged_id = cataloged["imported"][0].as_u64().unwrap();
        assert_eq!(first.catalog.len(), 1);
        drop(first);

        let items = vec![
            item(&sources[0], Some(&destinations[0]), ItemState::Cataloged, Some(cataloged_id), Some(receipt(&destinations[0]))),
            item(&sources[1], Some(&destinations[1]), ItemState::Copied, None, Some(receipt(&destinations[1]))),
            item(&sources[2], None, ItemState::Pending, None, Some(receipt(&sources[2]))),
            item(&sources[3], None, ItemState::Pending, None, None),
        ];
        write_job(&library, job("crash-job", &destination, items));
        fs::remove_file(&sources[1]).unwrap();
        let modified_before = fs::metadata(&destinations[1]).unwrap().modified().unwrap();

        let mut reopened = open(&library);
        let listed = reopened.execute("library.importJobs", &json!({"verify": true})).unwrap();
        let interrupted = &listed["jobs"][0];
        assert_eq!(interrupted["id"], "crash-job");
        assert_eq!(interrupted["status"], "Interrupted");
        let verification = &interrupted["verification"];
        assert_eq!(verification["cataloged"], 1);
        assert_eq!(verification["copied"], 1);
        assert_eq!(verification["pending"], 2);
        assert_eq!(verification["failed"], 0);
        assert_eq!(verification["alreadyDone"], 1);
        assert_eq!(verification["readyExisting"], 1);
        assert_eq!(verification["readyCopy"], 2);

        let resumed = reopened.execute("library.resumeImport", &json!({})).unwrap();
        assert_eq!(resumed["jobId"], "crash-job");
        assert_eq!(resumed["catalogedExisting"], 1);
        assert_eq!(resumed["copiedNew"], 2);
        assert_eq!(resumed["alreadyDone"], 1);
        assert_eq!(resumed["failed"], 0);
        assert_eq!(resumed["status"], "Completed");
        assert_eq!(reopened.catalog.len(), 4);
        assert_eq!(reopened.undo.len(), 1, "resuming commits one undo step");
        assert_eq!(fs::metadata(&destinations[1]).unwrap().modified().unwrap(), modified_before);
        assert!(!sources[1].exists(), "the verified destination was cataloged without touching the missing source");
        for destination in &destinations {
            assert!(destination.is_file());
        }

        let manifest = load_manifest_at(&library).unwrap();
        let completed = &manifest.jobs[0];
        assert_eq!(completed.status, JobStatus::Completed);
        assert!(completed.items.iter().all(|item| item.state == ItemState::Cataloged && item.photo_id.is_some()));
        let ids: std::collections::HashSet<u64> = reopened.catalog.photos().map(|photo| photo.id.0).collect();
        assert_eq!(ids.len(), 4);
        drop(reopened);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn tampered_same_length_destination_is_detected_and_never_cataloged() {
        let base = temp_dir("tampered");
        let (src, library, destination) = (base.join("src"), base.join("library"), base.join("destination"));
        fs::create_dir_all(&destination).unwrap();
        let source = src.join("photo.png");
        let destination_file = destination.join("photo.png");
        write_png(&source, 21);
        fs::copy(&source, &destination_file).unwrap();
        let good_receipt = receipt(&destination_file);
        let mut changed = fs::read(&destination_file).unwrap();
        let last = changed.len() - 2;
        changed[last] ^= 0xff;
        fs::write(&destination_file, &changed).unwrap();
        assert_eq!(changed.len() as u64, good_receipt.1, "the tampering keeps the same file length");
        drop(open(&library));
        write_job(
            &library,
            job("tampered-job", &destination, vec![item(&source, Some(&destination_file), ItemState::Copied, None, Some(good_receipt))]),
        );

        let mut session = open(&library);
        let listed = session.execute("library.importJobs", &json!({"verify": true})).unwrap();
        let verification = &listed["jobs"][0]["verification"];
        assert_eq!(verification["copied"], 0, "the tampered copy is not accepted as verified");
        assert_eq!(verification["tampered"], 1);
        assert!(verification["failed"].as_u64().unwrap() >= 1);
        assert_eq!(verification["items"][0]["action"], "copyNew");
        assert!(verification["items"][0]["error"].as_str().unwrap().contains("hash mismatch"));

        let dry = session.execute("library.resumeImport", &json!({"id": "tampered-job", "dryRun": true})).unwrap();
        assert_eq!(dry["dryRun"], true);
        assert_eq!(dry["copiedNew"], 1);
        assert_eq!(dry["failed"], 1);
        assert!(session.catalog.is_empty());
        assert_eq!(fs::read(&destination_file).unwrap(), changed, "dryRun changes no destination file");

        let resumed = session.execute("library.resumeImport", &json!({"id": "tampered-job"})).unwrap();
        assert_eq!(resumed["copiedNew"], 1);
        assert_eq!(resumed["failed"], 0);
        assert_eq!(resumed["status"], "Completed");
        assert_eq!(session.catalog.len(), 1);
        assert_eq!(fs::read(&destination_file).unwrap(), changed, "the tampered file is never overwritten");
        let catalogued_path = match &session.catalog.photos().next().unwrap().source {
            Source::File { path } => path.clone(),
            _ => panic!("expected a file source"),
        };
        assert_ne!(Path::new(&catalogued_path), destination_file.as_path());
        assert!(Path::new(&catalogued_path).is_file());
        assert_eq!(crate::cmd::missing::file_hash(&catalogued_path), crate::cmd::missing::file_hash(&source.to_string_lossy()));
        drop(session);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn missing_source_fails_only_that_item_and_resumes_the_healthy_ones() {
        let base = temp_dir("missing-source");
        let (src, library, destination) = (base.join("src"), base.join("library"), base.join("destination"));
        fs::create_dir_all(&destination).unwrap();
        let healthy = src.join("healthy.png");
        let missing = src.join("missing.png");
        write_png(&healthy, 31);
        drop(open(&library));
        write_job(
            &library,
            job(
                "missing-job",
                &destination,
                vec![item(&healthy, None, ItemState::Pending, None, Some(receipt(&healthy))), item(&missing, None, ItemState::Pending, None, None)],
            ),
        );

        let mut session = open(&library);
        let resumed = session.execute("library.resumeImport", &json!({"id": "missing-job"})).unwrap();
        assert_eq!(resumed["copiedNew"], 1);
        assert_eq!(resumed["failed"], 1);
        assert_eq!(resumed["status"], "Failed");
        assert_eq!(session.catalog.len(), 1);
        let manifest = load_manifest_at(&library).unwrap();
        let items = &manifest.jobs[0].items;
        assert_eq!(items[0].state, ItemState::Cataloged);
        assert_eq!(items[1].state, ItemState::Failed);
        assert!(items[1].error.as_deref().is_some_and(|error| error.contains("missing")));
        assert!(destination.join("healthy.png").is_file());
        assert!(!destination.join("missing.png").exists());
        drop(session);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn dismiss_removes_only_the_job_record() {
        let base = temp_dir("dismiss");
        let (src, library) = (base.join("src"), base.join("library"));
        let source = src.join("keep.png");
        write_png(&source, 41);
        let mut session = open(&library);
        let report = session.execute("library.import", &json!({"paths": [source.to_string_lossy()], "mode": "copy", "organize": "flat"})).unwrap();
        assert_eq!(report["imported"].as_array().unwrap().len(), 1);
        let job_id = load_manifest_at(&library).unwrap().jobs[0].id.clone();
        let photo_path = match &session.catalog.photos().next().unwrap().source {
            Source::File { path } => PathBuf::from(path),
            _ => panic!("expected a file source"),
        };
        let dismissed = session.execute("library.dismissImportJob", &json!({"id": job_id})).unwrap();
        assert_eq!(dismissed["dismissed"], job_id);
        assert!(load_manifest_at(&library).unwrap().jobs.is_empty());
        assert_eq!(session.catalog.len(), 1, "dismiss never removes catalog photos");
        assert!(photo_path.is_file(), "dismiss never deletes files");
        drop(session);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_newer_manifest_version_is_rejected_without_being_overwritten() {
        let base = temp_dir("newer");
        let (src, library) = (base.join("src"), base.join("library"));
        let source = src.join("photo.png");
        write_png(&source, 51);
        let _ = open(&library);
        let future = br#"{"version":99,"jobs":[{"future":true}]}"#;
        fs::write(manifest_path(&library), future).unwrap();
        let mut session = open(&library);
        let error = session.execute("library.importJobs", &json!({})).unwrap_err().to_string();
        assert!(error.contains("schema version 99"), "{error}");
        assert!(session.execute("library.import", &json!({"paths": [source.to_string_lossy()], "mode": "copy"})).is_err());
        assert_eq!(fs::read(manifest_path(&library)).unwrap(), future, "the newer manifest is left untouched");
        assert!(session.catalog.is_empty());
        drop(session);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn resume_refuses_a_missing_or_unwritable_destination_before_copying() {
        let base = temp_dir("destination-refusal");
        let (src, library) = (base.join("src"), base.join("library"));
        let source = src.join("photo.png");
        write_png(&source, 61);
        drop(open(&library));
        let missing = base.join("gone");
        write_job(&library, job("no-destination", &missing, vec![item(&source, None, ItemState::Pending, None, Some(receipt(&source)))]));
        let mut session = open(&library);
        let error = session.execute("library.resumeImport", &json!({"id": "no-destination"})).unwrap_err().to_string();
        assert!(error.contains("no longer available"), "{error}");

        let destination = base.join("destination");
        fs::create_dir_all(&destination).unwrap();
        let original = fs::metadata(&destination).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&destination, readonly).unwrap();
        write_job(&library, job("readonly-destination", &destination, vec![item(&source, None, ItemState::Pending, None, Some(receipt(&source)))]));
        let error = session.execute("library.resumeImport", &json!({"id": "readonly-destination"})).unwrap_err().to_string();
        fs::set_permissions(&destination, original).unwrap();
        assert!(error.contains("not writable"), "{error}");
        assert!(session.catalog.is_empty());
        assert!(!destination.join("photo.png").exists());
        drop(session);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn resume_restores_a_matching_photo_left_in_recently_deleted() {
        let base = temp_dir("restore-deleted");
        let (src, library, destination) = (base.join("src"), base.join("library"), base.join("destination"));
        fs::create_dir_all(&destination).unwrap();
        let source = src.join("photo.png");
        let copied = destination.join("photo.png");
        write_png(&source, 71);
        fs::copy(&source, &copied).unwrap();
        let mut first = open(&library);
        let imported = first.execute("library.import", &json!({"paths": [copied.to_string_lossy()]})).unwrap();
        let photo_id = imported["imported"][0].as_u64().unwrap();
        first.execute("photo.delete", &json!({"ids": [photo_id]})).unwrap();
        assert!(first.catalog.photo(PhotoId(photo_id)).unwrap().deleted);
        drop(first);

        write_job(
            &library,
            job("restore-deleted", &destination, vec![item(&source, Some(&copied), ItemState::Copied, None, Some(receipt(&copied)))]),
        );
        let mut session = open(&library);
        let resumed = session.execute("library.resumeImport", &json!({"id": "restore-deleted"})).unwrap();
        assert_eq!(resumed["failed"], 0, "{resumed}");
        let photo = session.catalog.photos().find(|photo| photo.id.0 == photo_id).unwrap();
        assert!(!photo.deleted, "resume must restore a matching Recently Deleted photo instead of leaving it deleted: {resumed}");
        assert!(photo.in_library());
        drop(session);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn pruning_the_job_cap_never_evicts_an_interrupted_job() {
        let base = temp_dir("prune-interrupted");
        let library = base.join("library");
        drop(open(&library));
        let destination = base.join("destination");
        fs::create_dir_all(&destination).unwrap();
        let mut jobs = Vec::new();
        let mut interrupted = job("keep-interrupted", &destination, Vec::new());
        interrupted.status = JobStatus::Interrupted;
        jobs.push(interrupted);
        for i in 0..MAX_JOBS {
            let mut completed = job(&format!("done-{i}"), &destination, Vec::new());
            completed.status = JobStatus::Completed;
            jobs.push(completed);
        }
        let mut manifest = Manifest { version: MANIFEST_VERSION, jobs };
        save_manifest_at(&library, &mut manifest).unwrap();
        let saved = load_manifest_at(&library).unwrap();
        assert!(
            saved.jobs.iter().any(|job| job.id == "keep-interrupted" && job.status == JobStatus::Interrupted),
            "{:?}",
            saved.jobs.iter().map(|job| (&job.id, job.status)).collect::<Vec<_>>()
        );
        assert!(saved.jobs.len() <= MAX_JOBS, "finished jobs are pruned first: {}", saved.jobs.len());
        let _ = fs::remove_dir_all(base);
    }
}
