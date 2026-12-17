//! Commands whose reads can be performed without the session. Results
//! are consumed once by the session owner, including the cancellation case.
use lightcraft_engine::{
    EngineError, Session,
    activity::TaskHandle,
    catalog::PhotoId,
    cmd::{reload, similar},
    media::{FileProbe, ProbeInfo},
};
use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub use lightcraft_engine::cmd::TransferStart;

pub struct ExportFolder {
    pub library: u64,
    pub previous: Value,
    pub params: Value,
    pub photos: Vec<PhotoId>,
    dir: String,
}

pub struct ExportFolderResult {
    pub library: u64,
    pub previous: Value,
    pub params: Value,
    pub photos: Vec<PhotoId>,
    pub missing: Result<bool, String>,
}

impl ExportFolder {
    pub fn new(session: &Session, previous: Value, params: Value, photos: Vec<PhotoId>, dir: String) -> Self {
        Self { library: session.library_generation(), previous, params, photos, dir }
    }

    pub fn run(self) -> ExportFolderResult {
        let Self { library, previous, params, photos, dir } = self;
        let missing = check_export_folder(&dir);
        ExportFolderResult { library, previous, params, photos, missing }
    }
}

pub fn check_export_folder(dir: &str) -> Result<bool, String> {
    export_folder_is_missing(std::fs::metadata(dir).map(|metadata| metadata.is_dir())).map_err(|err| format!("{dir}: {err}"))
}

