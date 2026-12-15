//! Image, multi-output/resume and PDF delivery share the session activity stack.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use lightcraft_engine::activity::{Cancel, TaskGuard};
use lightcraft_engine::export::{AfterExport, Destination, ExportOptions, PreparedExport, run_batch};
use serde_json::{Value, json};

use lightcraft_engine::{
    Session,
    activity::TaskHandle,
    catalog::PhotoId,
    export::{Disk, variants::MultiBatch},
};
pub type SharedWrite = Arc<dyn Fn(&str, &[u8]) -> Result<(), String> + Send + Sync>;
pub type Writer<'a> = dyn FnMut(&str, &[u8]) -> Result<(), String> + 'a;
pub const NO_EXPORT_FOLDER: &str = "Choose an export folder first.";

pub struct ExportTask {
    library: u64,
    pub total: usize,
    /// Photos started so far and the file in progress.
    pub progress: Arc<Mutex<(usize, String)>>,
    pub cancel: Arc<AtomicBool>,
    /// The files (per-photo results), what [`AfterExport`] did with them (`applePhotos`) and
    /// whether the export was cancelled (as the worker saw it when the batch ended).
    pub rx: Receiver<Result<(Vec<Value>, Option<Value>, bool), String>>,
    /// The export's row in the activity stack (`activity.cancel` sets `cancel`).
    guard: TaskGuard,
    /// Why the files' folder isn't what the settings suggest (English, the translation key): `{album}` in the
    /// subfolder came out empty ([`lightcraft_engine::export::subfolder_album_warning`]). Said when the batch ends.
    pub warning: Option<String>,
}

impl ExportTask {
    pub fn current(&self, session: &Session) -> bool {
        self.library == session.library_generation()
    }
    pub fn progress(&self) {
        let (done, current) = self.progress.lock().map(|g| g.clone()).unwrap_or_default();
        self.guard.progress(done as u64, self.total as u64);
        self.guard.detail(&current);
    }

    /// `{total, done, current}` for `ui.inspect`.
    pub fn status(&self) -> Value {
        let (done, current) = self.progress.lock().map(|g| g.clone()).unwrap_or_default();
        json!({"total": self.total, "done": done, "current": current})
    }
}

pub struct Images {
    library: u64,
    params: Value,
    ids: Vec<PhotoId>,
    opts: ExportOptions,
    to: Destination,
    after: AfterExport,
    pub background: bool,
    warning: Option<String>,
}
impl Images {
    pub fn prepare(session: &mut Session, p: &Value, default_dir: String, worker: bool) -> Result<Self, String> {
        let p = session.export_params(p)?;
        // the format follows `path` (JPEG when it names none), and `bitDepth` is checked against it
        let opts = ExportOptions::from_params(&p).map_err(|e| e.to_string())?;
        let ids: Vec<_> = match p.get("ids").filter(|v| !v.is_null()) {
            // `ids` that aren't photo ids are an error, not "export the selection"
            Some(v) => v
                .as_array()
                .ok_or("app.export: `ids` must be a list of photo ids")?
                .iter()
                .map(|v| v.as_u64().map(PhotoId).ok_or("app.export: `ids` must be photo ids (whole numbers)"))
                .collect::<Result<_, _>>()?,
            None => selection(session),
        };
        if ids.is_empty() {
            return Err("no photo selected".into());
        }
        // An exact output file needs no folder. A folder given but left blank (the Export dialog's Folder
        // field cleared) is an error, like Lightroom refusing to export to an unspecified folder, rather
        // than a silent write into the working directory. No folder at all (e.g. File → Export with
        // Preset): the last export's, else the default. "Same folder as original photo" needs none:
        // each photo goes to its own folder.
        let exact = p.get("path").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(str::to_string);
        let dir = match p.get("dir").and_then(Value::as_str) {
            Some(d) => d.trim().to_string(),
            None => {
                let last_dir =
                    session.last_export.as_ref().and_then(|l| l.get("dir")).and_then(Value::as_str).map(str::trim).filter(|d| !d.is_empty());
                last_dir.map(str::to_string).unwrap_or(default_dir)
            }
        };
        let own_folders = opts.destination_mode == lightcraft_engine::export::DestinationMode::SameAsOriginal;
        if dir.is_empty() && exact.is_none() && !own_folders {
            return Err(NO_EXPORT_FOLDER.into());
        }
        let to = Destination { dir: dir.clone(), exact };
        // Add to Apple Photos: refused here, before anything is written, when it can't be done
        let after = session.after_export(&opts)?;
        let background = p.get("background").and_then(Value::as_bool).unwrap_or(false) && worker;
        // `{album}` in the subfolder that comes out empty: in the result, and in what the background export says when
        // it ends (the Export dialog, Export with Previous, Export with Preset)
        let warning = lightcraft_engine::export::subfolder_album_warning(session, &opts, Some(&to), ids.len());

        Ok(Self { library: session.library_generation(), params: p, ids, opts, to, after, background, warning })
    }
    pub fn create_new(&self) -> bool {
        self.to.create_new(&self.opts, self.ids.len())
    }

