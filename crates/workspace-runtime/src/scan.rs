//! The active and retiring scans return probes only to their own library.
use crate::intake::ImportTask;
use lightcraft_engine::{
    Session,
    import::{ScanInput, ScanOutput, ScanProgress, scan_with},
};
use std::sync::{
    Arc,
    atomic::Ordering,
    mpsc::{self, Receiver, Sender},
};
/// What a scan's worker sends back. Every way it ends sends one, so the probes of earlier scans that
/// [`ScanInput::new`] took from the session always go back to it (a later import doesn't read those files again).
pub enum ScanEnd {
    /// The scan finished.
    Done(ScanOutput),
    /// Browsing stopped without a listing: the folder couldn't be listed (`failed`), or another folder was
    /// chosen. Never an empty listing, which the browse bookkeeping would take for every file gone.
    Stopped { probes: std::collections::HashMap<String, lightcraft_engine::media::ProbeInfo>, failed: bool },
}

impl ScanEnd {
    /// The probes this end hands back to the session.
    fn into_probes(self) -> std::collections::HashMap<String, lightcraft_engine::media::ProbeInfo> {
        match self {
            ScanEnd::Done(out) => out.probes,
            ScanEnd::Stopped { probes, .. } => probes,
        }
    }
}

/// Scans stopped without waiting for their workers (by the owner), in the order they were stopped, which is
/// the order they started (one scan runs at a time), and which of their probes went back to the session.
#[derive(Default)]
pub struct StoppingScans {
    library: Option<u64>,
    /// How many scans were stopped: each one's number.
    stopped: u64,
    /// Each stopped scan's number and channel, kept until its worker ends.
    pending: Vec<(u64, std::sync::mpsc::Receiver<ScanEnd>)>,
    /// The probes a stopped scan put back: by whom, and what they said (to tell they are still the ones there).
    from: std::collections::HashMap<String, (u64, ProbeMark)>,
}

/// What tells two probes of one file apart: a file that changed but kept its size has another content hash.
type ProbeMark = (u64, Option<String>, Option<String>);

fn mark(p: &lightcraft_engine::media::ProbeInfo) -> ProbeMark {
    (p.file_size, p.content_hash.clone(), p.file_modified.clone())
}

