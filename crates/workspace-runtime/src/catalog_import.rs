//! Catalog reading, staged import and archive finalization. A failed
//! durable save after a successful commit must still finish the index.
#[cfg(not(target_arch = "wasm32"))]
use lightcraft_engine::lightroom_job::LightroomProgress;
use lightcraft_engine::{
    Session,
    lightroom_job::{LightroomArchiveFinalization, PreparedLightroom},
};
use serde_json::Value;
#[cfg(not(target_arch = "wasm32"))]
use serde_json::json;
#[cfg(not(target_arch = "wasm32"))]
use std::{path::PathBuf, sync::Arc};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    task::Waker,
};

pub struct Staged(Option<Box<PreparedLightroom>>);
impl Drop for Staged {
    fn drop(&mut self) {
        if let Some(p) = self.0.take() {
            p.rollback()
        }
    }
}
pub enum Message {
    Inspected(Result<Value, String>),
    Prepared(Result<Staged, String>),
    Finalized(Result<(), String>),
}

#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_inspect(
    path: PathBuf,
    temp: Option<PathBuf>,
    cancel: Arc<AtomicBool>,
    progress: LightroomProgress,
    tx: mpsc::Sender<Message>,
    ctx: Waker,
) -> Result<(), String> {
    std::thread::Builder::new()
        .name("lc-lightroom-inspect".into())
        .spawn(move || {
            let result = lightcraft_engine::guard::catch("Lightroom inspect", || {
                lightcraft_engine::lightroom_catalog::read_source(&path, temp.as_deref(), &cancel, &progress.catalog_total, &progress.catalog_done)
            })
            .and_then(|r| r.map(inspect_report));
            let _ = tx.send(Message::Inspected(result));
            ctx.wake();
        })
        .map(|_| ())
        .map_err(|e| format!("could not start Lightroom inspect: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_prepare(
    mut job: lightcraft_engine::lightroom_job::LightroomJob,
    cancel: Arc<AtomicBool>,
    tx: mpsc::Sender<Message>,
    ctx: Waker,
) -> Result<(), String> {
    std::thread::Builder::new()
        .name("lc-lightroom-import".into())
        .spawn(move || {
            let result =
                lightcraft_engine::guard::catch("Lightroom import", || job.prepare(&cancel)).and_then(|r| r.map(Box::new).map_err(|e| e.to_string()));
            let _ = tx.send(Message::Prepared(result.map(|p| Staged(Some(p)))));
            ctx.wake();
        })
        .map(|_| ())
        .map_err(|e| format!("could not start Lightroom import: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_finalize(
    finalization: lightcraft_engine::lightroom_job::LightroomArchiveFinalization,
    tx: mpsc::Sender<Message>,
    ctx: Waker,
) -> Result<(), String> {
    std::thread::Builder::new()
        .name("lc-lightroom-finalize".into())
        .spawn(move || {
            let result = lightcraft_engine::guard::catch("Lightroom archive finalization", || finalization.finish())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = tx.send(Message::Finalized(result));
            ctx.wake();
        })
        .map(|_| ())
        .map_err(|e| format!("could not start Lightroom archive finalization: {e}"))
}

#[cfg(target_arch = "wasm32")]
pub fn spawn_finalize(
    _finalization: lightcraft_engine::lightroom_job::LightroomArchiveFinalization,
    _tx: mpsc::Sender<Message>,
    _ctx: Waker,
) -> Result<(), String> {
    Err("Lightroom catalog import is unavailable in browser builds; open the catalog in the native Craftone app".into())
}

/// What `status` and the result window show for an inspected catalog: counts, missing originals,
/// warnings and skipped images.
#[cfg(not(target_arch = "wasm32"))]
pub fn inspect_report(data: lightcraft_engine::lightroom_catalog::CatalogImport) -> Value {
    json!({
        "photos": data.photos.len(),
        "collections": data.collections.iter().filter(|r| r.get("systemOnly").and_then(Value::as_f64).unwrap_or(0.0) == 0.0).count(),
        "missing": data.photos.iter().filter(|p| !p.original_is_file()).map(|p| &p.path).collect::<Vec<_>>(),
        "warnings": data.warnings,
        "skipped": data.skipped,
    })
}

pub struct Committed {
    pub report: Value,
    pub finalization: LightroomArchiveFinalization,
    pub commit_error: Option<String>,
}

pub fn apply(session: &mut Session, mut staged: Staged, cancel: &AtomicBool) -> Result<Option<Committed>, String> {
    let Some(prepared) = staged.0.as_ref() else { return Err("Lightroom import did not commit".into()) };
    if cancel.load(Ordering::Relaxed) {
        return Ok(None);
    }
    if prepared.is_cancelled() || !prepared.token().matches(session) {
        return Err("Lightroom import belongs to a different open library".into());
    }
    let mut completion = None;
    let committed = session.execute_fn("library.importLightroom", |s| {
        let prepared = staged.0.take().ok_or_else(|| lightcraft_engine::EngineError::Other("Lightroom import did not commit".into()))?;
        let done = lightcraft_engine::lightroom_job::commit_prepared(s, *prepared)?;
        let report = done.report.clone();
        completion = Some(done);
        Ok(report)
    });
    let commit_error = committed.err().map(|e| e.to_string());
    let Some(done) = completion else { return Err(commit_error.unwrap_or_else(|| "Lightroom import did not commit".into())) };
    Ok(Some(Committed { report: done.report, finalization: done.finalization, commit_error }))
}