    pub fn deliver(self, session: &mut Session, writer: Output<'_>) -> Result<(Value, Option<ExportTask>), String> {
        if session.library_generation() != self.library {
            return Err("The library changed before export".into());
        }
        let items = lightcraft_engine::export::prepare_batch(session, &self.ids, &self.opts)?;
        let (mut out, task) = match writer {
            Output::Worker { write, adding } => {
                let task = start_images(
                    session,
                    Batch { items, opts: self.opts, to: self.to.clone(), after: self.after, warning: self.warning.clone() },
                    write,
                    adding,
                )?;
                (json!({"background":true,"total":task.total}), Some(task))
            }
            Output::Inline(write) => {
                let files = run_batch(items, &self.opts, &self.to, write, Disk::native(), true, &mut |_, _| true)?;
                let mut out = json!({"files":files});
                if let Some(photos) = self.after.finish(session, &files) {
                    out["applePhotos"] = photos
                }
                (out, None)
            }
        };
        if let Some(w) = self.warning {
            out["warning"] = json!(w)
        }
        // remember for Export with Previous (and to prefill the dialog)
        let mut last = self.params;
        if let Some(o) = last.as_object_mut() {
            o.remove("ids");
            o.remove("path");
            o.insert("dir".into(), json!(self.to.dir));
        }
        session.last_export = Some(last);
        let _ = session.save_prefs();

        Ok((out, task))
    }
}

pub enum Output<'a> {
    Inline(&'a mut Writer<'a>),
    Worker { write: SharedWrite, adding: String },
}

pub struct Variants {
    plan: MultiBatch,
    pub library: u64,
}
impl Variants {
    pub fn prepare(session: &mut Session, p: &Value) -> Result<Self, String> {
        Ok(Self { plan: MultiBatch::prepare(session, p)?, library: session.library_generation() })
    }
    pub fn total(&self) -> usize {
        self.plan.total
    }
    pub fn inline(self, writer: &mut Writer<'_>) -> Result<Value, String> {
        self.plan.run(writer, &mut |_, _, _| true)
    }
    pub fn run(self, writer: SharedWrite, task: TaskHandle) -> Result<Value, String> {
        self.plan.run(&mut |path, bytes| writer(path, bytes), &mut |done, total, file| {
            task.progress(done as u64, total as u64);
            task.detail(file);
            !task.is_cancelled()
        })
    }
}
/// Start exporting `items` in the background, then do `after` with the files written (Add to Apple
/// Photos). Errors per photo are collected, not fatal. `warning` is added to what the finished export says.
struct Batch {
    items: Vec<PreparedExport>,
    opts: ExportOptions,
    to: Destination,
    after: AfterExport,
    warning: Option<String>,
}
fn start_images(session: &Session, batch: Batch, write: SharedWrite, adding: String) -> Result<ExportTask, String> {
    let Batch { items, opts, to, after, warning } = batch;
    let total = items.len();
    let progress = Arc::new(Mutex::new((0, String::new())));
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = channel();
    let (p, c) = (progress.clone(), cancel.clone());
    let guard = session.activity.start("export", "Exporting", Cancel::Flag(cancel.clone()));
    guard.progress(0, total as u64);
    let row = guard.handle();
    let work = move || {
        let mut w = |path: &str, bytes: &[u8]| write(path, bytes);
        let r = run_batch(items, &opts, &to, &mut w, lightcraft_engine::export::Disk::native(), false, &mut |done, name| {
            if let Ok(mut g) = p.lock() {
                *g = (done, name.to_string());
            }
            !c.load(Ordering::Relaxed)
        });
        let r = r.map(|files| {
            if !after.is_none() {
                // Photos can't be stopped once asked: no ✕ from here, before the last look at
                // the cancel flag, so a cancel either stops the export before Photos or is refused
                row.set_cancellable(false);
                if let Ok(mut g) = p.lock() {
                    g.1 = adding;
                }
            }
            let cancelled = c.load(Ordering::Relaxed);
            let photos = after.run(&files, cancelled);
            (files, photos, cancelled)
        });
        let _ = tx.send(r);
    };
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::Builder::new().name("export".into()).spawn(work).map_err(|e| e.to_string())?;
    #[cfg(target_arch = "wasm32")]
    work();
    Ok(ExportTask { library: session.library_generation(), total, progress, cancel, rx, guard, warning })
}

