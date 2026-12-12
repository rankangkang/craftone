//! Desktop library copies use a native folder choice. Headless callers have a separate CLI.
use crate::{LightcraftApp, i18n::tr_format};
use lightcraft_engine::library::archive::Archive;
use serde_json::{Value, json};

pub(super) fn start(app: &mut LightcraftApp) -> Result<Value, String> {
    if !super::desktop_library(app) {
        return Err("Open a desktop library first".into());
    }
    if app.session.activity.any_of(&["archive"]) {
        return Err("A library copy is already running".into());
    }
    crate::panels::settings::can_switch_library(app)?;
    let context = json!({"generation":app.session.library_generation()});
    let request = crate::pick::PickRequest::folder(crate::i18n::tr("Choose a destination for the library and originals"));
    match crate::pick::ask(app, "file.archiveLibrary", &context, "folder", request, |s| s.pick_folder.as_mut().and_then(|f| f()).map(|p| vec![p])) {
        crate::pick::Picked::Now(paths) => chosen(app, &context, &paths),
        _ => Ok(Value::Null),
    }
}

/// Only a native folder picker can supply the destination to this UI command.
pub(crate) fn chosen(app: &mut LightcraftApp, context: &Value, paths: &[String]) -> Result<Value, String> {
    let Some(folder) = paths.first().cloned() else { return Ok(Value::Null) };
    if context["generation"].as_u64() != Some(app.session.library_generation()) || app.session.activity.any_of(&["archive"]) {
        return Err("The library changed. Choose the destination again.".into());
    }
    crate::panels::settings::can_switch_library(app)?;
    app.session.end_interaction().map_err(|e| e.to_string())?;
    let archive = Archive::capture(&app.session).map_err(|e| e.to_string())?;
    let work = move |task| archive.run(std::path::Path::new(&folder), &task);
    crate::tasks::spawn_tracked(app, "Archiving library", "archive", Default::default(), work, |app, ctx, result| match result {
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
    })?;
    Ok(json!({"started":true}))
}
