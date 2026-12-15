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

/// `photo.reload` from the app: start reading the targeted files in the background →
/// `{background: true, count}`. `None` hands the command to the engine: with `wait: true`.
pub fn command(app: &mut LightcraftApp, p: &Value) -> Option<Result<Value, String>> {
    if p.get("wait").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let job = match Reload::prepare(&mut app.session, p) {
        Ok(ReloadStart::Worker(job)) => job,
        Ok(ReloadStart::Complete(v)) => return Some(Ok(v)),
        Err(e) => return Some(Err(e)),
    };
    let count = job.count();
    Some(crate::tasks::submit(app, LABEL, crate::tasks::Work::Reload(job), Default::default()).map(|()| json!({"background":true,"count":count})))
}

pub(crate) fn present(app: &mut LightcraftApp, ctx: &egui::Context, count: usize, result: Result<Option<(usize, usize)>, String>) {
    let (preview, cleared) = match result {
        Ok(Some(counts)) => counts,
        Ok(None) => return,
        Err(e) => return app.toast_error(ctx, e),
    };
    let message = match (count, preview, cleared) {
        (1, 1, 1) => crate::i18n::tr("This raw is now developed from its raw data").to_string(),
        (1, 1, _) => crate::i18n::tr("This raw variant still can't be decoded").to_string(),
        (_, _, 0) => return,
        (_, _, 1) => crate::i18n::tr("1 raw can now be developed from its raw data").to_string(),
        (_, _, n) => crate::i18n::tr_format!("{n} raws can now be developed from their raw data", n = n),
    };
    app.toast(ctx, message);
}
