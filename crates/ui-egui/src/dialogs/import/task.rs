use super::scan::{busy_synchronizing, running};
use super::{ImportDialog, ImportUprightMode, ImportWarning, ImportWarningCode, LightcraftApp, Value, json};
use lightcraft_workspace_api::files::{ImportReview, Transfer};

use lightcraft_workspace_runtime::intake::ImportState;
pub use lightcraft_workspace_runtime::intake::ImportTask;

/// Start importing the dialog's checked files (the dialog's OK / `ui.dialog.confirm`). Refused while another
/// import runs: replacing `app.import` would stop its worker.
pub fn start(app: &mut LightcraftApp, d: &ImportDialog) -> Result<Value, String> {
    busy_synchronizing(app)?;
    // a Lightroom catalog import owns the catalog until it ends (its photos may share a file's content), as for a drop
    if app.lightroom.is_some() {
        return Err(crate::i18n::tr("Finish Lightroom catalog import before adding photos").to_string());
    }
    if !d.in_library(app) {
        return Err("another library was opened since the photos were scanned: nothing was imported".into());
    }
    // a browse scan that finishes starts its own import, replacing this one
    if app.import.is_some() || app.scan.as_ref().is_some_and(|t| t.browse) {
        return Err(crate::i18n::tr("An import is running").to_string());
    }
    let queue = d.selected_paths();
    let transfer = match (d.copy, d.move_files) {
        (false, _) => Transfer::Add,
        (true, false) => Transfer::Copy { dng: d.dng },
        (true, true) => Transfer::Move,
    };
    let total = queue.len();
    let mut task = ImportTask::from_review(
        &mut app.session,
        queue,
        ImportReview {
            library: d.library,
            transfer,
            album: d.album,
            keywords: &d.keywords,
            recipe: &d.recipe,
            on_deleted: &d.on_deleted,
            new_album: &d.new_album,
            preset: &d.preset,
            metadata_preset: &d.metadata_preset,
            destination: &d.destination,
            organize: &d.organize,
            folder_template: &d.folder_template,
            rename: &d.rename,
            backup: &d.backup,
        },
    )?;
    task.set_listing(app.review_listed.take());
    app.import = Some(task);
    app.renderer.forget_imports();
    Ok(json!({"importing": total}))
}

/// Start importing `paths` (files or folders) in the background, e.g. dropped on the window.
pub fn start_paths(app: &mut LightcraftApp, paths: Vec<String>) -> Result<Value, String> {
    busy_synchronizing(app)?;
    if running(app) {
        return Err(crate::i18n::tr("An import is running").to_string());
    }
    let undo0 = app.session.undo.len();
    let total = paths.len();
    app.import = Some(ImportTask::new(&app.session, paths, json!({"mode": "add"}), undo0, false));
    Ok(json!({"importing": total}))
}

