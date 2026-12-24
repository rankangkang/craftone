//! Folder comparison and application use the same generation and scan.
//! Each step is durable independently. Completion coalesces its undo history.
use lightcraft_engine::{
    Session,
    activity::{Cancel, TaskGuard},
    sync::{FolderChanges, SyncChoice, SyncCommit, SyncInput, SyncJob, SyncMode, SyncProgress, SyncReport, SyncStep, scan_with_mode},
};
use serde_json::Value;
use std::sync::{Arc, atomic::Ordering};

/// A running scan of the dialog's folder.
pub struct SyncTask {
    pub library: u64,
    pub path: String,
    /// What the dialog calls the folder (its row's detail).
    pub name: String,
    pub progress: Arc<SyncProgress>,
    pub rx: std::sync::mpsc::Receiver<FolderChanges>,
    /// Its row in the activity stack; ✕ cancels the scan and closes the dialog.
    pub guard: TaskGuard,
}

impl SyncTask {
    pub fn scan(session: &mut Session, path: &str, name: &str, disk: bool, mode: SyncMode) -> Result<Self, String> {
        let input = SyncInput::new(session, path, disk).map_err(|e| e.to_string())?;
        let progress = Arc::new(SyncProgress::default());
        let (tx, rx) = std::sync::mpsc::channel();
        let p = progress.clone();
        let job = move || {
            let _ = tx.send(scan_with_mode(input, &p, mode));
        };
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::Builder::new().name("lc-scan".into()).spawn(job).map_err(|e| e.to_string())?;
        #[cfg(target_arch = "wasm32")]
        job();
        let guard = session.activity.start("sync", "Looking for changes", Cancel::Flag(progress.files.cancel.clone()));
        guard.detail(name);

        Ok(Self { library: session.library_generation(), path: path.into(), name: name.into(), progress, rx, guard })
    }
}
/// A synchronize at work: the file-system half on a worker thread, its steps committed here
/// between frames .
pub struct SyncRun {
    library: u64,
    name: String,
    progress: Arc<SyncProgress>,
    /// The work ended in a panic (logged).
    crashed: Arc<std::sync::atomic::AtomicBool>,
    rx: std::sync::mpsc::Receiver<SyncStep>,
    /// Steps that went into the catalog but could not be saved (a full disk…), and why.
    not_saved: Vec<String>,
    commit: Option<SyncCommit>,
    /// Cancel was pressed: nothing new is started; what was readied is still committed.
    stopping: bool,
    /// Its row in the activity stack (its ✕ is Cancel).
    guard: TaskGuard,
}

impl SyncRun {
    /// (done, of how many) — for a progress row.
    pub fn counts(&self) -> (usize, usize) {
        self.progress.counts()
    }
    /// Stop after the piece in progress.
    pub fn cancel(&mut self) {
        self.stopping = true;
        self.progress.files.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for SyncRun {
    /// A dropped run (the app closing) stops its worker at the next piece.
    fn drop(&mut self) {
        self.progress.files.cancel.store(true, Ordering::Relaxed);
    }
}

pub struct SyncEnd {
    pub name: String,
    pub stopped: bool,
    pub crashed: bool,
    pub not_saved: Vec<String>,
    pub report: SyncReport,
}

impl SyncRun {
    /// Attach the progress row before starting a producer.
    pub fn channel(session: &Session, name: &str) -> (Self, std::sync::mpsc::Sender<SyncStep>) {
        let progress = Arc::new(SyncProgress::default());
        let (tx, rx) = std::sync::mpsc::channel();
        let guard = session.activity.start("sync", "Synchronizing folder", Cancel::Flag(progress.files.cancel.clone()));
        guard.detail(name);
        (
            Self {
                library: session.library_generation(),
                name: name.to_string(),
                progress,
                crashed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                rx,
                commit: None,
                stopping: false,
                not_saved: Vec::new(),
                guard,
            },
            tx,
        )
    }
    pub fn start(session: &mut Session, path: &str, name: &str, choice: SyncChoice, mode: SyncMode) -> Result<Self, String> {
        let changes =
            session.take_folder_changes(path).filter(|c| c.mode == mode).ok_or_else(|| format!("{path} changed since it was scanned: scan again"))?;
        let (work, commit) = SyncJob::start(session, changes, choice).map_err(|e| e.to_string())?;
        let (mut run, tx) = Self::channel(session, name);
        run.commit = Some(commit);
        let (p, c) = (run.progress.clone(), run.crashed.clone());
        let job = move || {
            // (a panic in the work ends it; what was handed over is still committed, and the end
            // says it failed)
            if lightcraft_engine::guard::catch("synchronize", || work.run(&p, |step| tx.send(step).is_ok())).is_err() {
                c.store(true, Ordering::Relaxed);
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::Builder::new().name("lc-sync".into()).spawn(job).map_err(|e| e.to_string())?;
        #[cfg(target_arch = "wasm32")]
        job();

        Ok(run)
    }
    /// A run whose worker reports `done` of `total` pieces and then ends when its returned sender
    /// drops; used by host tests to exercise cancellation without a real folder race.
    pub fn simulated(session: &Session, name: &str, done: usize, total: usize) -> (Self, std::sync::mpsc::Sender<SyncStep>) {
        let (run, tx) = Self::channel(session, name);
        run.progress.checked.store(done, Ordering::Relaxed);
        run.progress.to_check.store(total, Ordering::Relaxed);
        (run, tx)
    }
    pub fn current(&self, session: &Session) -> bool {
        self.library == session.library_generation()
    }
    pub fn advance(&mut self, session: &mut Session) -> Option<SyncEnd> {
        if !self.current(session) {
            self.cancel();
            return None;
        }
        let run = self;
        if run.guard.is_cancelled() {
            run.stopping = true;
        }
        let (done, total) = run.counts();
        run.guard.progress(done as u64, total as u64);
        let mut steps = Vec::new();
        let finished = loop {
            match run.rx.try_recv() {
                Ok(step) => steps.push(step),
                Err(std::sync::mpsc::TryRecvError::Empty) => break false,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break true,
            }
        };
        let mut commit = run.commit.take();
        let mut not_saved = Vec::new();
        for step in steps {
            // (a step that went in but couldn't be saved — a full disk — is said at the end)
            if let Err(e) = session.execute_fn("folder.synchronize", |s| {
                if let Some(commit) = &mut commit {
                    commit.apply(s, step);
                }
                Ok(Value::Null)
            }) {
                not_saved.push(e.to_string());
            }
        }

        run.not_saved.extend(not_saved);
        if !finished {
            run.commit = commit;
            return None;
        }
        let (done, total) = run.counts();
        let (name, stopped, crashed, mut not_saved) =
            (run.name.clone(), run.stopping && done < total, run.crashed.load(Ordering::Relaxed), std::mem::take(&mut run.not_saved));

        let mut report = None;
        if let Err(e) = session.execute_fn("folder.synchronize", |s| {
            if let Some(commit) = commit.take() {
                report = Some(commit.finish(s));
            }
            Ok(Value::Null)
        }) {
            not_saved.push(e.to_string());
        }

        Some(SyncEnd { name, stopped, crashed, not_saved, report: report.unwrap_or_default() })
    }
}
