//! Previews and masters use the same engine plan. Only a current, final
//! result can publish a master to the session.
use lightcraft_engine::{
    Session,
    activity::{Cancel, TaskGuard, Unit},
    catalog::PhotoId,
    merge::{MergeJob, MergeOutput},
};
use serde_json::Value;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, channel},
};

pub struct Merge {
    library: u64,
    job: MergeJob,
    pub progress: Arc<Mutex<(f32, String)>>,
    pub cancel: Arc<AtomicBool>,
    rx: Receiver<Result<MergeOutput, String>>,
    pub guard: Option<TaskGuard>,
}
impl Merge {
    pub fn start(
        session: &Session,
        command: &str,
        params: &Value,
        ids: &[PhotoId],
        preview: bool,
        inspect_source: Option<usize>,
    ) -> Result<Self, String> {
        let (kind, finish) = lightcraft_engine::merge::parse(command, params).map_err(|e| e.to_string())?;
        let mut job = session.plan_merge(kind, finish, ids, preview).map_err(|e| e.to_string())?;
        if preview {
            job.inspect_source = inspect_source;
        }
        let progress = Arc::new(Mutex::new((0.0, "Starting".to_string())));
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let (j, p, c) = (job.clone(), progress.clone(), cancel.clone());
        let work = move || {
            let run = || {
                j.run(&|f, stage| {
                    if let Ok(mut g) = p.lock() {
                        *g = (f, stage.to_string());
                    }
                    !c.load(Ordering::Relaxed)
                })
            };
            // a panicking merge reports an error instead of leaving "Merging…" up forever
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|_| Err("the merge failed unexpectedly".into()));
            let _ = tx.send(r);
        };
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::Builder::new().name("photo-merge".into()).spawn(work).map_err(|e| e.to_string())?;
        #[cfg(target_arch = "wasm32")]
        work();

        let guard = (!preview).then(|| {
            let guard = session.activity.start("merge", "Merging", Cancel::Flag(cancel.clone()));
            guard.set_unit(Unit::Percent);
            guard.progress(0, 1000);
            guard
        });
        Ok(Self { library: session.library_generation(), job, progress, cancel, rx, guard })
    }
    pub fn current(&self, session: &Session) -> bool {
        self.library == session.library_generation()
    }
    pub fn poll(&self) -> Option<Result<MergeOutput, String>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Err("the merge failed unexpectedly".into())),
        }
    }
    pub fn finish(&self, session: &mut Session, result: Result<MergeOutput, String>) -> lightcraft_engine::Result<Value> {
        if !self.current(session) || self.guard.is_none() {
            return Err(lightcraft_engine::EngineError::Other("Merge belongs to another view or library".into()));
        }
        if let Some(g) = &self.guard {
            g.set_cancellable(false)
        }
        if self.cancel.load(Ordering::Relaxed) {
            return Err(lightcraft_engine::EngineError::Other("cancelled".into()));
        }
        session.finish_merge(&self.job, result.map_err(lightcraft_engine::EngineError::Other)?)
    }
}
impl Drop for Merge {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
