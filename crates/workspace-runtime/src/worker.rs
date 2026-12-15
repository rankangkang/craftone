//! One tracked activity for each submitted plan. Only detached work and a
//! repaint signal cross the thread boundary. The session stays with the caller.
use crate::{
    delivery::{SharedWrite, Variants},
    jobs::{End, Measurements, Probed, Reload, Search},
};
use lightcraft_engine::{
    EngineError, Session,
    activity::{Cancel, TaskGuard, TaskHandle},
    cmd::{CompletedTransfer, PreparedTransfer, auto, similar},
};
use serde_json::Value;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, TryRecvError},
    },
    task::Waker,
};

pub enum Work {
    Auto(Box<auto::Prepared>),
    Transfer(Box<PreparedTransfer>),
    Similar(Search),
    Reload(Reload),
    Outputs(Box<Variants>, SharedWrite),
    #[cfg(not(target_arch = "wasm32"))]
    Copy(crate::host::CopyPlan),
}

enum Done {
    Auto(Box<lightcraft_engine::Result<auto::Completed>>),
    Transfer(Box<lightcraft_engine::Result<CompletedTransfer>>),
    Similar(Measurements),
    Reload(usize, Probed),
    Outputs(Result<Value, String>),
    #[cfg(not(target_arch = "wasm32"))]
    Copy(std::io::Result<lightcraft_engine::library::archive::ArchiveReport>),
}

pub enum Update {
    Obsolete,
    Auto(lightcraft_engine::Result<Value>),
    Transfer(Option<lightcraft_engine::Result<Value>>),
    Similar(End),
    Reload(usize, Result<Option<(usize, usize)>, String>),
    Outputs(Result<Value, String>),
    #[cfg(not(target_arch = "wasm32"))]
    Copy(std::io::Result<lightcraft_engine::library::archive::ArchiveReport>),
}

pub struct Running {
    library: u64,
    guard: Option<TaskGuard>,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Done>,
}
impl Work {
    pub fn start(self, session: &Session, label: &str, repaint: Option<Waker>) -> Result<Running, String> {
        let (kind, cancel) = match &self {
            Self::Auto(_) => ("auto", Default::default()),
            Self::Transfer(_) => ("transfer", Default::default()),
            Self::Similar(job) => (similar::KIND, job.cancel.clone()),
            Self::Reload(job) => ("reload", job.cancel.clone()),
            Self::Outputs(..) => ("multiExport", Default::default()),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Copy(_) => ("archive", Default::default()),
        };
        let guard = session.activity.start(kind, label, Cancel::Flag(cancel.clone()));
        let handle = guard.handle();
        let (tx, rx) = mpsc::channel();
        let run = move || {
            let _ = tx.send(self.perform(handle));
            if let Some(w) = repaint {
                w.wake()
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::Builder::new().name(format!("lc-task-{label}")).spawn(run).map_err(|e| format!("{label}: could not start: {e}"))?;
        #[cfg(target_arch = "wasm32")]
        run();
        Ok(Running { library: session.library_generation(), guard: Some(guard), cancel, rx })
    }
    fn perform(self, handle: TaskHandle) -> Done {
        match self {
            Self::Auto(job) => Done::Auto(Box::new(
                lightcraft_engine::guard::catch("Auto Settings", || job.run(Some(handle))).map_err(EngineError::Other).and_then(|r| r),
            )),
            Self::Transfer(plan) => Done::Transfer(Box::new(plan.run(Some(&handle)))),
            Self::Similar(job) => Done::Similar(job.run(handle)),
            Self::Reload(job) => Done::Reload(job.count(), job.run(handle)),
            Self::Outputs(plan, writer) => Done::Outputs(plan.run(writer, handle)),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Copy(job) => Done::Copy(job.run(handle)),
        }
    }
}
impl Running {
    pub fn poll(&mut self, session: &mut Session) -> Result<Update, TryRecvError> {
        let stale = self.library != session.library_generation();
        if stale {
            self.cancel.store(true, Ordering::Relaxed)
        }
        let done = self.rx.try_recv()?;
        self.guard.take();
        Ok(match done {
            Done::Similar(result) => Update::Similar(result.finish(session)),
            _ if stale => Update::Obsolete,
            Done::Transfer(result) => Update::Transfer((!self.cancel.load(Ordering::Relaxed)).then(|| result.and_then(|done| done.submit(session)))),
            Done::Auto(result) => Update::Auto(result.and_then(|done| done.finish(session))),
            Done::Reload(count, result) => Update::Reload(count, result.finish(session)),
            Done::Outputs(result) => Update::Outputs(result),
            #[cfg(not(target_arch = "wasm32"))]
            Done::Copy(result) => Update::Copy(result),
        })
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        if self.guard.is_some() {
            self.cancel.store(true, Ordering::Relaxed)
        }
    }
}
