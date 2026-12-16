//! Import workers own prepared files until the library owner takes a batch.
//! Only the owner changes selection, history or the catalog.
use lightcraft_engine::{Session, catalog as lightcraft_catalog, import::ImportWarning};
use serde_json::{Value, json};
use std::{sync::atomic::Ordering, task::Waker};

/// Files per batch in the browser build (each batch joins the catalog as it is ready, so the
/// progress window updates); the desktop's worker uses [`lightcraft_engine::import::batch_size`].
#[cfg(target_arch = "wasm32")]
const BATCH: usize = 8;

/// A running import (see the module docs). The file-system work — expanding folders, probing,
/// reading sidecars, copying or placing files — runs on a worker thread
/// ([`lightcraft_engine::import::ImportJob`]); each batch it readies is added to the catalog on the
/// UI thread between frames, so a slow drive never stalls the window.
#[derive(Debug, Default)]
pub struct ImportTask {
    library: u64,
    validated: Option<(lightcraft_engine::import::ImportOptions, Option<u64>, Option<String>)>,
    pub diagnostics: Vec<String>,
    /// Files and folders to import (handed to the worker when the task starts).
    queue: Vec<String>,
    pub total: usize,
    pub done: usize,
    pub params: Value,
    /// What the review that started this import listed, for its job.
    listed: Option<lightcraft_engine::import::ListedFolders>,
    pub imported: usize,
    /// Brought back from Recently Deleted (`onDeleted: restore`).
    pub restored: usize,
    pub duplicates: usize,
    /// The library photos the skipped duplicates match (shown when nothing new was added).
    pub existing: Vec<u64>,
    pub failed: usize,
    /// Move: originals moved, and sources left in place (reported by the engine with a reason).
    pub moved: usize,
    pub kept: usize,
    /// With a backup folder: photos backed up, and photos imported without a backup copy.
    pub backed_up: usize,
    pub no_backup: usize,
    /// Structured diagnostics from foreign XMP develop settings.
    pub warnings: Vec<ImportWarning>,
    undo0: usize,
    pub first: Option<u64>,
    /// Reading a folder for the Local view: the photos stay out of the library, and nothing is
    /// selected or announced as added.
    pub browse: bool,
    /// Cancel was pressed: no further files are started; batches already readied are added.
    pub cancelled: bool,
    /// Auto Import (the watched folder): the selection stays as it is, a short toast when done.
    pub auto: bool,
    /// Auto Import: the selection to keep.
    keep_selection: Option<lightcraft_engine::Selection>,
    /// The selection and source as the import last left them: a change between frames is the
    /// user choosing another photo or view, which the end of the import doesn't take away.
    left: Option<(lightcraft_engine::Selection, lightcraft_engine::LibrarySource)>,
    /// The user chose another photo or view while the import ran.
    pub moved_on: bool,
    run: Option<ImportRun>,
    /// The import's row in the activity stack (its ✕ and `activity.cancel` set the run's cancel flag).
    guard: Option<lightcraft_engine::activity::TaskGuard>,
}

impl ImportTask {
    /// Whether it has its row in the activity list yet (it gets one on its first tick).
    pub fn listed(&self) -> bool {
        self.guard.is_some()
    }

    /// An import of `paths` (files or folders) with `library.import` params (without `paths`).
    pub fn new(session: &Session, paths: Vec<String>, params: Value, undo0: usize, browse: bool) -> Self {
        ImportTask { library: session.library_generation(), total: paths.len(), queue: paths, params, undo0, browse, ..Default::default() }
    }

    /// An Auto Import (see [`ImportTask::auto`]).
    pub fn auto(mut self) -> Self {
        self.auto = true;
        self
    }

    /// `{done, total, imported, cancelled}` for `ui.inspect`.
    pub fn status(&self) -> Value {
        json!({"done": self.done, "total": self.total, "imported": self.imported, "cancelled": self.cancelled})
    }
}

/// Where an import's batches are readied: a worker thread, or (browser build: no threads, and no
/// slow drives) inline, one batch per frame.
#[cfg(not(target_arch = "wasm32"))]
struct Staged(Option<lightcraft_engine::import::Prepared>);

#[cfg(not(target_arch = "wasm32"))]
impl Drop for Staged {
    fn drop(&mut self) {
        // Also covers messages already sent but still in the channel at close.
        if let Some(batch) = self.0.take() {
            batch.rollback()
        }
    }
}

