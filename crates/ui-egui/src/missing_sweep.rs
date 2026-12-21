//! `library.missing` in the app. The engine's command looks at every photo's file on the calling
//! thread, which here is the UI's: on a share with hundreds of thousands of photos that froze the
//! window for minutes. A request from the control channel (and so an agent, `mcp --connect`) goes
//! the way of the person's own long jobs instead: the files are checked on a worker thread, under
//! a row in the activity stack that counts them and can stop the check, and the request is
//! answered with the same `[{id, path}]` once the check ends. A second request meanwhile joins the
//! check that is running and gets its answer, rather than starting another walk of the share.
//!
//! A check on a big share can outlast what a caller waits for (the control server gives a request
//! 60 s). An answer that nobody was waiting for any more is kept for a few minutes and given to
//! the next request, so that asking again after a timeout is not another walk of the share that
//! times out again.

use std::sync::mpsc::Sender;
use std::time::Duration;

use web_time::Instant;

use lightcraft_engine::cmd::missing;
use serde_json::Value;

use crate::LightcraftApp;
use crate::control::{self, Outcome};

/// The activity stack's label (the command's name, already translated).
pub const LABEL: &str = "Missing Photos";

/// How long an answer nobody was waiting for is kept.
const KEEP: Duration = Duration::from_secs(10 * 60);

/// The requests waiting for a check, and the answer kept for the next one.
#[derive(Default)]
pub struct State {
    /// Each request with the library ([`lightcraft_engine::Session::library_generation`]) it asked about.
    pub(crate) waiting: Vec<(u64, Sender<Value>)>,
    /// A finished check's answer that no request received.
    kept: Option<Kept>,
}

/// An answer nobody received: its library, the photos it was of ([`missing::fingerprint`]), when it was kept.
struct Kept {
    library: u64,
    snapshot: u64,
    at: Instant,
    answer: Value,
}

impl State {
    /// Send `answer` to every request waiting on `library`; `true` if any caller was still there.
    /// (a request whose caller gave up has no one to send to)
    fn answer(&mut self, library: u64, answer: &Value) -> bool {
        let (theirs, others): (Vec<_>, Vec<_>) = std::mem::take(&mut self.waiting).into_iter().partition(|(l, _)| *l == library);
        self.waiting = others;
        theirs.into_iter().fold(false, |received, (_, waiting)| waiting.send(answer.clone()).is_ok() || received)
    }

    /// A check for `library` could not start: fail its requests, and only those (another library's
    /// check may be running for the others).
    pub(crate) fn fail(&mut self, library: u64, error: &str) {
        self.answer(library, &control::failure(error));
    }
}

/// Answer `library.missing` from the control channel: give the answer kept from a check nobody
/// waited for, or start the check, or join the one running for this library. The answer goes to
/// `reply` when the check ends.
pub fn ask(app: &mut LightcraftApp, reply: Sender<Value>) -> Outcome {
    let library = app.runtime().library_generation();
    if let Some(kept) = app.missing.kept.take()
        && kept.library == library
        && kept.at.elapsed() < KEEP
        && kept.snapshot == missing::fingerprint(&app.runtime().session().catalog)
    {
        return Outcome::Done(kept.answer);
    }
    app.missing.waiting.push((library, reply));
    if app.tasks.is_running(LABEL) && app.missing.waiting.iter().filter(|(l, _)| *l == library).count() > 1 {
        return Outcome::Later;
    }
    let work = lightcraft_workspace_runtime::maintenance::Check::missing(app.runtime().session());
    if let Err(e) = crate::tasks::submit(app, LABEL, work, Default::default()) {
        app.missing.fail(library, &e);
    }
    Outcome::Later
}

pub(crate) fn finish(app: &mut LightcraftApp, library: u64, snapshot: u64, complete: bool, result: Result<Value, String>) {
    let answer = match result {
        Ok(value) => control::success(value),
        Err(e) => control::failure(e),
    };
    let received = app.missing.answer(library, &answer);
    if complete && !received {
        app.missing.kept = Some(Kept { library, snapshot, at: Instant::now(), answer });
    }
}