/// Export a single paginated PDF with the same activity row and cancellation as image exports.
pub fn start_contact_sheet(session: &mut Session, params: &Value, write: Option<SharedWrite>) -> Result<ExportTask, String> {
    let path = params.get("path").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).ok_or("missing path")?.to_string();
    session.check_write_target(&path)?;
    let guard = session.original_guard();
    let prepared = lightcraft_engine::contact_sheet::prepare(session, params)?;
    let total = prepared.len();

    let progress = Arc::new(Mutex::new((0, String::new())));
    let cancel = Arc::new(AtomicBool::new(false));
    let (p, c) = (progress.clone(), cancel.clone());
    let (tx, rx) = channel();
    let work = move || {
        let result = prepared
            .run(&mut |done, name| {
                if let Ok(mut g) = p.lock() {
                    *g = (done, name.to_string());
                }
                !c.load(Ordering::Relaxed)
            })
            .and_then(|doc| {
                if c.load(Ordering::Relaxed) {
                    return Err("Contact sheet cancelled".into());
                }
                guard.check(std::path::Path::new(&path))?;
                match write {
                    Some(write) => write(&path, &doc.bytes)?,
                    None => lightcraft_engine::export::write_file(&path, &doc.bytes)?,
                }
                Ok(vec![json!({"path": path, "pages": doc.pages, "photos": doc.photos, "bytes": doc.bytes.len(), "contactSheet": true})])
            });
        // a PDF isn't something Photos imports: contact sheets never add to Apple Photos
        let _ = tx.send(result.map(|files| (files, None, c.load(Ordering::Relaxed))));
    };
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::Builder::new().name("contact-sheet".into()).spawn(work).map_err(|e| e.to_string())?;
    #[cfg(target_arch = "wasm32")]
    work();
    let row = session.activity.start("export", "Exporting contact sheet", Cancel::Flag(cancel.clone()));
    row.progress(0, total as u64);
    Ok(ExportTask { library: session.library_generation(), total, progress, cancel, rx, guard: row, warning: None })
}

/// Print the session's current print (`print.get`) to a PDF in the background, with the same
/// activity row and cancellation as the other exports.
pub fn start_print(session: &mut Session, params: &Value, write: Option<SharedWrite>) -> Result<ExportTask, String> {
    use lightcraft_engine::print::{compose, output};
    let path = params.get("path").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).ok_or("missing path")?.to_string();
    session.check_write_target(&path)?;
    let guard = session.original_guard();
    let settings = session.print.clone();
    let ids = session.targets(params).map_err(|e| e.to_string())?;
    let prepared = compose::prepare(session, &settings, &ids)?;
    let total = prepared.len();
    let title = std::path::Path::new(&path).file_stem().and_then(|n| n.to_str()).unwrap_or("Print").to_string();

    let progress = Arc::new(Mutex::new((0, String::new())));
    let cancel = Arc::new(AtomicBool::new(false));
    let (p, c) = (progress.clone(), cancel.clone());
    let (tx, rx) = channel();
    let photos = ids.len();
    let work = move || {
        let result = prepared
            .run(&mut |done, name| {
                if let Ok(mut g) = p.lock() {
                    *g = (done, name.to_string());
                }
                !c.load(Ordering::Relaxed)
            })
            .and_then(|pages| {
                if c.load(Ordering::Relaxed) {
                    return Err("Print cancelled".into());
                }
                let bytes = output::write(&pages, &settings.job, &title)?;
                guard.check(std::path::Path::new(&path))?;
                match write {
                    Some(write) => write(&path, &bytes)?,
                    None => lightcraft_engine::export::write_file(&path, &bytes)?,
                }
                Ok(vec![json!({"path": path, "pages": pages.len(), "photos": photos, "bytes": bytes.len(), "print": true})])
            });
        let _ = tx.send(result.map(|files| (files, None, c.load(Ordering::Relaxed))));
    };
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::Builder::new().name("print".into()).spawn(work).map_err(|e| e.to_string())?;
    #[cfg(target_arch = "wasm32")]
    work();
    let row = session.activity.start("export", "Printing to PDF", Cancel::Flag(cancel.clone()));
    row.progress(0, total as u64);
    Ok(ExportTask { library: session.library_generation(), total, progress, cancel, rx, guard: row, warning: None })
}

