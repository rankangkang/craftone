use lightcraft_engine::import::ImportWarning;
use lightcraft_workspace_api::dialogs::import as view;
use lightcraft_workspace_runtime::dialogs::import as runtime;
use lightcraft_workspace_runtime::intake::ImportState;
pub use lightcraft_workspace_runtime::intake::ImportTask;
use serde_json::{Value, json};

use super::{ImportDialog, LightcraftApp};

/// Start importing the dialog's checked files (the dialog's OK / `ui.dialog.confirm`). Refused while another
/// import runs: replacing `app.import` would stop its worker.
pub fn start(app: &mut LightcraftApp, d: &ImportDialog) -> Result<Value, String> {
    runtime::start_preflight(
        app.sync_run.is_some(),
        app.lightroom.is_some(),
        runtime::in_library(app.runtime().session(), d.library),
        app.import.is_some(),
        app.scan.as_ref().is_some_and(|t| t.browse),
    )
    .map_err(|blocker| crate::i18n::tr(blocker.message()).to_string())?;
    let selection = d.selection();
    let draft = d.draft();
    let mut task = runtime::start_task(app.runtime_mut().session_mut(), &d.candidates, &selection, &draft, d.library)?;
    let total = task.total;
    task.set_listing(app.review_listed.take());
    app.import = Some(task);
    app.renderer.forget_imports();
    Ok(json!({"importing": total}))
}

/// Start importing `paths` (files or folders) in the background, e.g. dropped on the window.
pub fn start_paths(app: &mut LightcraftApp, paths: Vec<String>) -> Result<Value, String> {
    runtime::start_paths_preflight(app.sync_run.is_some(), app.import.is_some(), app.scan.is_some(), app.review_pending.is_some())
        .map_err(|blocker| crate::i18n::tr(blocker.message()).to_string())?;
    let undo0 = app.runtime().session().undo.len();
    let total = paths.len();
    app.import = Some(ImportTask::new(app.runtime().session(), paths, json!({"mode": "add"}), undo0, false));
    Ok(json!({"importing": total}))
}

/// Advance the import in progress (called every frame): start its worker, then add the batches it
/// has readied to the catalog.
pub fn tick(app: &mut LightcraftApp, ctx: &egui::Context) {
    let Some(mut task) = app.import.take() else { return };
    let wake = if task.listed() { None } else { Some(crate::tasks::waker(ctx)) };
    let warnings_before = task.warnings.len();
    let state = task.advance(app.runtime_mut().session_mut(), wake.as_ref().unwrap_or(std::task::Waker::noop()));
    log_warnings(&task.warnings[warnings_before..]);
    for diagnostic in task.diagnostics.drain(..) {
        log::warn!("{diagnostic}");
    }
    match state {
        Ok(ImportState::Running) => {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            app.import = Some(task);
        }
        Ok(ImportState::Complete) => finish(app, ctx, task),
        Ok(ImportState::Obsolete) => {}
        Err(e) => {
            log::warn!("import: {e}");
            app.toast(ctx, crate::i18n::tr_format!("Import failed: {e}", e = e));
        }
    }
}

/// Every XMP warning in the log with its photo (#3050): the toast counts photos without naming them
/// and caps its lines and fields, so the log (Help ▸ Open Log Folder) keeps the whole list.
fn log_warnings(warnings: &[ImportWarning]) {
    for w in warnings {
        log::warn!("import: XMP warning {:?} for {}: profile {:?}, mode {:?}, fields {:?}", w.code, w.path, w.profile, w.mode, w.fields);
    }
}

fn xmp_warning_text(warning: &view::Warning) -> String {
    let path = &warning.path;
    match warning.code {
        view::WarningCode::CameraProfile => crate::i18n::tr_format!(
            "XMP profile \"{profile}\" was not applied for {path}; colors may differ from Lightroom.",
            profile = warning.profile.as_deref().unwrap_or_default(),
            path = path,
        ),
        view::WarningCode::UprightGeometry => match warning.mode.unwrap_or(view::UprightMode::Unknown) {
            view::UprightMode::Off => crate::i18n::tr_format!(
                "Lightroom geometry for {path} was not preserved; saved transform is ignored because Upright is Off.",
                path = path,
            ),
            view::UprightMode::Guided => crate::i18n::tr_format!(
                "Lightroom geometry for {path} was not preserved; Guided Upright saved transform is unsupported.",
                path = path,
            ),
            view::UprightMode::Auto => crate::i18n::tr_format!(
                "Lightroom geometry was not preserved for {path}; {mode} will be recalculated.",
                path = path,
                mode = crate::i18n::tr("Auto")
            ),
            view::UprightMode::Level => crate::i18n::tr_format!(
                "Lightroom geometry was not preserved for {path}; {mode} will be recalculated.",
                path = path,
                mode = crate::i18n::tr("Level")
            ),
            view::UprightMode::Vertical => crate::i18n::tr_format!(
                "Lightroom geometry was not preserved for {path}; {mode} will be recalculated.",
                path = path,
                mode = crate::i18n::tr("Vertical")
            ),
            view::UprightMode::Full => crate::i18n::tr_format!(
                "Lightroom geometry was not preserved for {path}; {mode} will be recalculated.",
                path = path,
                mode = crate::i18n::tr("Full")
            ),
            view::UprightMode::Unknown => {
                crate::i18n::tr_format!("Lightroom geometry for {path} was not preserved; saved Upright transform is unsupported.", path = path,)
            }
        },
        view::WarningCode::UnmappedXmp => {
            crate::i18n::tr_format!("XMP adjustments were not imported for {path}: {fields}.", path = path, fields = field_list(&warning.fields),)
        }
    }
}

