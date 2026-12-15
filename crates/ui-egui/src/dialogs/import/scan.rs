use super::{ImportDialog, LightcraftApp, Ordering, ScanProgress, Value, json};
use lightcraft_workspace_runtime::scan;
pub(crate) use scan::{ScanEnd, StoppingScans};

/// A folder scan running on a worker thread (a network share can take minutes to read; the
/// window must keep answering meanwhile).
pub struct ScanTask {
    library: u64,
    errors: Option<std::sync::mpsc::Receiver<String>>,
    progress: std::sync::Arc<ScanProgress>,
    rx: std::sync::mpsc::Receiver<ScanEnd>,
    /// Open the review with "copy into the library" checked (a camera / card).
    pub copy: bool,
    /// Open the review with this album chosen (an album's context menu ▸ Import…).
    pub album: Option<u64>,
    /// Browsing a folder (Local): the photos are read in place instead of opening the review.
    pub(super) browse: bool,
    /// What is being scanned (the review's source).
    sources: Vec<String>,
    /// The scan's row in the activity stack (its ✕ and `activity.cancel` set `progress.cancel`).
    guard: lightcraft_engine::activity::TaskGuard,
    /// Browsing: the folder as the worker resolved it, once it has. The view shows it as given until then
    /// (resolving reads the disk, which a stalled network mount can block: never on this thread).
    resolved: Option<std::sync::mpsc::Receiver<String>>,
}

fn stop_scan(app: &mut LightcraftApp) {
    if let Some(t) = app.scan.take() {
        t.progress.cancel.store(true, Ordering::Relaxed);
        if t.library == app.session.library_generation() {
            app.scans_stopping.stop(t.library, t.rx);
        }
    }
}

/// The activity row of a scan: the review's ("Scanning folder") or the Local view's ("Reading folder").
fn scan_guard(app: &LightcraftApp, progress: &ScanProgress, browse: bool) -> lightcraft_engine::activity::TaskGuard {
    let label = if browse { "Reading folder" } else { "Scanning folder" };
    app.session.activity.start("scan", label, lightcraft_engine::activity::Cancel::Flag(progress.cancel.clone()))
}

/// An import and a Synchronize Folder never run at once: each readies its files against the
/// library as it was when it started, so both could add the same file.
pub(crate) fn busy_synchronizing(app: &LightcraftApp) -> Result<(), String> {
    if app.sync_run.is_some() { Err(crate::i18n::tr("A folder is being synchronized").to_string()) } else { Ok(()) }
}

/// Settings → Import → "Show the import review when a camera or card is connected", called with
/// each device scan while it's on. The first look only notes the cards already in. A card that
/// shows up after that opens Import from Device once nothing else is open, and a card that is
/// taken out and put back in asks again.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn cards_seen(app: &mut LightcraftApp, now: Vec<lightcraft_engine::devices::Device>) {
    let Some(known) = app.ui.known_cards.as_mut() else {
        app.ui.known_cards = Some(now.into_iter().map(|d| d.root).collect());
        return;
    };
    known.retain(|root| now.iter().any(|d| d.root == *root));
    let Some(card) = now.into_iter().find(|d| !known.contains(&d.root)) else { return };
    // busy: ask when the window is free (the card isn't noted until then)
    if app.import.is_some() || app.scan.is_some() || app.sync_run.is_some() || app.lightroom.is_some() || app.ui.dialog.is_some() {
        return;
    }
    known.push(card.root);
    if let Err(e) = app.run("file.addFromDevice", json!({"path": card.path})) {
        log::warn!("import from {}: {e}", card.name);
    }
}

/// Scan `paths` in the background, then open the review dialog (see [`poll_scan`]).
pub fn open(app: &mut LightcraftApp, paths: Vec<String>) -> Result<Value, String> {
    if app.scan.is_some() {
        return Err("a scan is already running".into());
    }
    if app.review_pending.is_some() {
        return Err("an import review is waiting for the open dialog to close".into());
    }
    let sources = paths;
    let (progress, rx) = scan::review(&mut app.session, &sources)?;
    let guard = scan_guard(app, &progress, false);
    app.scan = Some(ScanTask {
        library: app.session.library_generation(),
        errors: None,
        progress,
        rx,
        copy: false,
        album: None,
        browse: false,
        sources,
        guard,
        resolved: None,
    });
    Ok(json!({"scanning": true}))
}