impl StoppingScans {
    pub fn stop(&mut self, library: u64, rx: Receiver<ScanEnd>) {
        if self.library != Some(library) {
            *self = Self { library: Some(library), ..Default::default() }
        }
        self.stopped = self.stopped.saturating_add(1);
        self.pending.push((self.stopped, rx))
    }
    pub fn collect(&mut self, session: &mut Session) -> bool {
        if self.pending.is_empty() {
            return false;
        }
        if self.library != Some(session.library_generation()) {
            *self = Self::default();
            return false;
        }
        let probes = &mut session.import_probes;
        let StoppingScans { pending, from, .. } = self;
        pending.retain(|(seq, rx)| match rx.try_recv() {
            Ok(end) => {
                for (k, v) in end.into_probes() {
                    let replace = match probes.get(&k) {
                        None => true,
                        Some(have) => from.get(&k).is_some_and(|(by, m)| by < seq && *m == mark(have)),
                    };
                    if replace {
                        from.insert(k.clone(), (*seq, mark(&v)));
                        probes.insert(k, v);
                    }
                }
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
        });
        if pending.is_empty() {
            from.clear()
        }
        !pending.is_empty()
    }
}

pub fn review(session: &mut Session, paths: &[String]) -> Result<(Arc<ScanProgress>, Receiver<ScanEnd>), String> {
    let (input, paths) = ScanInput::new(session, paths);
    let progress = std::sync::Arc::new(ScanProgress::default());
    let (tx, rx) = std::sync::mpsc::channel();
    let p = progress.clone();
    let job = move || {
        let _ = tx.send(ScanEnd::Done(scan_with(input, &paths, &p)));
    };
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::Builder::new().name("lc-import-scan".into()).spawn(job).map_err(|e| e.to_string())?;
    #[cfg(target_arch = "wasm32")]
    job();

    Ok((progress, rx))
}

pub struct Browse {
    input: ScanInput,
    given: String,
    sort: lightcraft_engine::catalog::Sort,
    subfolders: bool,
    p: Arc<ScanProgress>,
    tx: Sender<ScanEnd>,
    resolved_tx: Sender<String>,
    errors: Sender<String>,
}
pub struct Listing {
    pub progress: Arc<ScanProgress>,
    pub rx: Receiver<ScanEnd>,
    pub resolved: Receiver<String>,
    pub errors: Receiver<String>,
}

impl Browse {
    pub fn prepare(session: &mut Session, dir_s: String, path: &str, subfolders: bool) -> (Self, Listing) {
        session.browse = Some(lightcraft_engine::Browse { path: dir_s.clone(), subfolders });
        session.source = lightcraft_engine::LibrarySource::Folder;
        // the photos the library already knows from this folder show at once: keep or pick the active one
        session.keep_active_in_view();
        let (input, _) = ScanInput::new(session, std::slice::from_ref(&dir_s));
        let progress = std::sync::Arc::new(ScanProgress::default());
        let (tx, rx) = std::sync::mpsc::channel();
        let p = progress.clone();
        // the worker resolves the path as given: on Unix `link/..` is the folder above where the link points, which the
        // spelling (`..` taken out by name) can't tell
        let given = path.to_owned();
        let sort = session.sort;
        let (resolved_tx, resolved) = std::sync::mpsc::channel();

        let (errors, log) = mpsc::channel();
        (Self { input, given, sort, subfolders, p, tx, resolved_tx, errors }, Listing { progress, rx, resolved, errors: log })
    }
    pub fn run(self) {
        let Self { mut input, given, sort, subfolders, p, tx, resolved_tx, errors } = self;
        let root = match resolve_browse_root(&given) {
            Ok(root) => root,
            Err(e) => {
                let _ = errors.send(format!("browse: can't read {given}: {e}"));
                let _ = tx.send(ScanEnd::Stopped { probes: input.take_probes(), failed: true });
                return;
            }
        };
        let _ = resolved_tx.send(root.clone());
        // (never the library's data folders, whose thumbnails the import would otherwise read as photos)
        let files = match lightcraft_engine::import::browse_files(&input, &root, subfolders) {
            Ok(files) => files,
            Err(e) => {
                // no listing is sent: the scan ends as failed, and no record is taken for a file gone
                let _ = errors.send(format!("browse: can't list {root}: {e}"));
                let _ = tx.send(ScanEnd::Stopped { probes: input.take_probes(), failed: true });
                return;
            }
        };
        // Nothing is read here: the import that follows reads the files and adds them batch by
        // batch, first screen first, so the view fills while the rest is read (PERF-CULL-1).
        // Another folder chosen meanwhile (`p.cancel`) stops the ordering, and no listing is sent.
        let Some(queue) = lightcraft_engine::import::browse_queue_until(&input, files.clone(), &sort, &p.cancel) else {
            let _ = tx.send(ScanEnd::Stopped { probes: input.take_probes(), failed: false });
            return;
        };
        p.total.store(queue.len(), Ordering::Relaxed);
        p.done.store(queue.len(), Ordering::Relaxed);
        // the files the library knows come too, marked as such: the folder bookkeeping (browse
        // times, records of files gone) needs the whole listing; only the queue is imported
        let queued: std::collections::HashSet<&String> = queue.iter().collect();
        let known: Vec<String> = files.iter().filter(|f| !queued.contains(f)).cloned().collect();
        let known =
            known.into_iter().map(|path| lightcraft_engine::import::ImportCandidate { path, duplicate: Some("path".into()), ..Default::default() });
        let candidates =
            queue.iter().cloned().map(|path| lightcraft_engine::import::ImportCandidate { path, ..Default::default() }).chain(known).collect();
        // the probes of earlier scans go back to the session with the result, for the import that follows
        // (a browse imports nothing from a review, so no folder listing goes with it)
        let listed = lightcraft_engine::import::ListedFolders::default();
        let _ = tx.send(ScanEnd::Done(lightcraft_engine::import::ScanOutput {
            candidates,
            probes: input.take_probes(),
            truncated: false,
            unreadable: 0,
            unsupported: 0,
            listed,
        }));
    }
}
/// The browsed folder `given` (the path as `browse` received it, not its [`lightcraft_engine::import::browse_spelling`])
/// as [`lightcraft_engine::import::browse_path`] resolves it, checked to be a folder: on the browse worker, as it reads the disk.
fn resolve_browse_root(given: &str) -> Result<String, String> {
    let dir = lightcraft_engine::import::browse_path(std::path::Path::new(given)).map_err(|e| e.to_string())?;
    if !dir.is_dir() {
        return Err(format!("{given}: not a folder"));
    }
    Ok(dir.to_string_lossy().trim_end_matches(['/', '\\']).to_string())
}

pub fn local_import(session: &mut Session, candidates: Vec<lightcraft_engine::import::ImportCandidate>) -> Option<ImportTask> {
    if let Some(b) = session.browse.clone() {
        let listed: Vec<String> = candidates.iter().map(|c| c.path.clone()).collect();
        session.note_browsed(&b.path, &listed);
        session.forget_gone_from(&b.path, b.subfolders, &listed);
    }
    let queue: Vec<_> =
        candidates.into_iter().filter(|c| c.duplicate.as_deref() != Some("path") && !c.local && c.error.is_none()).map(|c| c.path).collect();
    (!queue.is_empty()).then(|| ImportTask::new(session, queue, serde_json::json!({"mode":"add","local":true}), session.undo.len(), true))
}
