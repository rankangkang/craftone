//! Synchronize Folder in the app: the folder is scanned on a worker thread (a network share can
//! take minutes; no frame waits for it) while its dialog is open, and the dialog then says what
//! changed and what to do about it. Synchronize runs `folder.synchronize`, which acts on exactly
//! the scan the dialog showed (see `lightcraft_engine::sync`). Both the scan and the run show a row in the activity
//! stack (issue #345); its ✕ stops them like the dialog's Cancel.

use lightcraft_engine::sync::{SyncChoice, SyncMode, SyncProgress};
use lightcraft_workspace_runtime::folders::SyncEnd;
pub use lightcraft_workspace_runtime::folders::{SyncRun, SyncTask};
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

use crate::LightcraftApp;
use crate::state::{Dialog, SyncCounts};
use crate::theme::Tokens;

/// What a scan's row shows: (done, of how many, detail). While the folder is listed, which comes
/// first and on a network share can take minutes, a bar that moves on its own and how many
/// folders and files were listed (a count stuck at "0 of 64085" looks like a scan that stopped);
/// then the files and photos checked.
pub(crate) fn scan_row(progress: &SyncProgress, name: &str) -> (u64, u64, String) {
    match progress.listing() {
        Some((folders, files)) => (0, 0, format!("{} · {name}", listing_text(folders, files))),
        None => {
            let (done, total) = progress.counts();
            (done as u64, total as u64, name.to_string())
        }
    }
}

fn listing_text(folders: usize, files: usize) -> String {
    crate::i18n::tr_format!("Listing folders — folders: {folders}, files: {files}", folders = folders, files = files)
}

/// Changing modes discards the old results and any choices made against them.
pub(crate) fn set_mode(app: &mut LightcraftApp, p: &Value) -> Result<Value, String> {
    let mode: SyncMode = serde_json::from_value(p["mode"].clone()).map_err(|_| "mode must be fast or full")?;
    if mode != app.ui.settings.sync_mode {
        let old = std::mem::replace(&mut app.ui.settings.sync_mode, mode);
        if let Some(Dialog::SynchronizeFolder { path, name, disk, .. }) = app.ui.dialog.clone()
            && let Err(e) = open(app, &path, &name, disk)
        {
            app.ui.settings.sync_mode = old;
            return Err(e);
        }
    }
    Ok(json!({"mode":mode}))
}

/// Open the dialog for folder `path` (called `name` in it) and start scanning.
pub fn open(app: &mut LightcraftApp, path: &str, name: &str, disk: bool) -> Result<(), String> {
    cancel(app);
    let mode = app.ui.settings.sync_mode;
    app.sync = Some(SyncTask::scan(app.runtime_mut().session_mut(), path, name, disk, mode)?);
    let d = SyncChoice::default();
    app.ui.dialog = Some(Dialog::SynchronizeFolder {
        path: path.to_string(),
        name: name.to_string(),
        disk,
        counts: None,
        import_new: d.import_new,
        relink_moved: d.relink_moved,
        remove_missing: d.remove_missing,
        read_metadata: d.read_metadata,
        reload_changed: d.reload_changed,
        restore_removed: d.restore_removed,
    });
    Ok(())
}

/// Stop a running scan and let go of a finished one the dialog made (one an agent made with
/// `folder.scanChanges` is the agent's).
fn cancel(app: &mut LightcraftApp) {
    if let Some(t) = app.sync.take() {
        t.progress.files.cancel.store(true, Ordering::Relaxed);
    }
    if std::mem::take(&mut app.sync_owns_changes) {
        app.runtime_mut().session_mut().folder_changes = None;
    }
}