pub fn export_folder_is_missing(directory: std::io::Result<bool>) -> std::io::Result<bool> {
    use std::io::ErrorKind;
    match directory {
        Ok(true) => Ok(false),
        Ok(false) => Err(ErrorKind::NotADirectory.into()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(true),
        Err(err) => Err(err),
    }
}

pub fn transfer(s: &mut Session, id: &str, p: &Value, busy: bool, label: &str) -> Option<Result<TransferStart, String>> {
    let groups = p.get("groups").and_then(Value::as_array);
    let repairs = groups.is_some_and(|g| g.iter().any(|v| v == "spots"));
    let many = p.get("ids").and_then(Value::as_array).map_or(s.selection.ids.len(), Vec::len) > 8;
    let implicit_spots = groups.is_none() && id != "develop.sync" && s.copy_groups.contains(&lightcraft_engine::develop::SettingsGroup::Spots);
    let masks = groups.map_or_else(
        || id != "develop.sync" && s.copy_groups.contains(&lightcraft_engine::develop::SettingsGroup::Masks),
        |g| g.iter().any(|v| v == "masks"),
    );
    if !(many && masks || repairs || implicit_spots) {
        return None;
    }

    if busy {
        return Some(Err(format!("{label} is already running")));
    }
    Some(lightcraft_engine::cmd::start_transfer(s, id, p).map_err(|e| e.to_string()))
}

/// How a search ended.
pub enum End {
    /// The command's answer.
    Found(Value),
    /// Nothing was asked of the view any more: why.
    Dropped(&'static str),
    Failed(String),
}

pub struct Search {
    library: u64,
    search: similar::Search,
    reads: similar::Reads,
    pub cancel: Arc<AtomicBool>,
}

pub struct Measurements {
    library: u64,
    search: similar::Search,
    stopped: Arc<AtomicBool>,
    found: Result<Vec<similar::Signature>, String>,
}

impl Search {
    pub fn prepare(session: &mut Session, p: &Value) -> Result<Self, String> {
        similar::no_search_running(session).map_err(|why| format!("library.findSimilar: {why}"))?;
        let (search, reads) = similar::plan(session, p).map_err(|e| e.to_string())?;
        Ok(Self { library: session.library_generation(), search, reads, cancel: Default::default() })
    }
    pub fn count(&self) -> usize {
        self.reads.len()
    }
    pub fn run(self, task: TaskHandle) -> Measurements {
        let total = self.count() as u64;
        task.progress(0, total);
        let found = lightcraft_engine::guard::catch("Find Similar Photos", || {
            similar::measure(self.reads, &self.cancel, &|done| task.progress(done as u64, total))
        });
        Measurements { library: self.library, search: self.search, stopped: self.cancel, found }
    }
}
impl Measurements {
    pub fn finish(self, session: &mut Session) -> End {
        let Self { found, stopped, library, search } = self;
        match found {
            _ if session.library_generation() != library => End::Dropped("another library was opened before the search ended"),
            Err(e) => End::Failed(e),
            Ok(found) => {
                similar::keep(session, found);
                if stopped.load(Ordering::Relaxed) {
                    End::Dropped("the search was stopped")
                } else {
                    match session.execute_fn("library.findSimilar", |s| similar::apply(s, &search)) {
                        Ok(answer) => End::Found(answer),
                        Err(e) => End::Failed(e.to_string()),
                    }
                }
            }
        }
    }
}

pub struct Reload {
    library: u64,
    items: Vec<reload::Item>,
    preview: Vec<PhotoId>,
    probe: Option<FileProbe>,
    pub cancel: Arc<AtomicBool>,
}
pub enum ReloadStart {
    Complete(Value),
    Worker(Reload),
}
pub struct Probed {
    job: Reload,
    results: Vec<Result<ProbeInfo, String>>,
}
pub struct ReloadResult {
    pub previews: usize,
    pub cleared: usize,
    pub still_preview_only: bool,
    pub failed: Option<(usize, String)>,
}
impl Reload {
    pub fn prepare(session: &mut Session, p: &Value) -> Result<ReloadStart, String> {
        let items = match reload::start(session, p) {
            Ok(reload::Start::Worker(items)) => items,
            Ok(reload::Start::Complete(v)) => return Ok(ReloadStart::Complete(v)),
            Err(EngineError::BadParams { cmd, msg }) if cmd.is_empty() => {
                return Err(EngineError::BadParams { cmd: "photo.reload".into(), msg }.to_string());
            }
            Err(e) => return Err(e.to_string()),
        };
        let preview = items
            .iter()
            .flat_map(|i| i.metadata_targets.iter().copied())
            .filter(|id| session.catalog.photo(*id).is_some_and(|ph| ph.preview_only.is_some()))
            .collect();
        Ok(ReloadStart::Worker(Self {
            library: session.library_generation(),
            items,
            preview,
            probe: reload::file_probe(session),
            cancel: Default::default(),
        }))
    }
    pub fn count(&self) -> usize {
        self.items.len()
    }
    pub fn run(self, task: TaskHandle) -> Probed {
        let total = self.count() as u64;
        task.progress(0, total);
        let results = reload::probe(self.probe.as_ref(), &self.items, &self.cancel, &|done| task.progress(done as u64, total));
        Probed { job: self, results }
    }
}
impl Probed {
    /// (previously preview-only, now decoded). No notice for an old library
    /// or cancellation before any preview could be upgraded.
    pub fn finish(self, session: &mut Session) -> Result<Option<ReloadResult>, String> {
        let Reload { library, items, preview, cancel, .. } = self.job;
        if library != session.library_generation() {
            return Ok(None);
        }
        let mut cleared = 0;
        let mut still_preview_only = false;
        let mut failed = None;
        session
            .execute_fn("photo.reload", |s| {
                let out = reload::apply(s, items, self.results)?;
                cleared = out
                    .reloaded
                    .iter()
                    .filter(|id| preview.contains(id) && s.catalog.photo(**id).is_some_and(|ph| ph.preview_only.is_none() && ph.develops_raw()))
                    .count();
                still_preview_only =
                    out.checked.iter().any(|id| preview.contains(id) && s.catalog.photo(*id).is_some_and(|ph| ph.preview_only.is_some()));
                failed = out.failed.first().map(|failure| (out.failed.len(), failure.error.clone()));
                Ok(out.to_json())
            })
            .map_err(|e| e.to_string())?;
        let stopped = cancel.load(Ordering::Relaxed);
        if stopped && cleared == 0 {
            return Ok(None);
        }
        let failed = (!stopped).then_some(failed).flatten();
        Ok(Some(ReloadResult { previews: preview.len(), cleared, still_preview_only, failed }))
    }
}
