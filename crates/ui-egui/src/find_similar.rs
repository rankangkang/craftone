//! Find Similar Photos in the app. The first search reads every photo of the library, which on the
//! UI thread left the window not responding for as long as that took: hours in a library of tens of
//! thousands of raws (issue #3468). The photos are read on a worker thread instead, under a row in
//! the activity stack that counts them and can stop. What was read before a stop is kept, so the
//! next search goes on from there.
//!
//! From a menu the command answers at once and says how it ended in a toast. A request from the
//! control channel (an agent, `mcp --connect`) gets the same `{photos}` as ever, when the search
//! ends; one that gave up waiting can ask again and is answered from what was read.

use lightcraft_workspace_runtime::jobs::{End, Search};
use std::sync::mpsc::Sender;

use lightcraft_engine::cmd::similar;
use serde_json::{Value, json};

use crate::LightcraftApp;
use crate::control::{self, Outcome};

/// The activity stack's label (the menu item's name, already translated).
pub const LABEL: &str = "Find Similar Photos";

fn start(app: &mut LightcraftApp, p: &Value, reply: Option<Sender<Value>>) -> Result<usize, String> {
    let job = Search::prepare(app.runtime_mut().session_mut(), p)?;
    let count = job.count();
    crate::tasks::submit(app, LABEL, crate::tasks::Work::Similar(job), crate::tasks::Presentation { reply, ..Default::default() })?;
    Ok(count)
}
pub fn command(app: &mut LightcraftApp, p: &Value) -> Result<Value, String> {
    let count = start(app, p, None)?;
    Ok(json!({"background":true,"count":count}))
}
pub fn ask(app: &mut LightcraftApp, p: &Value, reply: Sender<Value>) -> Outcome {
    match start(app, p, Some(reply)) {
        Ok(_) => Outcome::Later,
        Err(e) => Outcome::Done(control::failure(e)),
    }
}
pub(crate) fn present(app: &mut LightcraftApp, ctx: &egui::Context, end: End, reply: Option<Sender<Value>>) {
    if let Some(reply) = reply {
        let answer = match end {
            End::Found(answer) => control::success(answer),
            End::Dropped(why) => control::failure(format!("library.findSimilar: {why}")),
            End::Failed(e) => control::failure(e),
        };
        // (a caller that gave up has no one to send to; what was read stays known for its next request)
        let _ = reply.send(answer);

        return;
    }
    match end {
        End::Found(answer) => {
            let n = answer["photos"].as_array().map_or(0, Vec::len);
            app.ui.view = crate::state::ViewMode::PhotoGrid;
            app.toast(ctx, crate::i18n::tr_format!("{n} similar photo{} · View → Clear Filters to see all", if n == 1 { "" } else { "s" }, n = n));
        }
        // (whoever stopped it knows; a search of another library has nothing to say about this one)
        End::Dropped(_) => {}
        End::Failed(e) => app.toast(ctx, e),
    }
}

/// Another library was opened: stop a search of the one before, which has nothing left to find (it
/// could go on reading for hours). Its row goes when the photo being read is done.
pub fn library_changed(app: &LightcraftApp) {
    for row in app.runtime().session().activity.list().into_iter().filter(|r| r.kind == similar::KIND) {
        // (a row that has just ended can't be stopped: nothing to do)
        let _ = app.runtime().session().activity.cancel(row.id);
    }
}