/// Collect a finished scan into the dialog (called every frame). A scan whose dialog was closed
/// is cancelled.
pub fn poll(app: &mut LightcraftApp, ctx: &egui::Context) {
    let open_for = match &app.ui.dialog {
        Some(Dialog::SynchronizeFolder { path, .. }) => Some(path.clone()),
        _ => None,
    };
    let Some(open_for) = open_for else {
        if app.sync.is_some() || app.sync_owns_changes {
            cancel(app);
        }
        return;
    };
    let Some(task) = app.sync.as_ref() else { return };
    if task.path != open_for {
        cancel(app);
        return;
    }
    if task.library != app.runtime().library_generation() || task.guard.is_cancelled() {
        // ✕ on its row: a scan stopped part-way has nothing to show
        cancel(app);
        app.ui.dialog = None;
        return;
    }
    let (done, total, detail) = scan_row(&task.progress, &task.name);
    task.guard.progress(done, total);
    task.guard.detail(&detail);
    ctx.request_repaint_after(std::time::Duration::from_millis(100));
    let changes = match task.rx.try_recv() {
        Ok(c) => c,
        Err(std::sync::mpsc::TryRecvError::Empty) => return,
        Err(_) => {
            app.sync = None;
            app.ui.dialog = None;
            app.toast(ctx, crate::i18n::tr("Scan failed"));
            return;
        }
    };
    app.sync = None;
    let c = SyncCounts {
        mode: changes.mode,
        sidecars: changes.sidecars,
        offline: changes.offline,
        new: changes.new.len(),
        duplicates: changes.duplicates,
        unreadable: changes.unreadable.len(),
        missing: changes.missing.len(),
        changed: changes.changed.len(),
        restorable: changes.restorable.len(),
        changed_paths: changes.changed.iter().map(|p| p.path.clone()).collect(),
        metadata: changes.metadata.len(),
        moved: changes.moved.len(),
    };
    app.runtime_mut().session_mut().folder_changes = Some(changes);
    app.sync_owns_changes = true;
    if let Some(Dialog::SynchronizeFolder { counts, .. }) = &mut app.ui.dialog {
        *counts = Some(c);
    }
}

/// How far the scan is: the folders and files listed while it lists the folder, else the files
/// and photos checked (done, of how many).
enum ScanStage {
    Listing(usize, usize),
    Checking(usize, usize),
}

fn progress(app: &LightcraftApp) -> Option<ScanStage> {
    app.sync.as_ref().map(|t| match t.progress.listing() {
        Some((folders, files)) => ScanStage::Listing(folders, files),
        None => {
            let (done, total) = t.progress.counts();
            ScanStage::Checking(done, total)
        }
    })
}