/// Advance the import in progress (called every frame): start its worker, then add the batches it
/// has readied to the catalog.
pub fn tick(app: &mut LightcraftApp, ctx: &egui::Context) {
    let Some(mut task) = app.import.take() else { return };
    let wake = if task.listed() { None } else { Some(crate::tasks::waker(ctx)) };
    let warnings_before = task.warnings.len();
    let state = task.advance(&mut app.session, wake.as_ref().unwrap_or(std::task::Waker::noop()));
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

fn xmp_warning_text(warning: &ImportWarning) -> String {
    let path = &warning.path;
    match warning.code {
        ImportWarningCode::CameraProfile => crate::i18n::tr_format!(
            "XMP profile \"{profile}\" was not applied for {path}; colors may differ from Lightroom.",
            profile = warning.profile.as_deref().unwrap_or_default(),
            path = path,
        ),
        ImportWarningCode::UprightGeometry => match warning.mode.unwrap_or(ImportUprightMode::Unknown) {
            ImportUprightMode::Off => crate::i18n::tr_format!(
                "Lightroom geometry for {path} was not preserved; saved transform is ignored because Upright is Off.",
                path = path,
            ),
            ImportUprightMode::Guided => crate::i18n::tr_format!(
                "Lightroom geometry for {path} was not preserved; Guided Upright saved transform is unsupported.",
                path = path,
            ),
            ImportUprightMode::Auto => crate::i18n::tr_format!(
                "Lightroom geometry was not preserved for {path}; {mode} will be recalculated.",
                path = path,
                mode = crate::i18n::tr("Auto")
            ),
            ImportUprightMode::Level => crate::i18n::tr_format!(
                "Lightroom geometry was not preserved for {path}; {mode} will be recalculated.",
                path = path,
                mode = crate::i18n::tr("Level")
            ),
            ImportUprightMode::Vertical => crate::i18n::tr_format!(
                "Lightroom geometry was not preserved for {path}; {mode} will be recalculated.",
                path = path,
                mode = crate::i18n::tr("Vertical")
            ),
            ImportUprightMode::Full => crate::i18n::tr_format!(
                "Lightroom geometry was not preserved for {path}; {mode} will be recalculated.",
                path = path,
                mode = crate::i18n::tr("Full")
            ),
            ImportUprightMode::Unknown => {
                crate::i18n::tr_format!("Lightroom geometry for {path} was not preserved; saved Upright transform is unsupported.", path = path,)
            }
        },
        ImportWarningCode::UnmappedXmp => {
            crate::i18n::tr_format!("XMP adjustments were not imported for {path}: {fields}.", path = path, fields = field_list(&warning.fields),)
        }
    }
}

/// The most warning lines the finish toast shows before a "+N more" line (#3050): the overlay
/// must not grow with the import.
const MAX_WARNING_LINES: usize = 6;

/// The most field names one warning line lists before "+N more", for one photo or several.
const MAX_WARNING_FIELDS: usize = 8;

/// Warnings that say the same thing about different photos, one entry per distinct message in
/// first-seen order: the warning to render and how many photos it covers. A profile groups by
/// name, Upright by what its line says, unmapped fields by the field set; a group of one keeps its photo's
/// path in [`xmp_warning_text`].
fn grouped_warnings(warnings: &[ImportWarning]) -> Vec<(&ImportWarning, usize)> {
    let mut by_key: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut groups: Vec<(&ImportWarning, usize)> = Vec::new();
    for w in warnings {
        let key = match w.code {
            ImportWarningCode::CameraProfile => format!("profile:{}", w.profile.as_deref().unwrap_or_default()),
            ImportWarningCode::UprightGeometry => match w.mode.unwrap_or(ImportUprightMode::Unknown) {
                // a counted line names the mode only where it will be recalculated; Off, Guided and an
                // unknown mode all read "unsupported or ignored", so they are one line
                mode @ (ImportUprightMode::Auto | ImportUprightMode::Level | ImportUprightMode::Vertical | ImportUprightMode::Full) => {
                    format!("upright:{mode:?}")
                }
                _ => "upright:unsupported".to_owned(),
            },
            ImportWarningCode::UnmappedXmp => {
                let mut fields = w.fields.clone();
                fields.sort_unstable();
                format!("xmp:{}", fields.join("\u{1f}"))
            }
        };
        match by_key.get(&key) {
            Some(&i) => groups[i].1 = groups[i].1.saturating_add(1),
            None => {
                by_key.insert(key, groups.len());
                groups.push((w, 1));
            }
        }
    }
    groups
}

/// The field names one warning line lists: in the grouping key's canonical order, capped with
/// "+N more" (#3050).
fn field_list(fields: &[String]) -> String {
    let mut fields = fields.to_vec();
    fields.sort_unstable();
    let mut list = fields.iter().take(MAX_WARNING_FIELDS).map(String::as_str).collect::<Vec<_>>().join(", ");
    if fields.len() > MAX_WARNING_FIELDS {
        list.push_str(", ");
        list.push_str(&crate::i18n::tr_format!("+{n} more", n = fields.len() - MAX_WARNING_FIELDS));
    }
    list
}

/// One line for a group of `n` photos the same warning covers: a single photo keeps the detailed
/// per-photo message with its path; several collapse into the count instead of repeating (#3050).
fn warning_line(w: &ImportWarning, n: usize) -> String {
    if n == 1 {
        return xmp_warning_text(w);
    }
    // a group here has two photos or more: "photos" is literal (a `{s}` capture breaks once a catalog
    // translates the message, `build.rs` moving its text into a macro)
    match w.code {
        ImportWarningCode::CameraProfile => crate::i18n::tr_format!(
            "XMP profile \"{profile}\" was not applied for {n} photos; colors may differ from Lightroom.",
            n = n,
            profile = w.profile.as_deref().unwrap_or_default(),
        ),
        ImportWarningCode::UprightGeometry => {
            let recalculated = |mode: &str| {
                crate::i18n::tr_format!("Lightroom geometry was not preserved for {n} photos; {mode} will be recalculated.", n = n, mode = mode,)
            };
            match w.mode.unwrap_or(ImportUprightMode::Unknown) {
                ImportUprightMode::Auto => recalculated(crate::i18n::tr("Auto")),
                ImportUprightMode::Level => recalculated(crate::i18n::tr("Level")),
                ImportUprightMode::Vertical => recalculated(crate::i18n::tr("Vertical")),
                ImportUprightMode::Full => recalculated(crate::i18n::tr("Full")),
                _ => crate::i18n::tr_format!(
                    "Lightroom geometry for {n} photos was not preserved; the saved transform is unsupported or ignored.",
                    n = n,
                ),
            }
        }
        ImportWarningCode::UnmappedXmp => {
            crate::i18n::tr_format!("XMP adjustments were not imported for {n} photos: {fields}.", n = n, fields = field_list(&w.fields),)
        }
    }
}

fn xmp_warnings_text(warnings: &[ImportWarning]) -> String {
    let groups = grouped_warnings(warnings);
    let mut lines: Vec<String> = groups.iter().take(MAX_WARNING_LINES).map(|(w, n)| warning_line(w, *n)).collect();
    if groups.len() > MAX_WARNING_LINES {
        lines.push(crate::i18n::tr_format!("+{n} more", n = groups.len() - MAX_WARNING_LINES));
    }
    crate::i18n::tr_format!("Import warnings ({n}):\n{warnings}", n = warnings.len(), warnings = lines.join("\n"),)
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
    task.finish_history(&mut app.session, &undo_label(&task));
    if task.auto || task.browse {
        quiet_finish(app, ctx, &task);
        return;
    }
    if let Some(f) = task.first.filter(|_| !task.moved_on) {
        // a view the new photos aren't in (an album, Picks, a Local folder) would leave the active
        // photo off screen: show All Photos, as Lightroom shows the import's own collection (#1446)
        if !app.session.visible().contains(&lightcraft_catalog::PhotoId(f)) {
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
        ids.iter().copied().filter(|&id| app.session.catalog.photo(lightcraft_catalog::PhotoId(id)).is_some_and(|p| p.deleted)).collect();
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
    ids.retain(|&id| app.session.catalog.photo(lightcraft_catalog::PhotoId(id)).is_some());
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
