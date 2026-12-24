//! One tracked activity for each submitted plan. Only detached work and a
//! repaint signal cross the thread boundary. The session stays with the caller.
use crate::{
    delivery::{SharedWrite, Variants},
    jobs::{End, ExportFolder, ExportFolderResult, Measurements, Probed, Reload, Search},
    maintenance::{Check, Checked, Report},
    negative,
};
use lightcraft_engine::{
    EngineError, Session,
    activity::{Cancel, TaskGuard, TaskHandle},
    camera_check,
    cmd::{
        CompletedTransfer, HighlightJob, HighlightPreview, PreparedTransfer, auto,
        color::{TargetJob, TargetRead},
        similar,
    },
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
    Check(Check),
    Camera(camera_check::Check),
    Highlights(Box<HighlightJob>, Option<(u32, String)>),
    Target(Box<TargetJob>, Arc<AtomicBool>),
    Auto(Box<auto::Prepared>),
    Transfer(Box<PreparedTransfer>),
    Similar(Search),
    Reload(Reload),
    Negative(negative::Job),
    ExportFolder(ExportFolder),
    Outputs(Box<Variants>, SharedWrite),
    #[cfg(not(target_arch = "wasm32"))]
    Copy(crate::host::CopyPlan),
}

enum Done {
    Check(Checked),
    Camera(camera_check::Report),
    Highlights(Box<Result<HighlightPreview, String>>, Option<(u32, String)>),
    Target(Box<Result<TargetRead, String>>),
    #[cfg(not(target_arch = "wasm32"))]
    Folder(crate::maintenance::Listing),
    Auto(Box<lightcraft_engine::Result<auto::Completed>>),
    Transfer(Box<lightcraft_engine::Result<CompletedTransfer>>),
    Similar(Measurements),
    Reload(usize, Probed),
    Negative(Box<negative::Finished>),
    ExportFolder(ExportFolderResult),
    Outputs(Result<Value, String>),
    #[cfg(not(target_arch = "wasm32"))]
    Copy(std::io::Result<lightcraft_engine::library::archive::ArchiveReport>),
}

pub enum Update {
    Check(Report),
    Camera(Option<camera_check::Report>),
    Highlights(Box<Result<HighlightPreview, String>>, Option<(u32, String)>),
    Target(Arc<AtomicBool>, Box<Result<TargetRead, String>>),
    #[cfg(not(target_arch = "wasm32"))]
    Folder(crate::maintenance::Listing),
    Obsolete,
    Auto(lightcraft_engine::Result<Value>),
    Transfer(Option<lightcraft_engine::Result<Value>>),
    Similar(End),
    Reload(usize, Result<Option<crate::jobs::ReloadResult>, String>),
    Negative(negative::Outcome),
    ExportFolder(ExportFolderResult),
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
            Self::Check(Check::Raw(..)) => ("recheck", Default::default()),
            Self::Check(Check::Lenses(..)) => ("lensLookup", Default::default()),
            Self::Check(Check::Find(..)) => ("findMissing", Default::default()),
            Self::Check(Check::Missing(_, _, flag)) => ("missing", flag.clone()),
            Self::Camera(_) => ("cameraCheck", Default::default()),
            Self::Highlights(..) => ("highlights", Default::default()),
            Self::Target(_, token) => ("sample", token.clone()),
            Self::Auto(_) => ("auto", Default::default()),
            Self::Transfer(_) => ("transfer", Default::default()),
            Self::Similar(job) => (similar::KIND, job.cancel.clone()),
            Self::Reload(job) => ("reload", job.cancel.clone()),
            Self::Negative(job) => (job.kind(), job.cancel()),
            Self::ExportFolder(_) => ("export", Default::default()),
            Self::Outputs(..) => ("multiExport", Default::default()),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Copy(_) => ("archive", Default::default()),
        };
        let action = match &self {
            Self::Check(Check::Raw(..) | Check::Lenses(..) | Check::Find(..)) | Self::ExportFolder(_) => Cancel::No,
            _ => Cancel::Flag(cancel.clone()),
        };
        let guard = session.activity.start(kind, label, action);
        let handle = guard.handle();
        Running::launch(session, label, Some(guard), cancel, repaint, move || self.perform(handle))
    }
    fn perform(self, handle: TaskHandle) -> Done {
        match self {
            Self::Check(check) => Done::Check(check.run(handle)),
            Self::Camera(job) => Done::Camera(job.run(&handle)),
            Self::Highlights(job, target) => Done::Highlights(Box::new(job.read()), target),
            Self::Target(job, _) => Done::Target(Box::new(if handle.is_cancelled() { Err("Sampling cancelled".to_owned()) } else { job.read() })),
            Self::Auto(job) => Done::Auto(Box::new(
                lightcraft_engine::guard::catch("Auto Settings", || job.run(Some(handle))).map_err(EngineError::Other).and_then(|r| r),
            )),
            Self::Transfer(plan) => Done::Transfer(Box::new(plan.run(Some(&handle)))),
            Self::Similar(job) => Done::Similar(job.run(handle)),
            Self::Reload(job) => Done::Reload(job.count(), job.run(handle)),
            Self::Negative(job) => Done::Negative(Box::new(job.run(handle))),
            Self::ExportFolder(job) => Done::ExportFolder(job.run()),
            Self::Outputs(plan, writer) => Done::Outputs(plan.run(writer, handle)),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Copy(job) => Done::Copy(job.run(handle)),
        }
    }
}
impl Running {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn watch(session: &Session, label: &str, folder: String, repaint: Option<Waker>) -> Result<Self, String> {
        Self::launch(session, label, None, Default::default(), repaint, move || {
            let files = lightcraft_engine::cmd::library::list_auto_import_folder(&folder);
            Done::Folder(crate::maintenance::Listing { folder, files })
        })
    }
    fn launch(
        session: &Session,
        label: &str,
        guard: Option<TaskGuard>,
        cancel: Arc<AtomicBool>,
        repaint: Option<Waker>,
        job: impl FnOnce() -> Done + Send + 'static,
    ) -> Result<Self, String> {
        #[cfg(target_arch = "wasm32")]
        let _ = label;
        let (tx, rx) = mpsc::channel();
        let run = move || {
            let _ = tx.send(job());
            if let Some(w) = repaint {
                w.wake()
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::Builder::new().name(format!("lc-task-{label}")).spawn(run).map_err(|e| format!("{label}: could not start: {e}"))?;
        #[cfg(target_arch = "wasm32")]
        run();
        Ok(Running { library: session.library_generation(), guard, cancel, rx })
    }

    pub fn poll(&mut self, session: &mut Session) -> Result<Update, TryRecvError> {
        let stale = self.library != session.library_generation();
        if stale {
            self.cancel.store(true, Ordering::Relaxed)
        }
        let done = self.rx.try_recv()?;
        self.guard.take();
        Ok(match done {
            Done::Check(result) => result.finish(session, self.library).map_or(Update::Obsolete, Update::Check),
            Done::Camera(report) => Update::Camera((!stale).then_some(report)),
            Done::Target(read) => Update::Target(self.cancel.clone(), read),
            Done::Highlights(..) if self.cancel.load(Ordering::Relaxed) => Update::Obsolete,
            Done::Highlights(read, target) => Update::Highlights(read, target),
            Done::Similar(result) => Update::Similar(result.finish(session)),
            Done::Negative(result) => Update::Negative((*result).finish(session)),
            Done::ExportFolder(result) => Update::ExportFolder(result),
            _ if stale => Update::Obsolete,
            #[cfg(not(target_arch = "wasm32"))]
            Done::Folder(listing) => Update::Folder(listing),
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
