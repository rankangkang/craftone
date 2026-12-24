//! Reload from Disk in the app: the files are read on a worker thread (a raw's decode takes a
//! second or more, and a selection of them froze the window), with a row in the activity stack
//! that counts the files and can stop. What came of it is applied back here through the session's
//! command wrapper (one undo step, saved, sidecars auto-written), unless another library was opened
//! meanwhile or a reload started later has already been applied to the photo. Agents get the same with `wait: true`, which runs
//! the engine's command in place.

use lightcraft_workspace_runtime::jobs::{Reload, ReloadStart};
use serde_json::{Value, json};

use crate::LightcraftApp;

/// The activity stack's label while the files are read (the menu item's name, already translated).
pub const LABEL: &str = "Reload from Disk";

/// Report a Reload error while leaving keyboard focus on the original control. The toast carries the
/// polite live node screen readers announce.
pub(crate) fn report_error(app: &mut LightcraftApp, ctx: &egui::Context, message: String) {
    app.toast_error(ctx, message);
}

/// Report the photos a Reload couldn't read: how many, and the first one's error.
pub(crate) fn report_read_failures(app: &mut LightcraftApp, ctx: &egui::Context, failed: usize, error: &str) {
    let message = if failed == 1 {
        crate::i18n::tr_format!("Could not read this photo. {error}", error = error)
    } else {
        crate::i18n::tr_format!("Could not read {n} photos. {error}", n = failed, error = error)
    };
    report_error(app, ctx, message);
}

/// `photo.reload` from the app: start reading the targeted files in the background →
/// `{background: true, count}`. `None` hands the command to the engine: with `wait: true`.
pub fn command(app: &mut LightcraftApp, p: &Value) -> Option<Result<Value, String>> {
    if p.get("wait").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let job = match Reload::prepare(app.runtime_mut().session_mut(), p) {
        Ok(ReloadStart::Worker(job)) => job,
        Ok(ReloadStart::Complete(v)) => return Some(Ok(v)),
        Err(e) => return Some(Err(e)),
    };
    let count = job.count();
    Some(crate::tasks::submit(app, LABEL, crate::tasks::Work::Reload(job), Default::default()).map(|()| json!({"background":true,"count":count})))
}

pub(crate) fn present(
    app: &mut LightcraftApp,
    ctx: &egui::Context,
    count: usize,
    result: Result<Option<lightcraft_workspace_runtime::jobs::ReloadResult>, String>,
) {
    let report = match result {
        Ok(Some(report)) => report,
        Ok(None) => return,
        Err(e) => return app.toast_error(ctx, e),
    };
    let message = match (count, report.previews, report.cleared) {
        (1, 1, 1) => Some(crate::i18n::tr("This raw is now developed from its raw data").to_string()),
        (1, 1, _) if report.still_preview_only => Some(crate::i18n::tr("This raw variant still can't be decoded").to_string()),
        (_, _, 0) => None,
        (_, _, 1) => Some(crate::i18n::tr("1 raw can now be developed from its raw data").to_string()),
        (_, _, n) => Some(crate::i18n::tr_format!("{n} raws can now be developed from their raw data", n = n)),
    };
    if let Some(message) = message {
        app.toast(ctx, message);
    }
    if let Some((failed, error)) = report.failed {
        report_read_failures(app, ctx, failed, &error);
    }
}