/// The field names one warning line lists: in the grouping key's canonical order, capped with
/// "+N more" (#3050).
fn field_list(fields: &[String]) -> String {
    let (shown, omitted) = view::warning_fields(fields);
    let mut list = shown.join(", ");
    if omitted > 0 {
        list.push_str(", ");
        list.push_str(&crate::i18n::tr_format!("+{n} more", n = omitted));
    }
    list
}

/// One line for a group of `n` photos the same warning covers: a single photo keeps the detailed
/// per-photo message with its path; several collapse into the count instead of repeating (#3050).
fn warning_line(group: &view::WarningGroup) -> String {
    if group.count == 1 {
        return xmp_warning_text(&group.warning);
    }
    let (w, n) = (&group.warning, group.count);
    // a group here has two photos or more: "photos" is literal (a `{s}` capture breaks once a catalog
    // translates the message, `build.rs` moving its text into a macro)
    match w.code {
        view::WarningCode::CameraProfile => crate::i18n::tr_format!(
            "XMP profile \"{profile}\" was not applied for {n} photos; colors may differ from Lightroom.",
            n = n,
            profile = w.profile.as_deref().unwrap_or_default(),
        ),
        view::WarningCode::UprightGeometry => {
            let recalculated = |mode: &str| {
                crate::i18n::tr_format!("Lightroom geometry was not preserved for {n} photos; {mode} will be recalculated.", n = n, mode = mode,)
            };
            match w.mode.unwrap_or(view::UprightMode::Unknown) {
                view::UprightMode::Auto => recalculated(crate::i18n::tr("Auto")),
                view::UprightMode::Level => recalculated(crate::i18n::tr("Level")),
                view::UprightMode::Vertical => recalculated(crate::i18n::tr("Vertical")),
                view::UprightMode::Full => recalculated(crate::i18n::tr("Full")),
                _ => crate::i18n::tr_format!(
                    "Lightroom geometry for {n} photos was not preserved; the saved transform is unsupported or ignored.",
                    n = n,
                ),
            }
        }
        view::WarningCode::UnmappedXmp => {
            crate::i18n::tr_format!("XMP adjustments were not imported for {n} photos: {fields}.", n = n, fields = field_list(&w.fields),)
        }
    }
}

fn xmp_warnings_text(warnings: &[ImportWarning]) -> String {
    let summary = runtime::warning_summary(warnings);
    let mut lines: Vec<String> = summary.lines.iter().map(warning_line).collect();
    if summary.more > 0 {
        lines.push(crate::i18n::tr_format!("+{n} more", n = summary.more));
    }
    crate::i18n::tr_format!("Import warnings ({n}):\n{warnings}", n = summary.total, warnings = lines.join("\n"),)
}

/// The name of the import's one undo step.
fn undo_label(task: &ImportTask) -> String {
    if task.imported == 0 && task.restored > 0 {
        crate::i18n::tr_format!("Restore {} Photo{}", task.restored, crate::i18n::plural_s(task.restored))
    } else if task.restored > 0 {
        crate::i18n::tr_format!("Add {} Photo{}, restore {}", task.imported, crate::i18n::plural_s(task.imported), task.restored)
    } else {
        crate::i18n::tr_format!("Add {} Photo{}", task.imported, crate::i18n::plural_s(task.imported))
    }
}

/// The import is done (or cancelled): one undo step, show and select the first photo (unless the
/// user chose another meanwhile), say what happened.
fn finish(app: &mut LightcraftApp, ctx: &egui::Context, task: ImportTask) {
    task.finish_history(app.runtime_mut().session_mut(), &undo_label(&task));
    if task.auto || task.browse {
        quiet_finish(app, ctx, &task);
        return;
    }
    if let Some(f) = task.first.filter(|_| !task.moved_on) {
        // a view the new photos aren't in (an album, Picks, a Local folder) would leave the active
        // photo off screen: show All Photos, as Lightroom shows the import's own collection (#1446)
        if !app.runtime_mut().session_mut().visible().contains(&lightcraft_catalog::PhotoId(f)) {
            let _ = app.run("library.source", json!({"kind": "all"}));
        }
        let _ = app.run("library.select", json!({"ids": [f]}));
    }
    // nothing new, only files the library already has: show where they are (Recently Deleted is
    // easy to miss, and the side panel that lists it starts collapsed)
    if task.imported == 0
        && task.restored == 0
        && task.failed == 0
        && task.warnings.is_empty()
        && !task.cancelled
        && show_existing(app, ctx, &task.existing)
    {
        return;
    }
    let mut msg = import_summary(app, &task);
    if task.warnings.is_empty() {
        app.toast(ctx, msg);
    } else {
        msg.push_str("\n\n");
        msg.push_str(&xmp_warnings_text(&task.warnings));
        app.toast_for(ctx, msg, 8.0);
    }
}