/// Show a folder's photos in the Local view (`library.browse` from the UI): the view switches at
/// once, the folder is listed and read on a worker thread (a network share can take minutes),
/// and the photos then join the view in small batches under a progress window. A browse already
/// running is replaced; the import review's scan is not.
pub fn browse(app: &mut LightcraftApp, path: &str, subfolders: Option<bool>) -> Result<Value, String> {
    // one spelling for the view, the listing and the catalog's records: `a/lib/../outside` is `a/outside`. Taken out
    // by name here, without reading the disk (a link on a stalled network mount would freeze the window): the worker
    // resolves the folder, checks it is one, and the view takes its spelling when it says (see `poll_scan`)
    let dir = lightcraft_engine::import::browse_spelling(std::path::Path::new(path)).map_err(|e| e.to_string())?;
    if app.scan.as_ref().is_some_and(|t| !t.browse) || app.import.as_ref().is_some_and(|t| !t.browse) {
        return Err("an import is running".into());
    }
    let dir_s = dir.to_string_lossy().trim_end_matches(['/', '\\']).to_string();
    let subfolders = subfolders.unwrap_or_else(|| app.session.browse.as_ref().is_some_and(|b| b.subfolders));
    let running = app.scan.as_ref().is_some_and(|t| t.browse) || app.import.as_ref().is_some_and(|t| t.browse);
    // (a path through `..` can name another folder than its spelling, past a link: only the worker can tell, so it
    // browses again; CodeRabbit on #3583)
    let through_dotdot = std::path::Path::new(path).components().any(|c| c == std::path::Component::ParentDir);
    if running && !through_dotdot && app.session.browse.as_ref().is_some_and(|b| b.path == dir_s && b.subfolders == subfolders) {
        // already reading this folder: clicking it again must not restart the progress
        app.session.source = lightcraft_engine::LibrarySource::Folder;
        app.session.keep_active_in_view();
        return Ok(json!({"path": dir_s, "subfolders": subfolders, "scanning": true}));
    }
    stop_scan(app);
    app.import = None;
    let (worker, scan::Listing { progress, rx, resolved, errors }) = scan::Browse::prepare(&mut app.session, dir_s.clone(), path, subfolders);
    #[cfg(test)]
    let given = path.to_owned();
    let job = move || {
        #[cfg(test)]
        held_resolve(&given);
        worker.run()
    };
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::Builder::new().name("lc-browse".into()).spawn(job).map_err(|e| e.to_string())?;
    #[cfg(target_arch = "wasm32")]
    job();
    let guard = scan_guard(app, &progress, true);
    app.scan = Some(ScanTask {
        library: app.session.library_generation(),
        errors: Some(errors),
        progress,
        rx,
        copy: false,
        album: None,
        browse: true,
        sources: Vec::new(),
        guard,
        resolved: Some(resolved),
    });
    app.renderer.forget_imports();
    Ok(json!({"path": dir_s, "subfolders": subfolders, "scanning": true}))
}

/// Tests: browsed folders whose resolution waits (as on a stalled network mount) while they are listed here.
#[cfg(test)]
pub(crate) static HELD_RESOLVES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