/// The dialog's body.
pub fn body(app: &mut LightcraftApp, ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::SynchronizeFolder {
        path,
        name,
        counts,
        import_new,
        relink_moved,
        remove_missing,
        read_metadata,
        reload_changed,
        restore_removed,
        ..
    } = dlg
    else {
        return;
    };
    let t = Tokens::get(ui.ctx());
    ui.set_min_width(420.0);
    ui.label(crate::i18n::tr("Bring the library up to date with this folder and the folders inside it:"));
    ui.label(egui::RichText::new(name.as_str()).strong());
    ui.label(egui::RichText::new(path.as_str()).color(t.text_dim));
    ui.add_space(6.0);
    let mode = app.ui.settings.sync_mode;
    let modes = [
        craft::ui::contract::Entry::new(SyncMode::Full, crate::i18n::tr("Full").to_string()),
        craft::ui::contract::Entry::new(SyncMode::Fast, crate::i18n::tr("Fast").to_string()),
    ];
    let label = crate::i18n::tr("Scan mode");
    let selected = ui
        .horizontal(|ui| {
            ui.label(label);
            crate::widgets::select(ui, "combo:syncMode", label, mode, &modes, None, None)
        })
        .inner;
    if let Some(next) = selected
        && next != mode
    {
        if let Err(e) = app.run("view.syncMode", json!({"mode":next})) {
            app.toast_error(ui.ctx(), e);
        }
        return;
    }
    if mode == SyncMode::Fast {
        ui.label(crate::i18n::tr("Fast compares names for known photos. Choose Full to check sizes, modification times and sidecar updates."));
    }
    let Some(c) = counts.as_ref() else {
        ui.horizontal(|ui| {
            crate::progress::spinner(ui, 14.0);
            match progress(app) {
                Some(ScanStage::Listing(folders, files)) => ui.label(listing_text(folders, files)),
                Some(ScanStage::Checking(done, total)) if total > 0 => ui.label(format!("{} {done} / {total}", crate::i18n::tr("Scanning…"))),
                _ => ui.label(crate::i18n::tr("Scanning…")),
            }
        });
        return;
    };
    if c.offline {
        ui.label(crate::i18n::tr("This folder isn't there: it was moved or renamed, or its disk isn't connected."));
        return;
    }
    let choice = |ui: &mut egui::Ui, on: &mut bool, n: usize, text: String, widget: &str| {
        let r = ui.add_enabled(n > 0, egui::Checkbox::new(on, text));
        crate::widgets::register(ui, widget, r.rect);
    };
    let count = |text: &str, n: usize| format!("{} ({n})", crate::i18n::tr(text));
    let dim = |ui: &mut egui::Ui, s: &str| ui.label(egui::RichText::new(s).color(t.text_dim));
    let skipped = |ui: &mut egui::Ui| {
        if c.duplicates > 0 {
            dim(ui, &count("Skipped: files already in the library elsewhere", c.duplicates));
        }
        if c.unreadable > 0 {
            dim(ui, &count("Skipped: files that can't be read", c.unreadable));
        }
    };
    if c.changed > 0 {
        dim(ui, &count("Original files changed on disk", c.changed));
        let row = ui.text_style_height(&egui::TextStyle::Body);
        egui::ScrollArea::both().max_height(4.0 * row).show_rows(ui, row, c.changed_paths.len(), |ui, rows| {
            for path in &c.changed_paths[rows] {
                // A literal line break is valid in a Unix filename. Keep the row a single
                // line and expose the original spelling in the tooltip.
                ui.add(egui::Label::new(path.replace(['\r', '\n'], "⏎")).extend()).on_hover_text(path);
            }
        });
    }
    if c.mode == SyncMode::Fast {
        dim(ui, &count("Photos with a listed XMP sidecar", c.sidecars));
    }
    if c.up_to_date() {
        // nothing to choose: the answer takes the choices' place, and the one button closes
        // (`only_shows`)
        if c.mode == SyncMode::Fast {
            ui.label(crate::i18n::tr("No photos to import, relink or remove."));
        } else {
            ui.label(crate::i18n::tr("The library is up to date with this folder."));
        }
        skipped(ui);
        return;
    }
    choice(ui, import_new, c.new, count("Import new photos", c.new), "syncImportNew");
    choice(ui, relink_moved, c.moved, count("Relink photos whose file was renamed or moved", c.moved), "syncRelinkMoved");
    if c.changed > 0 {
        let text = crate::i18n::tr_format!("Reload {n} changed originals", n = c.changed);
        choice(ui, reload_changed, c.changed, text, "syncReloadChanged");
    }
    choice(ui, remove_missing, c.missing, count("Remove missing photos from the library", c.missing), "syncRemoveMissing");
    if c.restorable > 0 {
        let text = crate::i18n::tr_format!("Restore {n} removed photos", n = c.restorable);
        choice(ui, restore_removed, c.restorable, text, "syncRestoreRemoved");
    }
    if c.mode == SyncMode::Full {
        choice(ui, read_metadata, c.metadata, count("Read metadata updates from XMP sidecars", c.metadata), "syncReadMetadata");
    }
    ui.add_space(6.0);
    if c.missing > 0 {
        dim(ui, crate::i18n::tr("Missing photos move to Recently Deleted and can be restored; no file on disk is touched."));
    }
    if c.metadata > 0 {
        dim(ui, crate::i18n::tr("Reading a sidecar replaces the photo's rating, labels, metadata and edits with what it says."));
    }
    skipped(ui);
}

/// Synchronize with the dialog's choices: the scan the dialog showed is handed to a worker
/// thread at once ([`SyncRun`]); nothing is read from disk on the UI thread. A scan that went
/// stale (the folder's photos changed meanwhile) is refused and made again, keeping the choices.
/// A folder that is up to date has nothing to hand over: confirming it only closes the dialog.
pub fn confirm(app: &mut LightcraftApp, dlg: &Dialog) -> Result<Value, String> {
    let Dialog::SynchronizeFolder {
        path,
        name,
        disk,
        counts: Some(counts),
        import_new,
        relink_moved,
        remove_missing,
        read_metadata,
        reload_changed,
        restore_removed,
        ..
    } = dlg
    else {
        return Err("the folder is still being scanned".into());
    };
    // (before the busy checks: nothing is imported or written, so a running import or
    // synchronize can't clash with it, and the dialog closes either way. Like every result the
    // dialog shows, it is the scan's: a file added since is found by the next Synchronize)
    if counts.up_to_date() {
        if counts.mode == SyncMode::Fast {
            return Ok(json!({"mode":"fast","namesUnchanged":true,"sidecars":counts.sidecars}));
        }
        return Ok(json!({"upToDate": true}));
    }
    if app.sync_run.is_some() {
        return Err(crate::i18n::tr("A folder is already being synchronized").to_string());
    }
    // (an import readies its files against the library as it was: both could add the same file)
    if app.import.is_some() {
        return Err(crate::i18n::tr("Wait for the import to finish").to_string());
    }
    let choice = SyncChoice {
        import_new: *import_new,
        relink_moved: *relink_moved,
        remove_missing: *remove_missing,
        read_metadata: *read_metadata,
        reload_changed: *reload_changed,
        restore_removed: *restore_removed,
    };
    app.sync_owns_changes = false;
    match SyncRun::start(app.runtime_mut().session_mut(), path, name, choice, counts.mode) {
        Ok(run) => app.sync_run = Some(run),
        Err(e) => {
            // look again, in the background, keeping what was ticked
            if open(app, path, name, *disk).is_ok()
                && let Some(Dialog::SynchronizeFolder {
                    import_new: i,
                    relink_moved: l,
                    remove_missing: m,
                    read_metadata: x,
                    reload_changed: rl,
                    restore_removed: rs,
                    ..
                }) = &mut app.ui.dialog
            {
                (*i, *l, *m, *x, *rl, *rs) = (*import_new, *relink_moved, *remove_missing, *read_metadata, *reload_changed, *restore_removed);
            }
            return Err(e);
        }
    };
    Ok(json!({"started": true}))
}