enum Runner {
    #[cfg(not(target_arch = "wasm32"))]
    Thread(std::sync::mpsc::Receiver<Staged>),
    #[cfg(target_arch = "wasm32")]
    Inline { job: Box<lightcraft_engine::import::ImportJob>, queue: Vec<String>, files: Option<std::collections::VecDeque<String>> },
}

struct ImportRun {
    runner: Runner,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    total: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    done: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    opts: lightcraft_engine::import::ImportOptions,
    now: String,
    album: Option<u64>,
    album_name: Option<String>,
}

impl std::fmt::Debug for ImportRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportRun").field("cancel", &self.cancel.load(Ordering::Relaxed)).finish()
    }
}

impl Drop for ImportRun {
    /// A dropped import (replaced, or the app closing) stops its worker at the next file.
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl ImportRun {
    fn start(
        job: lightcraft_engine::import::ImportJob,
        queue: Vec<String>,
        album: Option<u64>,
        album_name: Option<String>,
        ctx: &Waker,
    ) -> Result<Self, String> {
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (total, done) = (job.total.clone(), job.done.clone());
        let (opts, now) = (job.opts.clone(), job.now().to_string());
        let runner = Self::spawn(job, queue, cancel.clone(), ctx)?;
        Ok(ImportRun { runner, cancel, total, done, opts, now, album, album_name })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn spawn(
        mut job: lightcraft_engine::import::ImportJob,
        queue: Vec<String>,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        ctx: &Waker,
    ) -> Result<Runner, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        let work = move || {
            let files = job.expand(&queue);
            for chunk in files.chunks(lightcraft_engine::import::batch_size()) {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let prepared = match lightcraft_engine::guard::catch("import", || job.prepare_files(chunk.to_vec(), &cancel)) {
                    Ok(p) => p,
                    Err(_) => break, // logged; the files readied so far are added
                };
                if tx.send(Staged(Some(prepared))).is_err() {
                    break;
                }
                ctx.wake_by_ref();
            }
            ctx.wake_by_ref();
        };
        std::thread::Builder::new().name("lc-import".into()).spawn(work).map(|_| Runner::Thread(rx)).map_err(|e| format!("could not start: {e}"))
    }

    #[cfg(target_arch = "wasm32")]
    fn spawn(
        job: lightcraft_engine::import::ImportJob,
        queue: Vec<String>,
        _cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        _ctx: &Waker,
    ) -> Result<Runner, String> {
        Ok(Runner::Inline { job: Box::new(job), queue, files: None })
    }

    /// Readied batches (at most a few per frame). `None` once the worker is done.
    fn next_batches(&mut self) -> Option<Vec<lightcraft_engine::import::Prepared>> {
        match &mut self.runner {
            #[cfg(not(target_arch = "wasm32"))]
            Runner::Thread(rx) => {
                let mut out = Vec::new();
                while out.len() < 4 {
                    match rx.try_recv() {
                        Ok(mut p) => out.extend(p.0.take()),
                        Err(std::sync::mpsc::TryRecvError::Empty) => return Some(out),
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => return if out.is_empty() { None } else { Some(out) },
                    }
                }
                Some(out)
            }
            #[cfg(target_arch = "wasm32")]
            Runner::Inline { job, queue, files } => {
                if self.cancel.load(Ordering::Relaxed) {
                    return None;
                }
                if files.is_none() {
                    *files = Some(job.expand(queue).into());
                    return Some(Vec::new());
                }
                let Some(files) = files.as_mut() else { return None };
                if files.is_empty() {
                    return None;
                }
                let n = files.len().min(BATCH);
                let batch: Vec<String> = files.drain(..n).collect();
                Some(vec![job.prepare_files(batch, &self.cancel)])
            }
        }
    }
}

pub enum ImportState {
    Running,
    Complete,
    Obsolete,
}

impl ImportTask {
    pub fn reviewed(session: &mut Session, queue: Vec<String>, mut params: Value, name: &str) -> Result<Self, String> {
        let undo0 = session.undo.len();
        // the params are checked before a new album is created, so a refused import leaves no album
        let mut check = params.clone();
        check["paths"] = json!(queue);
        let req = lightcraft_engine::cmd::library::import_params(session, &check).map_err(|e| e.to_string())?;
        if req.album.is_none() && !name.trim().is_empty() {
            let r = session.execute("album.create", &json!({"name": name.trim()})).map_err(|e| e.to_string())?;
            if let Some(a) = r["id"].as_u64() {
                params["album"] = json!(a);
            }
        }

        let mut task = ImportTask::new(session, queue, params, undo0, false);
        task.validated = Some((req.opts, task.params["album"].as_u64(), req.album_name));

        Ok(task)
    }

