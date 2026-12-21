//! Desktop library copies accept file choices only through the native picker.
use crate::{
    LightcraftApp,
    i18n::{tr, tr_format},
};
use lightcraft_workspace_runtime::host::CopyPlan;
use serde_json::{Value, json};

pub(super) fn start(app: &mut LightcraftApp, cmd: &str) -> Result<Value, String> {
    if cmd != "file.restoreLibrary" && !super::desktop_library(app) {
        return Err(tr("Open a desktop library first").into());
    }
    if app.runtime().session().activity.any_of(&["archive"]) {
        return Err(tr("A library copy is already running").into());
    }
    crate::panels::settings::can_switch_library(app)?;
    let context = json!({"generation":app.runtime().library_generation(),"command":cmd});
    ask(app, &context)
}
fn ask(app: &mut LightcraftApp, context: &Value) -> Result<Value, String> {
    let cmd = context["command"].as_str().ok_or_else(|| tr("Unknown library action"))?;
    let title = match cmd {
        "file.archiveLibrary" => tr("Choose a destination for the library and originals"),
        "file.backupLibrary" => tr("Back up the catalog and settings without originals"),
        "file.restoreLibrary" if context.get("source").is_none() => tr("Choose the Backup folder to restore"),
        "file.restoreLibrary" => tr("Choose a destination for a new restored library"),
        _ => return Err(tr("Unknown library action").into()),
    };
    let request = crate::pick::PickRequest::folder(title);
    match crate::pick::ask(app, cmd, context, "folder", request, |s| s.pick_folder.as_mut().and_then(|f| f()).map(|p| vec![p])) {
        crate::pick::Picked::Now(paths) => chosen(app, context, &paths),
        _ => Ok(Value::Null),
    }
}
pub(crate) fn chosen(app: &mut LightcraftApp, context: &Value, paths: &[String]) -> Result<Value, String> {
    let Some(folder) = paths.first().cloned() else { return Ok(Value::Null) };
    if context["generation"].as_u64() != Some(app.runtime().library_generation()) || app.runtime().session().activity.any_of(&["archive"]) {
        return Err(tr("The library changed. Choose the destination again.").into());
    }
    crate::panels::settings::can_switch_library(app)?;
    let command = context["command"].as_str().ok_or_else(|| tr("Unknown library action"))?;
    let source = context["source"].as_str().map(str::to_owned);
    if command == "file.restoreLibrary" && source.is_none() {
        let mut next = context.clone();
        next["source"] = json!(folder);
        return ask(app, &next);
    }
    let backup = command == "file.backupLibrary";
    let restoring = source.is_some();
    let label = if restoring {
        "Restoring library"
    } else if backup {
        "Backing up library"
    } else {
        "Archiving library"
    };
    let plan = CopyPlan::prepare(app.runtime_mut().session_mut(), command, source, folder)?;
    let action = if restoring {
        Action::Restore
    } else if backup {
        Action::Backup
    } else {
        Action::Archive
    };
    crate::tasks::submit(app, label, crate::tasks::Work::Copy(plan), crate::tasks::Presentation { copy: Some(action), ..Default::default() })?;
    Ok(json!({"started":true}))
}
pub(crate) enum Action {
    Archive,
    Backup,
    Restore,
}
pub(crate) fn present(
    app: &mut LightcraftApp,
    ctx: &egui::Context,
    result: std::io::Result<lightcraft_engine::library::archive::ArchiveReport>,
    action: Option<Action>,
) {
    match result {
        Ok(report) if matches!(action, Some(Action::Restore)) => {
            app.toast(ctx, tr_format!("Restored a new library at {path}. Originals remain at their saved paths.", path = report.path.display()))
        }
        Ok(report) if matches!(action, Some(Action::Backup)) => {
            app.toast(ctx, tr_format!("Library backup saved to {path}. Originals are excluded.", path = report.path.display()))
        }
        Ok(report) => app.toast(
            ctx,
            tr_format!(
                "Archived {count} originals and {files} attachments to {path}. Local browsing files excluded: {local}.",
                count = report.originals,
                files = report.attachments,
                path = report.path.display(),
                local = report.local_records
            ),
        ),
        Err(e) => app.toast_error(ctx, e.to_string()),
    }
}