#[cfg(test)]
fn held_resolve(given: &str) {
    let held = || HELD_RESOLVES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().any(|p| p == given);
    let start = std::time::Instant::now();
    while held() && start.elapsed() < std::time::Duration::from_secs(30) {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Collect a finished scan and open the review (called every frame).
pub fn poll_scan(app: &mut LightcraftApp, ctx: &egui::Context) {
    show_pending_review(app, ctx);
    if app.scans_stopping.collect(&mut app.session) {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    if app.scan.as_ref().is_some_and(|task| task.library != app.session.library_generation()) {
        stop_scan(app);
        return;
    }

    let Some(task) = app.scan.as_ref() else { return };
    ctx.request_repaint_after(std::time::Duration::from_millis(100));
    // the worker resolved the browsed folder: the view takes its spelling (before its listing, sent after it)
    if let Some(root) = task.resolved.as_ref().and_then(|r| r.try_recv().ok())
        && let Some(b) = app.session.browse.as_mut().filter(|b| b.path != root)
    {
        b.path = root;
        app.session.keep_active_in_view();
    }
    let Some(task) = app.scan.as_ref() else { return };
    let end = match task.rx.try_recv() {
        Ok(o) => o,
        Err(std::sync::mpsc::TryRecvError::Empty) => {
            if task.guard.is_cancelled() {
                // ✕: the worker stops at its next file; don't wait for it (a NAS read can take a while)
                stop_scan(app);
                return;
            }
            let (total, done) = (task.progress.total.load(Ordering::Relaxed), task.progress.done.load(Ordering::Relaxed));
            task.guard.progress(done as u64, total as u64);
            // while the folders are listed the total isn't known: say what is happening instead
            task.guard.detail(if total == 0 { crate::i18n::tr("Looking for photos…") } else { "" });
            return;
        }
        Err(_) => {
            // a cancelled scan whose worker ended without a result was not a failure
            let cancelled = task.guard.is_cancelled() || task.progress.cancel.load(Ordering::Relaxed);
            app.scan = None;
            if !cancelled {
                app.toast(ctx, crate::i18n::tr("Scan failed"));
            }
            return;
        }
    };
    let Some(task) = app.scan.take() else { return };
    if let Some(errors) = task.errors {
        for error in errors.try_iter() {
            log::warn!("{error}");
        }
    }
    let cancelled = task.progress.cancel.load(Ordering::Relaxed);
    let out = match end {
        ScanEnd::Done(out) => out,
        ScanEnd::Stopped { probes, failed } => {
            app.session.import_probes.extend(probes);
            if failed && !cancelled {
                app.toast(ctx, crate::i18n::tr("Scan failed"));
            }
            return;
        }
    };
    // the probes go back to the session however the scan ended (the ones of a scan stopped earlier may be there)
    app.session.import_probes.extend(out.probes);
    if cancelled {
        return;
    }
    if task.browse {
        if let Some(import) = scan::local_import(&mut app.session, out.candidates) {
            app.import = Some(import);
        }
        return;
    }
    if out.candidates.is_empty() {
        // (what the scan left out is said here too: a scan that found no photos may have had folders it
        // could not read, or files that are not photos, and the note is the same one the review shows)
        let left_out = ImportDialog { scan_limited: out.truncated, unreadable: out.unreadable, unsupported: out.unsupported, ..Default::default() };
        let text = match super::scan_note(&left_out) {
            Some(note) => format!("{} · {note}", crate::i18n::tr("No photos found")),
            None => crate::i18n::tr("No photos found").to_string(),
        };
        app.toast(ctx, text);
        return;
    }
    app.renderer.forget_imports();
    let mut d = ImportDialog::new(out.candidates);
    (d.scan_limited, d.unreadable, d.unsupported) = (out.truncated, out.unreadable, out.unsupported);
    let trashed = d
        .candidates
        .iter()
        .map(|c| {
            c.duplicate.is_some()
                && c.existing.is_some_and(|id| app.session.catalog.photo(lightcraft_catalog::PhotoId(id)).is_some_and(|p| p.deleted))
        })
        .collect();
    d.set_trashed(trashed);
    d.set_transfer(task.copy, false);
    // only an album the review offers (it may have been deleted while the scan ran)
    d.album = task.album.filter(|id| app.session.catalog.album(lightcraft_catalog::AlbumId(*id)).is_some_and(|a| !a.folder && !a.is_smart()));
    d.sources = task.sources;
    d.library = Some(app.session.library_generation());
    app.review_pending_listed = Some(out.listed);
    app.review_pending = Some(crate::state::Dialog::Import { opts: Box::new(d) });
    show_pending_review(app, ctx);
}

/// Open the review of a finished scan once no other dialog is open (a face model's licence, Settings…
/// opened while the scan ran stays), checked again shortly while it waits. A review whose library was
/// closed meanwhile (Settings can open another) is dropped.
fn show_pending_review(app: &mut LightcraftApp, ctx: &egui::Context) {
    if app.review_pending.is_none() {
        return;
    }
    if let Some(crate::state::Dialog::Import { opts }) = &app.review_pending
        && !opts.in_library(app)
    {
        app.review_pending = None;
        app.review_pending_listed = None;
        return;
    }
    if app.ui.dialog.is_none() {
        app.ui.dialog = app.review_pending.take();
        app.review_listed = app.review_pending_listed.take();
    } else {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
}

/// Tests: a review scan that never ends while the returned value lives, so a drop meets it running.
#[cfg(test)]
pub(crate) fn stall_scan(app: &mut LightcraftApp) -> Box<dyn std::any::Any> {
    stall_scan_of(app, false)
}

/// Tests: the same, for a Local folder browse scan (`browse`) instead of the review's scan.
#[cfg(test)]
pub(crate) fn stall_scan_of(app: &mut LightcraftApp, browse: bool) -> Box<dyn std::any::Any> {
    Box::new(scan_by_hand(app, browse))
}

/// Tests: a scan whose worker is the test: what it sends through the returned channel is the scan's end.
#[cfg(test)]
pub(crate) fn scan_by_hand(app: &mut LightcraftApp, browse: bool) -> std::sync::mpsc::Sender<ScanEnd> {
    let progress = std::sync::Arc::new(ScanProgress::default());
    let (tx, rx) = std::sync::mpsc::channel::<ScanEnd>();
    let guard = scan_guard(app, &progress, false);
    app.scan = Some(ScanTask {
        library: app.session.library_generation(),
        errors: None,
        progress,
        rx,
        copy: false,
        album: None,
        browse,
        sources: Vec::new(),
        guard,
        resolved: None,
    });
    tx
}

/// Whether an import or any scan (the review's, or a Local folder browse) is running, or a finished scan's
/// review waits for a dialog to close, which a drop of photos must not replace: `open` refuses while a scan
/// runs, and a browse that finishes replaces `app.import`.
pub fn running(app: &LightcraftApp) -> bool {
    app.import.is_some() || app.scan.is_some() || app.review_pending.is_some()
}

impl ScanTask {
    /// `{done, total}` for `ui.inspect` (total is 0 while the folders are still being listed).
    pub fn status(&self) -> Value {
        json!({"done": self.progress.done.load(Ordering::Relaxed), "total": self.progress.total.load(Ordering::Relaxed)})
    }
}