/// Tests: a synchronize that stays running while the returned sender lives, so a drop that is
/// released when another barrier goes meets a running Synchronize Folder deterministically
/// (without waiting for a real folder's walk). The caller clears `sync_run` when done.
#[cfg(test)]
pub(crate) fn stall_run(app: &mut LightcraftApp, name: &str) -> Box<dyn std::any::Any> {
    let (run, tx) = SyncRun::channel(&app.session, name);
    app.sync_run = Some(run);
    Box::new(tx)
}

/// Tests: a synchronize whose worker is over once the returned sender is dropped, having done
/// `done` of `total` pieces of work (what [`SyncRun::counts`] says): the end of a run, without a
/// real folder to race against. It has nothing to commit; the caller cancels it (or not) before
/// the drop.
#[cfg(test)]
pub(crate) fn ending_run(
    app: &mut LightcraftApp,
    name: &str,
    (done, total): (usize, usize),
) -> std::sync::mpsc::Sender<lightcraft_engine::sync::SyncStep> {
    let (run, tx) = SyncRun::simulated(&app.session, name, done, total);
    app.sync_run = Some(run);
    tx
}

/// Commit what the worker readied (called every frame); when it is done, one undo step and a
/// word on what happened.
pub fn poll_run(app: &mut LightcraftApp, ctx: &egui::Context) {
    let Some(mut run) = app.sync_run.take() else { return };
    ctx.request_repaint_after(std::time::Duration::from_millis(100));
    if !run.current(app.runtime().session()) {
        return;
    }
    let Some(SyncEnd { name, stopped, crashed, not_saved, report: r }) = run.advance(app.runtime_mut().session_mut()) else {
        app.sync_run = Some(run);
        return;
    };
    for (path, e) in &r.failed {
        log::warn!("synchronize {name}: {path}: {e}");
    }
    for e in &not_saved {
        log::warn!("synchronize {name}: not saved: {e}");
    }
    let mut parts: Vec<String> = [
        ("Imported", r.imported),
        ("Reloaded", r.reloaded),
        ("Relinked", r.relinked),
        ("Removed", r.removed),
        ("Restored", r.restored),
        ("Metadata read", r.read),
        ("Failed", r.failed.len()),
    ]
    .into_iter()
    .filter(|(_, n)| *n > 0)
    .map(|(what, n)| format!("{} {n}", crate::i18n::tr(what)))
    .collect();
    // how it ended comes first: never "up to date" for a run that was stopped or failed
    if crashed {
        parts.insert(0, crate::i18n::tr("Stopped by an error (see the log)").to_string());
    } else if stopped {
        parts.insert(0, crate::i18n::tr("Stopped").to_string());
    }
    if let Some(e) = not_saved.first() {
        parts.push(format!("{}: {e}", crate::i18n::tr("Not saved")));
    }
    let text = if parts.is_empty() { crate::i18n::tr("The library is up to date with this folder.").to_string() } else { parts.join(" · ") };
    if not_saved.is_empty() && !crashed {
        app.toast(ctx, format!("{name}: {text}"));
    } else {
        app.toast_for(ctx, format!("{name}: {text}"), 12.0);
    }
}
