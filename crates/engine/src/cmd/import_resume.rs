//! Persisted copy-import jobs: inspection, verification, resume, and dismissal.

use super::{CommandSpec, Result, Session, always, bad, bool_or, cmd, str_param};
use crate::import::resume::{self, CopyImportJob, ItemState};
use serde_json::{Value, json};

fn state_counts(job: &CopyImportJob, verified: Option<&resume::VerifyReport>) -> Value {
    match verified {
        Some(report) => json!({
            "total": report.total,
            "cataloged": report.cataloged,
            "copied": report.copied,
            "pending": report.pending,
            "skipped": report.skipped,
            "failed": report.failed,
            "tampered": report.tampered,
            "alreadyDone": report.already_done,
            "readyExisting": report.ready_existing,
            "readyCopy": report.ready_copy,
            "catalogedExisting": report.cataloged_existing,
            "copiedNew": report.copied_new,
        }),
        None => json!({
            "total": job.items.len(),
            "cataloged": job.items.iter().filter(|item| item.state == ItemState::Cataloged).count(),
            "copied": job.items.iter().filter(|item| item.state == ItemState::Copied).count(),
            "pending": job.items.iter().filter(|item| item.state == ItemState::Pending).count(),
            "skipped": job.items.iter().filter(|item| item.state == ItemState::Skipped).count(),
            "failed": job.items.iter().filter(|item| item.state == ItemState::Failed).count(),
        }),
    }
}

fn import_jobs(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "library.importJobs";
    if !resume::available(s) {
        return Ok(json!({"available": false, "jobs": []}));
    }
    let verify = bool_or(p, "verify", false);
    let id = str_param(p, "id").filter(|id| !id.is_empty());
    let jobs = match id {
        Some(id) => vec![resume::job(s, id).map_err(|error| bad(C, error))?],
        None => resume::jobs(s).map_err(|error| bad(C, error))?,
    };
    let jobs = jobs
        .into_iter()
        .map(|job| {
            let verification = verify.then(|| resume::verify_job(s, &job));
            let counts = state_counts(&job, verification.as_ref());
            let mut value = serde_json::to_value(&job).map_err(|error| bad(C, error.to_string()))?;
            value["counts"] = counts;
            if let Some(verification) = verification {
                value["verification"] = serde_json::to_value(verification).map_err(|error| bad(C, error.to_string()))?;
            }
            Ok(value)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"available": true, "jobs": jobs}))
}

fn resume_import(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "library.resumeImport";
    if !resume::available(s) {
        return Err(bad(C, "open a library on disk to resume a copy import"));
    }
    let id = str_param(p, "id").filter(|id| !id.is_empty());
    let dry_run = bool_or(p, "dryRun", false);
    let job = resume::resolve_job(s, id).map_err(|error| bad(C, error))?;
    let report = if dry_run {
        resume::dry_run_job(s, &job.id).map_err(|error| bad(C, error))?
    } else {
        resume::resume_job(s, &job.id).map_err(|error| bad(C, error))?
    };
    serde_json::to_value(report).map_err(|error| bad(C, error.to_string()))
}

fn dismiss_import_job(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "library.dismissImportJob";
    let id = str_param(p, "id").filter(|id| !id.is_empty()).ok_or_else(|| bad(C, "missing import job id"))?;
    resume::dismiss(s, id).map_err(|error| bad(C, error))?;
    Ok(json!({"dismissed": id}))
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            read "library.importJobs",
            "List Import Jobs",
            [],
            None,
            "{id?: job id, verify?: bool (default false)} → {available, jobs: [{id, created_at, status, destination, organize, rename, album, preset, keywords, dng, items: [{source, destination, source_hash, source_len, state, photo_id, error}], counts, verification?}]} — persisted copy-import jobs for the open library, newest first; a job left running is reported interrupted, and verify re-reads destination and source files without changing them",
            always,
            import_jobs
        ),
        cmd!(
            "library.resumeImport",
            "Resume Copy Import",
            [],
            None,
            "{id?: import job id (default: latest unfinished job), dryRun?: bool (default false)} → {jobId, resumed, catalogedExisting, copiedNew, alreadyDone, failed, status, failures?} — verifies receipts, catalogs verified copies without copying again, copies unfinished files without overwriting, and completes the job as one catalog undo step; dryRun reports the same counts without changing files or records",
            always,
            resume_import
        ),
        cmd!(
            "library.dismissImportJob",
            "Dismiss Import Job",
            [],
            None,
            "{id} → {dismissed} — remove a finished or abandoned copy-import record from the manifest; photos and files are left untouched",
            always,
            dismiss_import_job
        ),
    ]
}