/// The end of an automatic import or of one that only browses: a toast only when there is something to warn about.
fn quiet_finish(app: &mut LightcraftApp, ctx: &egui::Context, task: &ImportTask) {
    if !task.warnings.is_empty() {
        app.toast_for(ctx, xmp_warnings_text(&task.warnings), 8.0);
    } else if task.auto && task.imported > 0 {
        app.toast(ctx, crate::i18n::tr_format!("Auto Import: added {} photo{}", task.imported, crate::i18n::plural_s(task.imported)));
    } else if !task.auto && task.failed > 0 {
        app.toast(ctx, crate::i18n::tr_format!("{} photo{} not readable", task.failed, crate::i18n::plural_s(task.failed)));
    }
}

/// What an import did, in a sentence.
fn import_summary(app: &LightcraftApp, task: &ImportTask) -> String {
    let mut msg = if task.cancelled {
        crate::i18n::tr_format!("Import cancelled · {} photo{} added", task.imported, crate::i18n::plural_s(task.imported))
    } else if task.imported == 0 && task.restored > 0 {
        crate::i18n::tr_format!("Restored {} photo{} from Recently Deleted", task.restored, crate::i18n::plural_s(task.restored))
    } else {
        crate::i18n::tr_format!("Imported {} photo{}", task.imported, crate::i18n::plural_s(task.imported))
    };
    if task.restored > 0 && (task.imported > 0 || task.cancelled) {
        msg.push_str(&crate::i18n::tr_format!(" · {} restored from Recently Deleted", task.restored));
    }
    if task.params["mode"] == "move" {
        msg.push_str(&crate::i18n::tr_format!(" · {} moved", task.moved));
        if task.kept > 0 {
            msg.push_str(&crate::i18n::tr_format!(" · {} original{} left at the source", task.kept, crate::i18n::plural_s(task.kept)));
        }
    }
    if task.params["backup"].is_string() {
        msg.push_str(&crate::i18n::tr_format!(" · {} backed up", task.backed_up));
        if task.no_backup > 0 {
            msg.push_str(&crate::i18n::tr_format!(" · {} without a backup copy", task.no_backup));
        }
    }
    if task.duplicates > 0 {
        msg.push_str(&crate::i18n::tr_format!(" · {} duplicate{} skipped", task.duplicates, crate::i18n::plural_s(task.duplicates)));
        let deleted = deleted_of(app, &task.existing).len();
        if deleted > 0 {
            msg.push_str(&crate::i18n::tr_format!(" ({} in Recently Deleted)", deleted));
        }
    }
    if task.failed > 0 {
        msg.push_str(&crate::i18n::tr_format!(" · {} not readable", task.failed));
    }
    msg
}

/// The photos among `ids` that are in Recently Deleted (each once).
fn deleted_of(app: &LightcraftApp, ids: &[u64]) -> Vec<u64> {
    let mut v: Vec<u64> =
        ids.iter().copied().filter(|&id| app.runtime().session().catalog.photo(lightcraft_catalog::PhotoId(id)).is_some_and(|p| p.deleted)).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Select the library photos an import skipped as duplicates of, in Recently Deleted (side panel
/// opened, with how to get them back) or in All Photos, and say so. `false` when there are none.
fn show_existing(app: &mut LightcraftApp, ctx: &egui::Context, existing: &[u64]) -> bool {
    let deleted = deleted_of(app, existing);
    let (kind, mut ids) = if deleted.is_empty() { ("all", existing.to_vec()) } else { ("recentlyDeleted", deleted) };
    ids.sort_unstable();
    ids.dedup();
    ids.retain(|&id| app.runtime().session().catalog.photo(lightcraft_catalog::PhotoId(id)).is_some());
    if ids.is_empty() || app.run("library.source", json!({"kind": kind})).is_err() {
        return false;
    }
    let _ = app.run("library.select", json!({"ids": ids}));
    app.ui.left_panel = true;
    let n = ids.len();
    let plural = if n == 1 { "" } else { "s" };
    let msg = if kind == "all" {
        crate::i18n::tr_format!("Already in the library: {} photo{} selected in All Photos", n, plural)
    } else {
        crate::i18n::tr_format!(
            "Already in the library, in Recently Deleted: {} photo{} selected · right-click → Restore, or Delete Permanently to import afresh",
            n,
            plural
        )
    };
    app.toast_for(ctx, msg, 6.0);
    true
}