    pub fn set_listing(&mut self, listed: Option<lightcraft_engine::import::ListedFolders>) {
        self.listed = listed;
    }
    pub fn finish_history(&self, session: &mut Session, label: &str) {
        if self.library == session.library_generation() {
            let steps = session.undo.len().saturating_sub(self.undo0);
            session.merge_undo(steps, label);
        }
    }

    pub fn advance(&mut self, session: &mut Session, ctx: &Waker) -> Result<ImportState, String> {
        if self.library != session.library_generation() {
            self.run.take();
            self.guard.take();
            return Ok(ImportState::Obsolete);
        }
        let task = self;
        if task.run.is_none() {
            let (opts, album, name) = if let Some(checked) = task.validated.take() {
                checked
            } else {
                let mut p = task.params.clone();
                p["paths"] = json!(task.queue);
                let req = lightcraft_engine::cmd::library::import_params(session, &p).map_err(|e| e.to_string())?;
                (req.opts, req.album, req.album_name)
            };
            let mut job = lightcraft_engine::import::ImportJob::new(session, opts).map_err(|e| e.to_string())?;
            if let Some(listed) = task.listed.take() {
                job = job.with_listed(listed)
            }
            let run = ImportRun::start(job, std::mem::take(&mut task.queue), album, name, ctx)?;
            if task.auto {
                task.keep_selection = Some(session.selection.clone());
            }
            let label = if task.browse { "Reading folder" } else { "Importing" };
            task.guard = Some(session.activity.start("import", label, lightcraft_engine::activity::Cancel::Flag(run.cancel.clone())));
            task.run = Some(run);
        }
        let Some(run) = task.run.as_mut() else { return Err("Import did not start".into()) };
        let batches = run.next_batches();
        let finished = batches.is_none();
        if task.left.as_ref().is_some_and(|(sel, source)| *sel != session.selection || *source != session.source) {
            task.moved_on = true;
        }
        for prepared in batches.into_iter().flatten() {
            commit_batch(session, task, prepared);
            // arriving photos don't take over the selection
            if let Some(sel) = &task.keep_selection {
                session.selection = sel.clone();
            }
            // a Local folder still on screen: its first photo becomes active once there is one (#1447)
            if task.browse && session.source == lightcraft_engine::LibrarySource::Folder {
                session.keep_active_in_view();
            }
        }
        task.left = Some((session.selection.clone(), session.source));
        if let Some(run) = &task.run {
            task.total = run.total.load(Ordering::Relaxed).max(task.total);
            task.done = run.done.load(Ordering::Relaxed);
        }
        if let Some(guard) = &task.guard {
            guard.progress(task.done as u64, task.total as u64);
            // ✕ in the stack (or `activity.cancel`): no further files are started
            if guard.is_cancelled() {
                task.cancelled = true;
            }
        }

        Ok(if finished { ImportState::Complete } else { ImportState::Running })
    }
}

/// Add one readied batch to the catalog (an undo step merged into the import's at the end).
fn commit_batch(session: &mut Session, task: &mut ImportTask, prepared: lightcraft_engine::import::Prepared) {
    let Some(run) = task.run.as_ref() else { return };
    let n = prepared.len();
    let (opts, now, album, album_name) = (&run.opts, run.now.as_str(), run.album, run.album_name.clone());
    let r = session.execute_fn("library.import", |s| {
        let report = lightcraft_engine::import::commit_prepared(s, opts, now, prepared)?;
        lightcraft_engine::cmd::library::import_batch_done(s, report, album, album_name.as_deref())
    });
    match r {
        Ok(v) => {
            // a new album (named in the params) is created with the first photos; later batches join it
            if let (Some(a), Some(run)) = (v["album"].as_u64(), task.run.as_mut()) {
                run.album = Some(a);
            }
            let len = |k: &str| v[k].as_array().map_or(0, Vec::len);
            task.imported += len("imported");
            task.restored += len("restored");
            task.duplicates += len("duplicates");
            task.existing.extend(v["duplicates"].as_array().into_iter().flatten().filter_map(|d| d["existing"].as_u64()));
            task.failed += len("failed");
            task.moved += len("moved");
            task.kept += len("kept");
            task.backed_up += len("backups");
            task.no_backup += len("backupFailed");
            for k in v["backupFailed"].as_array().into_iter().flatten() {
                task.diagnostics.push(format!(
                    "import: no backup copy of {}: {}",
                    k["path"].as_str().unwrap_or(""),
                    k["reason"].as_str().unwrap_or("")
                ));
            }
            task.warnings.extend(v["warnings"].as_array().into_iter().flatten().filter_map(|warning| serde_json::from_value(warning.clone()).ok()));
            for k in v["kept"].as_array().into_iter().flatten() {
                task.diagnostics.push(format!("import: kept {}: {}", k["path"].as_str().unwrap_or(""), k["reason"].as_str().unwrap_or("")));
            }
            if task.first.is_none() {
                task.first = ["imported", "restored"].iter().find_map(|k| v[*k].as_array().and_then(|a| a.first()).and_then(Value::as_u64));
            }
        }
        Err(e) => {
            task.diagnostics.push(format!("import: {e}"));
            task.failed += n;
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn dropping_a_delivered_move_rolls_back_the_unclaimed_file() -> Result<(), Box<dyn std::error::Error>> {
    use lightcraft_engine::{
        catalog::PhotoId,
        export::{ExportOptions, Resize, export_photo},
        import::{ImportJob, ImportMode, ImportOptions},
    };
    use std::{
        sync::{Arc, mpsc},
        task::Wake,
        time::Duration,
    };
    struct Sent(mpsc::Sender<()>);
    impl Wake for Sent {
        fn wake(self: Arc<Self>) {
            let _ = self.0.send(());
        }
    }
    let root = std::env::temp_dir().join(format!("craftone-staged-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    let source = root.join("in.jpg");
    let destination = root.join("out");
    let image = export_photo(&mut Session::with_demo(), PhotoId(1), &ExportOptions { resize: Some(Resize::long_edge(80)), ..Default::default() }, 1)?;
    std::fs::write(&source, &image.bytes)?;
    let mut s = Session::new().with_fs();
    let job = ImportJob::new(
        &mut s,
        ImportOptions {
            mode: ImportMode::Move,
            organize: lightcraft_engine::import::Organize::Flat,
            destination: Some(destination.to_string_lossy().into_owned()),
            ..Default::default()
        },
    )?;
    let (tx, rx) = mpsc::channel();
    let run = ImportRun::start(job, vec![source.to_string_lossy().into_owned()], None, None, &Arc::new(Sent(tx)).into())?;
    rx.recv_timeout(Duration::from_secs(60))?;
    assert!(destination.join("in.jpg").is_file());
    drop(run);
    assert!(!destination.join("in.jpg").exists());
    assert_eq!(std::fs::read(source)?, image.bytes);
    assert!(s.catalog.is_empty());
    std::fs::remove_dir_all(root)?;
    Ok(())
}

use lightcraft_workspace_api::files::{ImportReview, Transfer};

pub fn organize(organize: &str, folder_template: &str) -> Result<Option<String>, String> {
    match organize {
        "" => Ok(None),
        "custom" => {
            let t = folder_template.trim();
            if let Some(e) = lightcraft_engine::rename::folder_template_error(t) {
                return Err(e);
            }
            // a plain folder name ("Imports") is a one-level template too
            Ok(Some(if t.contains(['{', '/', '\\']) { t.to_string() } else { format!("{t}/") }))
        }
        o => Ok(Some(o.to_string())),
    }
}
/// A recipe as the `recipe` param of `library.import` and `preset.saveRecipe`.
pub fn recipe_items(recipe: &std::collections::BTreeMap<String, f64>) -> Value {
    Value::Array(recipe.iter().map(|(id, v)| json!({"id": id, "value": v})).collect())
}

pub fn keywords(s: &str) -> impl Iterator<Item = &str> {
    s.split(',').map(str::trim).filter(|k| !k.is_empty())
}
impl ImportTask {
    pub fn from_review(session: &mut Session, queue: Vec<String>, d: ImportReview<'_>) -> Result<Self, String> {
        if d.library.is_some_and(|g| g != session.library_generation()) {
            return Err("another library was opened since the photos were scanned: nothing was imported".into());
        }
        if queue.is_empty() {
            return Err("no photos selected".into());
        }
        let mode = match d.transfer {
            Transfer::Add => "add",
            Transfer::Move => "move",
            Transfer::Copy { .. } => "copy",
        };
        let mut params = json!({"mode": mode, "keywords": keywords(d.keywords).collect::<Vec<_>>()});
        if !d.recipe.is_empty() {
            params["recipe"] = recipe_items(d.recipe);
        }
        if !d.on_deleted.is_empty() {
            params["onDeleted"] = json!(d.on_deleted);
        }
        if let Some(a) = d.album {
            params["album"] = json!(a);
        }
        if !d.preset.is_empty() {
            params["preset"] = json!(d.preset);
        }
        if !d.metadata_preset.is_empty() {
            params["metadataPreset"] = json!(d.metadata_preset);
        }
        if !matches!(d.transfer, Transfer::Add) {
            if !d.destination.trim().is_empty() {
                params["destination"] = json!(d.destination.trim());
            }
            if let Some(o) = organize(d.organize, d.folder_template)? {
                params["organize"] = json!(o);
            }
            if !d.rename.trim().is_empty() {
                params["rename"] = json!(d.rename.trim());
                params["renameStart"] = json!(1);
            }
            if matches!(d.transfer, Transfer::Copy { dng: true }) {
                params["dng"] = json!(true);
            }
            if !d.backup.trim().is_empty() {
                params["backup"] = json!(d.backup.trim());
            }
        }

        Self::reviewed(session, queue, params, d.new_album)
    }
}

pub fn name_preview(session: &Session, draft: lightcraft_workspace_api::files::NamePreview<'_>, root: String) -> Option<String> {
    if session.library_generation() != draft.library {
        return None;
    }
    let organize = match organize(draft.organize, draft.folder_template).ok()? {
        Some(o) => lightcraft_engine::import::Organize::parse(&o)?,
        None => Default::default(),
    };
    let mut q = lightcraft_catalog::Photo::new(
        lightcraft_catalog::PhotoId(0),
        lightcraft_catalog::Source::File { path: draft.path.to_string() },
        draft.name,
        draft.format,
        0,
        0,
        // a photo without a capture time is dated by the import (now)
        &(session.clock)(),
    );
    q.captured = draft.captured.map(str::to_owned);
    // the probe's metadata, so {camera}, {title}… preview as they will import
    if let Some(info) = session.import_probes.get(draft.path) {
        q.meta = info.meta.clone();
    }
    let name = if draft.rename.trim().is_empty() { draft.name.to_string() } else { lightcraft_engine::rename::expand(draft.rename.trim(), &q, 1) };
    let sep = std::path::MAIN_SEPARATOR_STR;
    let mut parts = vec![root];
    parts.extend(organize.folders(&q));
    parts.push(name);
    Some(parts.join(sep))
}

pub fn destination_root(session: &Session, destination: &str) -> String {
    if destination.trim().is_empty() {
        session.library.as_ref().map_or_else(|| "Originals".to_string(), |l| l.dir.join("Originals").to_string_lossy().to_string())
    } else {
        destination.trim().trim_end_matches(['/', '\\']).to_string()
    }
}

use lightcraft_workspace_api::files::SourceSummary;
pub fn inspect_sources(sources: &[String]) -> SourceSummary {
    let name = |p: &str| std::path::Path::new(p).file_name().map_or_else(|| p.to_string(), |n| n.to_string_lossy().to_string());
    match sources {
        [one] if std::path::Path::new(one).is_dir() => SourceSummary::Folder(name(one)),
        [one] => SourceSummary::File(name(one)),
        many => {
            let folders = many.iter().filter(|p| std::path::Path::new(p.as_str()).is_dir()).count();
            SourceSummary::Many { files: many.len().saturating_sub(folders), folders }
        }
    }
}

pub fn template_help() -> &'static lightcraft_workspace_api::files::TemplateHelp {
    use lightcraft_workspace_api::files::{TemplateHelp, TemplateToken};
    static HELP: std::sync::OnceLock<TemplateHelp> = std::sync::OnceLock::new();
    HELP.get_or_init(|| TemplateHelp {
        tokens: lightcraft_engine::rename::TOKENS
            .iter()
            .map(|t| TemplateToken { tag: t.tag, meaning: t.meaning, aliases: t.aliases, example: lightcraft_engine::rename::token_example(t.tag) })
            .collect(),
        directives: lightcraft_engine::rename::DATE_DIRECTIVES,
        notes: lightcraft_engine::rename::TEMPLATE_NOTES,
    })
}
pub fn folder_error(template: &str) -> Option<String> {
    lightcraft_engine::rename::folder_template_error(template)
}
pub fn unknown_tokens(template: &str) -> Vec<String> {
    lightcraft_engine::rename::unknown_tokens(template)
}

use lightcraft_workspace_api::files::AlbumEntry;
pub fn album_entries(cat: &lightcraft_catalog::Catalog) -> Vec<AlbumEntry> {
    let kids = cat.album_children_by_parent();
    let mut out = Vec::new();
    // depth-first, guarded against a parent loop in a damaged catalog
    let mut seen = std::collections::HashSet::new();
    fn walk(
        parent: Option<lightcraft_catalog::AlbumId>,
        kids: &std::collections::HashMap<Option<lightcraft_catalog::AlbumId>, Vec<&lightcraft_catalog::Album>>,
        seen: &mut std::collections::HashSet<lightcraft_catalog::AlbumId>,
        out: &mut Vec<AlbumEntry>,
        depth: usize,
    ) {
        if depth > 64 {
            return;
        }
        for a in kids.get(&parent).map(Vec::as_slice).unwrap_or_default() {
            if !seen.insert(a.id) {
                continue;
            }
            out.push(AlbumEntry {
                id: a.id.0,
                name: a.name.clone(),
                parent: a.parent.map(|p| p.0),
                depth,
                folder: a.folder,
                smart: a.is_smart(),
                blocked: None,
            });
            if a.folder {
                walk(Some(a.id), kids, seen, out, depth + 1);
            }
        }
    }
    walk(None, &kids, &mut seen, &mut out, 0);
    out
}

pub const RECIPE_CONTROLS: &[&str] = &[
    "light.exposure",
    "light.contrast",
    "light.highlights",
    "light.shadows",
    "light.whites",
    "light.blacks",
    "color.vibrance",
    "color.saturation",
    "effects.clarity",
    "effects.texture",
    "effects.dehaze",
    "detail.sharpenAmount",
    "grain.amount",
    "vignette.amount",
];

pub fn recipe_controls() -> &'static [lightcraft_workspace_api::files::Number<'static>] {
    static CONTROLS: std::sync::OnceLock<Vec<lightcraft_workspace_api::files::Number<'static>>> = std::sync::OnceLock::new();
    CONTROLS.get_or_init(|| {
        RECIPE_CONTROLS
            .iter()
            .filter_map(|id| lightcraft_engine::develop::controls::find(id))
            .map(|s| lightcraft_workspace_api::files::Number {
                id: s.id,
                label: s.label,
                min: s.min,
                max: s.max,
                default: s.default,
                step: s.step,
                decimals: s.decimals,
            })
            .collect()
    })
}
#[derive(Default, Clone)]
pub struct AlbumChoices {
    key: Option<(u64, u64)>,
    rows: std::sync::Arc<Vec<AlbumEntry>>,
}
impl AlbumChoices {
    pub fn read(&mut self, session: &Session) -> std::sync::Arc<Vec<AlbumEntry>> {
        let key = (session.library_generation(), session.catalog.revision);
        if self.key != Some(key) {
            self.rows = std::sync::Arc::new(album_entries(&session.catalog).into_iter().filter(|a| a.folder || !a.smart).collect());
            self.key = Some(key);
        }
        std::sync::Arc::clone(&self.rows)
    }
}

pub fn recipe_command(session: &Session, request: lightcraft_workspace_api::files::SaveImportRecipe<'_>) -> Result<crate::edit::Command, String> {
    if session.library_generation() != request.library {
        return Err("The library changed before saving the recipe".into());
    }
    Ok(("preset.saveRecipe", json!({"name":request.name.trim(),"recipe":recipe_items(request.recipe)})))
}