fn selection(session: &mut Session) -> Vec<PhotoId> {
    if session.selection.ids.len() <= 1 {
        return session.selected();
    }
    // Batch order (and `{seq}`) follows the grid order.
    let sel: std::collections::HashSet<_> = session.selection.ids.iter().copied().collect();
    let mut v: Vec<_> = session.visible_shared().1.iter().copied().filter(|id| sel.contains(id)).collect();
    let shown: std::collections::HashSet<_> = v.iter().copied().collect();
    v.extend(session.selection.ids.iter().filter(|id| !shown.contains(id)));
    v
}
/// Group the most recent result once, without copying paths or diagnostics.
/// The original result remains available to automation in its original order.
#[derive(Default)]
pub struct ExportRows {
    pub batch: u64,
    pub groups: [Vec<usize>; 3],
}

pub fn examples<'a>(
    s: &'a Session,
    opts: &'a ExportOptions,
    ids: &'a [PhotoId],
) -> impl Iterator<Item = lightcraft_workspace_api::files::NameExample> + 'a {
    ids.iter().take(4).enumerate().filter_map(|(index, id)| {
        let photo = s.catalog.photo(*id)?;
        Some(lightcraft_workspace_api::files::NameExample {
            index,
            source: photo.file_name.clone(),
            destination: opts.file_name_for(photo, index + 1),
        })
    })
}

pub fn line(files: &[Value], idx: usize) -> Option<lightcraft_workspace_api::files::OutputLine<'_>> {
    use lightcraft_workspace_api::files::OutputLine;
    let file = files.get(idx)?;
    Some(if let Some(message) = file["error"].as_str() {
        OutputLine::Failure(file["file"].as_str(), message)
    } else {
        OutputLine::Path(file["skipped"].as_str().or_else(|| file["path"].as_str()).unwrap_or_default())
    })
}

impl ExportRows {
    pub fn index(&mut self, result: &Value, workspace: bool) {
        let rows = self;
        rows.batch = rows.batch.wrapping_add(1);
        rows.groups = Default::default();
        if workspace && let Some(files) = result["files"].as_array() {
            for (idx, file) in files.iter().enumerate() {
                let group = if file["error"].is_string() {
                    0
                } else if file["skipped"].is_string() {
                    1
                } else if file["path"].is_string() {
                    2
                } else {
                    continue;
                };
                rows.groups[group].push(idx);
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use lightcraft_workspace_api::files::{CheckedFile, Placement};

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
pub struct FileReview {
    pub rows: Vec<CheckedFile>,
    pub numbered: Vec<usize>,
    pub replaced: Vec<usize>,
    pub skipped: Vec<usize>,
    pub errors: Vec<usize>,
}

#[cfg(not(target_arch = "wasm32"))]
impl FileReview {
    pub fn new(rows: Vec<CheckedFile>) -> Self {
        let mut report = Self { rows, ..Self::default() };
        for (index, row) in report.rows.iter().enumerate() {
            match row.action {
                Placement::Write => (),
                Placement::Skip => report.skipped.push(index),
                Placement::Replace => report.replaced.push(index),
                Placement::Renumber => report.numbered.push(index),
                Placement::Error(_) => report.errors.push(index),
            }
        }
        report
    }

    pub fn writes(&self) -> usize {
        self.rows.len() - self.skipped.len() - self.errors.len()
    }
}
#[cfg(not(target_arch = "wasm32"))]
pub type ReviewResult = Arc<std::sync::OnceLock<Result<FileReview, String>>>;

#[cfg(not(target_arch = "wasm32"))]
pub fn preflight(session: &mut Session, opts: &ExportOptions, dir: &str, wake: std::task::Waker) -> ReviewResult {
    let result = ReviewResult::default();
    let ids = selection(session);
    let plan = lightcraft_engine::export::DestinationCheck::for_photos(session, &ids, opts.clone(), dir.to_string());
    let sink = result.clone();
    if let Err(e) = std::thread::Builder::new().name("export-check".into()).spawn(move || {
        let result = lightcraft_engine::guard::catch("export-check", || {
            use lightcraft_engine::export::Placement as Action;
            let rows = plan
                .check()
                .into_iter()
                .map(|row| CheckedFile {
                    source_name: row.source_name,
                    path: row.path,
                    action: match row.action {
                        Action::Write => Placement::Write,
                        Action::Renumber => Placement::Renumber,
                        Action::Replace => Placement::Replace,
                        Action::Skip => Placement::Skip,
                        Action::Error(msg) => Placement::Error(msg),
                    },
                })
                .collect();
            FileReview::new(rows)
        });
        let _ = sink.set(result);
        wake.wake();
    }) {
        let _ = result.set(Err(e.to_string()));
    }
    result
}
