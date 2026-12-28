//! Agent batch writes, photo version tokens, request idempotency, and persisted job query/resume.

use std::collections::HashSet;

use lightcraft_catalog::keywords::{clean, same};
use lightcraft_catalog::{ColorLabel, Flag, Meta, Op, Photo, PhotoId};
use lightcraft_develop::{WbMode, controls};
use serde_json::{Value, json};

use super::{CommandSpec, always, bad, cmd};
use crate::agent_state::{apply_batch_digest, bool_param, opt_str, photo_version_token};
use crate::export::variants::MultiBatch;
use crate::export::write_file_new;
use crate::import::resume::{self, JobStatus};
use crate::{Result, Session};

const VERSION: &str = "agent.version";
const APPLY: &str = "agent.applyBatch";
const JOBS: &str = "agent.jobs";
const RESUME: &str = "agent.resumeJob";
const ITEM_FIELDS: &[&str] =
    &["photoId", "expectedVersion", "develop", "rating", "flag", "label", "title", "caption", "addKeywords", "removeKeywords"];

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            read "agent.version",
            "Photo Version Tokens",
            [],
            None,
            "{id?: photo, ids?: [photo]} → {versions: [{photoId, versionToken, historyLen}]} — tokens for `id`, `ids`, or the current selection; the selection is left as it is",
            always,
            version_cmd
        ),
        cmd!(
            "agent.applyBatch",
            "Apply Agent Batch",
            [],
            None,
            "{items: [{photoId, expectedVersion?, develop?: {controlId: number}, rating?: 0..5, flag?: pick|reject|none, label?: red|yellow|green|blue|purple|none|null, title?, caption?, addKeywords?: [..], removeKeywords?: [..]}], label?, requestId?, dryRun?} → {applied, replayed, requestId?, versions} or a dry-run preview; every item is checked first, a conflict or error writes nothing, and a successful batch is one undo step",
            always,
            apply_batch
        ),
        cmd!(
            read "agent.jobs",
            "List Persisted Jobs",
            [],
            None,
            "{kind?: all|import|export, verify?: bool} → {jobs: [{kind, id, status, createdAt, summary, resumable}]} — copy-import jobs and export history jobs that survive a restart",
            always,
            jobs_cmd
        ),
        cmd!(
            "agent.resumeJob",
            "Resume Persisted Job",
            [],
            None,
            "{kind: import|export, id?: job id, dryRun?: bool} → resume outcome; import uses the copy-import journal, export uses export history",
            always,
            resume_job_cmd
        ),
    ]
}

fn version_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    let ids = version_targets(s, p)?;
    let mut versions = Vec::new();
    for id in ids {
        let photo = live_photo(s, id, VERSION)?;
        versions.push(json!({
            "photoId": id.0,
            "versionToken": photo_version_token(photo),
            "historyLen": photo.history.len(),
        }));
    }
    Ok(json!({"versions": versions}))
}

fn version_targets(s: &Session, p: &Value) -> Result<Vec<PhotoId>> {
    if let Some(ids) = super::photo_ids(p, VERSION)? {
        return Ok(ids);
    }
    if let Some(id) = super::photo_id(p, VERSION)? {
        return Ok(vec![id]);
    }
    Ok(s.selected())
}

fn live_photo<'a>(s: &'a Session, id: PhotoId, cmd: &str) -> Result<&'a Photo> {
    match s.catalog.photo(id) {
        Some(photo) if !photo.deleted => Ok(photo),
        Some(_) => Err(bad(cmd, format!("photo {} is in Recently Deleted", id.0))),
        None => Err(bad(cmd, format!("photo {} was not found", id.0))),
    }
}

fn apply_batch(s: &mut Session, p: &Value) -> Result<Value> {
    let items = parse_items(p)?;
    let label = opt_str(p, "label", APPLY)?.map(str::to_string);
    let request_id = opt_str(p, "requestId", APPLY)?.filter(|id| !id.is_empty()).map(str::to_string);
    let dry_run = bool_param(p, "dryRun", APPLY)?.unwrap_or(false);
    let canonical = canonical_items(&items)?;
    let digest = apply_batch_digest(&Value::Array(canonical), label.as_deref());

    if !dry_run
        && let Some(id) = request_id.as_deref()
        && let Some(stored) = s.agent.idempotency.get(id)
    {
        if stored.digest == digest {
            return Ok(replayed_result(&stored.result));
        }
        return Err(bad(APPLY, format!("requestId conflict: `{id}` was already used with different parameters")));
    }

    let prepared = validate_batch(s, &items)?;
    if dry_run {
        return Ok(dry_run_preview(&prepared));
    }
    commit_batch(s, &prepared, label.as_deref().unwrap_or("Agent Batch"))?;
    let result = applied_result(s, &prepared, request_id.as_deref());
    if let Some(id) = request_id {
        s.agent.idempotency.insert(id, digest, result.clone());
    }
    note_added_keywords(s, &prepared);
    Ok(result)
}

fn parse_items(p: &Value) -> Result<Vec<Value>> {
    let Some(items) = p.get("items").and_then(Value::as_array) else {
        return Err(bad(APPLY, "`items` must be a list of per-photo edits"));
    };
    if items.is_empty() {
        return Err(bad(APPLY, "`items` must name at least one photo"));
    }
    let mut seen = HashSet::new();
    for item in items {
        let id = item_photo_id(item)?;
        if !seen.insert(id) {
            return Err(bad(APPLY, format!("duplicate photoId {id} in one batch")));
        }
    }
    Ok(items.clone())
}

/// The parsed, normalized form of each item: numbers are canonical (so `3` and `3.0` hash alike)
/// and every item must name at least one recognized edit.
fn canonical_items(items: &[Value]) -> Result<Vec<Value>> {
    items.iter().map(canonical_item).collect()
}

fn canonical_item(item: &Value) -> Result<Value> {
    let id = item_photo_id(item)?;
    let map = item.as_object().ok_or_else(|| bad(APPLY, format!("photo {id}: each item must be an object")))?;
    for key in map.keys() {
        if !ITEM_FIELDS.contains(&key.as_str()) {
            return Err(bad(APPLY, format!("photo {id}: unknown field `{key}`")));
        }
    }
    let mut out = serde_json::Map::new();
    out.insert("photoId".into(), json!(id));
    if let Some(expected) = opt_str(item, "expectedVersion", APPLY)? {
        out.insert("expectedVersion".into(), json!(expected));
    }
    if let Some(develop) = item.get("develop").filter(|v| !v.is_null()) {
        let map = develop
            .as_object()
            .filter(|m| !m.is_empty())
            .ok_or_else(|| bad(APPLY, format!("photo {id}: `develop` must be an object of control values")))?;
        let mut controls = serde_json::Map::new();
        for (control, value) in map {
            let number = value
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| bad(APPLY, format!("photo {id}: control `{control}` must be a finite number")))?;
            controls.insert(control.clone(), json!(if number == 0.0 { 0.0 } else { number }));
        }
        out.insert("develop".into(), Value::Object(controls));
    }
    if let Some(rating) = item.get("rating").filter(|v| !v.is_null()) {
        let rating = parse_rating(rating).map_err(|e| bad(APPLY, format!("photo {id}: {e}")))?;
        out.insert("rating".into(), json!(rating));
    }
    if let Some(flag) = item.get("flag").filter(|v| !v.is_null()) {
        let flag = parse_flag(flag).map_err(|e| bad(APPLY, format!("photo {id}: {e}")))?;
        out.insert("flag".into(), json!(flag));
    }
    if let Some(label) = item.get("label") {
        let label = parse_label(label).map_err(|e| bad(APPLY, format!("photo {id}: {e}")))?;
        out.insert("label".into(), json!(label));
    }
    for key in ["title", "caption"] {
        if let Some(text) = optional_string(item, key).map_err(|e| bad(APPLY, format!("photo {id}: {e}")))? {
            out.insert(key.into(), json!(text));
        }
    }
    for key in ["addKeywords", "removeKeywords"] {
        let listed = keyword_list(item, key).map_err(|e| bad(APPLY, format!("photo {id}: {e}")))?;
        if !listed.is_empty() {
            out.insert(key.into(), json!(listed));
        }
    }
    if !out.keys().any(|key| !matches!(key.as_str(), "photoId" | "expectedVersion")) {
        return Err(bad(APPLY, format!("photo {id}: each item needs at least one edit")));
    }
    Ok(Value::Object(out))
}

fn item_photo_id(item: &Value) -> Result<u64> {
    item.get("photoId").and_then(Value::as_u64).ok_or_else(|| bad(APPLY, "each item needs a whole-number `photoId`"))
}

struct PreparedItem {
    id: PhotoId,
    current_version: String,
    changes: Vec<Value>,
    ops: Vec<Op>,
    added_keywords: Vec<String>,
}

fn validate_batch(s: &Session, items: &[Value]) -> Result<Vec<PreparedItem>> {
    let mut prepared = Vec::new();
    let mut errors = Vec::new();
    for item in items {
        match prepare_item(s, item) {
            Ok(one) => prepared.push(one),
            Err(msg) => errors.push(msg),
        }
    }
    if errors.is_empty() { Ok(prepared) } else { Err(bad(APPLY, errors.join("; "))) }
}

fn prepare_item(s: &Session, item: &Value) -> std::result::Result<PreparedItem, String> {
    let id = PhotoId(item_photo_id(item).map_err(|e| e.to_string())?);
    let photo = live_photo(s, id, APPLY).map_err(|e| e.to_string())?;
    let current = photo_version_token(photo);
    let expected = opt_str(item, "expectedVersion", APPLY).map_err(|e| e.to_string())?;
    if let Some(expected) = expected
        && expected != current
    {
        return Err(format!("photo {} version conflict: expected {expected}, actual {current}", id.0));
    }
    let mut changes = Vec::new();
    let mut ops = Vec::new();
    let mut added_keywords = Vec::new();
    if let Some(develop) = item.get("develop").filter(|v| !v.is_null()) {
        let (op, change) = develop_change(s, photo, develop)?;
        ops.push(op);
        changes.push(change);
    }
    if let Some(rating) = item.get("rating").filter(|v| !v.is_null()) {
        let rating = parse_rating(rating)?;
        ops.push(Op::SetRating { id, rating });
        changes.push(json!({"field": "rating", "from": photo.rating, "to": rating}));
    }
    if let Some(flag) = item.get("flag").filter(|v| !v.is_null()) {
        let flag = parse_flag(flag)?;
        ops.push(Op::SetFlag { id, flag });
        changes.push(json!({"field": "flag", "from": photo.flag, "to": flag}));
    }
    if item.get("label").is_some() {
        let label = parse_label(item.get("label").unwrap_or(&Value::Null))?;
        ops.push(Op::SetLabel { id, label });
        changes.push(json!({"field": "label", "from": photo.label, "to": label}));
    }
    if needs_meta(item) {
        let (meta, added, change) = meta_change(s, photo, item)?;
        added_keywords = added;
        ops.push(Op::SetMeta { id, meta: Box::new(meta) });
        changes.push(change);
    }
    Ok(PreparedItem { id, current_version: current, changes, ops, added_keywords })
}

fn develop_change(s: &Session, photo: &Photo, develop: &Value) -> std::result::Result<(Op, Value), String> {
    let Some(map) = develop.as_object() else {
        return Err(format!("photo {} `develop` must be an object of control values", photo.id.0));
    };
    if map.is_empty() {
        return Err(format!("photo {} `develop` must name at least one control", photo.id.0));
    }
    let mut settings = (*photo.develop).clone();
    let mut applied = MapChanges::default();
    for (control, value) in map {
        let number =
            value.as_f64().filter(|n| n.is_finite()).ok_or_else(|| format!("photo {} control `{control}` must be a finite number", photo.id.0))?;
        if controls::find(control).is_none() {
            return Err(format!("photo {} unknown control `{control}`", photo.id.0));
        }
        if control == "wb.temp" || control == "wb.tint" {
            settings.wb.mode = WbMode::Custom;
        }
        if !controls::set(&mut settings, control, number) {
            return Err(format!("photo {} control `{control}` cannot be set", photo.id.0));
        }
        applied.0.push(json!({"control": control, "value": controls::get(&settings, control)}));
    }
    let label = if map.len() == 1 { map.keys().next().cloned().unwrap_or_else(|| "Edit".into()) } else { "Edit".into() };
    let op = s.develop_op(photo.id, settings, &label).ok_or_else(|| format!("photo {} was not found", photo.id.0))?;
    Ok((op, json!({"field": "develop", "controls": applied.0})))
}

#[derive(Default)]
struct MapChanges(Vec<Value>);

fn parse_rating(value: &Value) -> std::result::Result<u8, String> {
    let n = value.as_u64().or_else(|| value.as_f64().filter(|n| n.fract() == 0.0 && *n >= 0.0).map(|n| n as u64));
    match n {
        Some(n) if n <= 5 => Ok(n as u8),
        _ => Err("rating must be a whole number 0..5".into()),
    }
}

fn parse_flag(value: &Value) -> std::result::Result<Flag, String> {
    value.as_str().and_then(Flag::parse).ok_or_else(|| "flag must be pick|reject|none".into())
}

fn parse_label(value: &Value) -> std::result::Result<Option<ColorLabel>, String> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) if s.eq_ignore_ascii_case("none") || s.is_empty() => Ok(None),
        Value::String(s) => ColorLabel::parse(s).map(Some).ok_or_else(|| format!("unknown label `{s}`")),
        _ => Err("label must be red|yellow|green|blue|purple|none or null".into()),
    }
}

fn needs_meta(item: &Value) -> bool {
    ["title", "caption", "addKeywords", "removeKeywords"].iter().any(|k| item.get(*k).is_some_and(|v| !v.is_null()))
}

fn meta_change(s: &Session, photo: &Photo, item: &Value) -> std::result::Result<(Meta, Vec<String>, Value), String> {
    let mut meta = photo.meta.clone();
    if let Some(title) = optional_string(item, "title")? {
        meta.title = title;
    }
    if let Some(caption) = optional_string(item, "caption")? {
        meta.caption = caption;
    }
    let added = keyword_list(item, "addKeywords")?;
    for keyword in &added {
        s.catalog.check_keyword_name(keyword).map_err(|e| e.to_string())?;
        if !meta.keywords.iter().any(|have| same(have, keyword)) {
            meta.keywords.push(keyword.clone());
        }
    }
    let removed: HashSet<String> = keyword_list(item, "removeKeywords")?.into_iter().map(|k| k.to_lowercase()).collect();
    if !removed.is_empty() {
        meta.keywords.retain(|have| !removed.contains(&clean(have).to_lowercase()));
    }
    let change = json!({
        "field": "meta",
        "title": meta.title,
        "caption": meta.caption,
        "keywords": meta.keywords,
    });
    Ok((meta, added, change))
}

fn optional_string(item: &Value, key: &str) -> std::result::Result<Option<String>, String> {
    match item.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("`{key}` must be a string")),
    }
}

fn keyword_list(item: &Value, key: &str) -> std::result::Result<Vec<String>, String> {
    match item.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => {
            let mut out = Vec::new();
            for entry in list {
                let Some(raw) = entry.as_str() else {
                    return Err(format!("`{key}` must be a list of strings"));
                };
                let keyword = clean(raw);
                if !keyword.is_empty() {
                    out.push(keyword);
                }
            }
            Ok(out)
        }
        Some(_) => Err(format!("`{key}` must be a list of strings")),
    }
}

fn dry_run_preview(prepared: &[PreparedItem]) -> Value {
    let items: Vec<Value> =
        prepared.iter().map(|item| json!({"photoId": item.id.0, "currentVersion": item.current_version, "changes": item.changes})).collect();
    json!({"dryRun": true, "valid": true, "count": items.len(), "items": items})
}

fn commit_batch(s: &mut Session, prepared: &[PreparedItem], label: &str) -> Result<()> {
    let ops: Vec<Op> = prepared.iter().flat_map(|item| item.ops.iter().cloned()).collect();
    if ops.is_empty() {
        return Ok(());
    }
    s.commit(label, Op::Batch { ops })
}

fn applied_result(s: &Session, prepared: &[PreparedItem], request_id: Option<&str>) -> Value {
    let versions: Vec<Value> = prepared
        .iter()
        .filter_map(|item| s.catalog.photo(item.id).map(|photo| json!({"photoId": item.id.0, "versionToken": photo_version_token(photo)})))
        .collect();
    let mut out = json!({"applied": prepared.len(), "replayed": false, "versions": versions});
    if let Some(id) = request_id {
        out["requestId"] = json!(id);
    }
    out
}

fn replayed_result(stored: &Value) -> Value {
    let mut out = stored.clone();
    out["replayed"] = json!(true);
    out
}

fn note_added_keywords(s: &mut Session, prepared: &[PreparedItem]) {
    let added: Vec<String> = prepared.iter().flat_map(|item| item.added_keywords.iter().cloned()).collect();
    if !added.is_empty() {
        crate::cmd::keywords::note_recent(s, &added);
    }
}

fn jobs_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = opt_str(p, "kind", JOBS)?.unwrap_or("all");
    if !matches!(kind, "all" | "import" | "export") {
        return Err(bad(JOBS, "`kind` must be all, import or export"));
    }
    let verify = bool_param(p, "verify", JOBS)?.unwrap_or(false);
    let mut jobs = Vec::new();
    if kind != "export" {
        jobs.extend(import_jobs(s, verify)?);
    }
    if kind != "import" {
        jobs.extend(export_jobs(s)?);
    }
    Ok(json!({"jobs": jobs}))
}

fn import_jobs(s: &Session, verify: bool) -> Result<Vec<Value>> {
    if !resume::available(s) {
        return Ok(Vec::new());
    }
    let listed = resume::jobs(s).map_err(|e| bad(JOBS, e))?;
    listed
        .into_iter()
        .map(|job| {
            let verification = verify.then(|| resume::verify_job(s, &job));
            let mut summary = json!({
                "destination": job.destination,
                "items": job.items.len(),
                "cataloged": job.items.iter().filter(|item| item.state == resume::ItemState::Cataloged).count(),
            });
            if let Some(report) = verification {
                summary["verification"] = serde_json::to_value(report).map_err(|e| bad(JOBS, e.to_string()))?;
            }
            Ok(json!({
                "kind": "import",
                "id": job.id,
                "status": job_status_name(job.status),
                "createdAt": job.created_at,
                "summary": summary,
                "resumable": job.status != JobStatus::Completed,
            }))
        })
        .collect()
}

fn job_status_name(status: JobStatus) -> &'static str {
    match status {
        JobStatus::Running => "Running",
        JobStatus::Interrupted => "Interrupted",
        JobStatus::Completed => "Completed",
        JobStatus::Failed => "Failed",
    }
}

fn export_jobs(s: &Session) -> Result<Vec<Value>> {
    let records = crate::export::history::records(s).map_err(|e| bad(JOBS, e))?;
    let Some(list) = records.get("jobs").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    Ok(list.iter().map(export_job_row).collect())
}

fn export_job_row(job: &Value) -> Value {
    let last = job.get("last").filter(|v| !v.is_null());
    let cancelled = last.and_then(|v| v.get("cancelled")).and_then(Value::as_bool).unwrap_or(false);
    let failed = last.and_then(|v| v.get("failed")).and_then(Value::as_u64).unwrap_or(0);
    let status = if last.is_none() || cancelled {
        "Interrupted"
    } else if failed > 0 {
        "Failed"
    } else {
        "Completed"
    };
    json!({
        "kind": "export",
        "id": job.get("id").cloned().unwrap_or(Value::Null),
        "status": status,
        "createdAt": job.get("created").cloned().unwrap_or(Value::Null),
        "summary": {
            "dir": job.get("dir").cloned().unwrap_or(Value::Null),
            "photos": job.get("photos").cloned().unwrap_or(Value::Null),
            "outputs": job.get("outputs").cloned().unwrap_or(Value::Null),
            "total": job.get("total").cloned().unwrap_or(Value::Null),
            "last": job.get("last").cloned().unwrap_or(Value::Null),
        },
        "resumable": last.is_none() || cancelled || failed > 0,
    })
}

fn resume_job_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = opt_str(p, "kind", RESUME)?.ok_or_else(|| bad(RESUME, "`kind` must be import or export"))?;
    let id = opt_str(p, "id", RESUME)?.filter(|id| !id.is_empty());
    let dry_run = bool_param(p, "dryRun", RESUME)?.unwrap_or(false);
    match kind {
        "import" => resume_import(s, id, dry_run),
        "export" => resume_export(s, id, dry_run),
        _ => Err(bad(RESUME, "`kind` must be import or export")),
    }
}

fn resume_import(s: &mut Session, id: Option<&str>, dry_run: bool) -> Result<Value> {
    if !resume::available(s) {
        return Err(bad(RESUME, "open a library on disk to resume a copy import"));
    }
    let job = resume::resolve_job(s, id).map_err(|e| bad(RESUME, e))?;
    let report = if dry_run { resume::dry_run_job(s, &job.id) } else { resume::resume_job(s, &job.id) }.map_err(|e| bad(RESUME, e))?;
    let mut value = serde_json::to_value(report).map_err(|e| bad(RESUME, e.to_string()))?;
    value["kind"] = json!("import");
    Ok(value)
}

fn resume_export(s: &mut Session, id: Option<&str>, dry_run: bool) -> Result<Value> {
    let records = crate::export::history::records(s).map_err(|e| bad(RESUME, e))?;
    let jobs = records.get("jobs").and_then(Value::as_array).cloned().unwrap_or_default();
    let job = pick_export_job(&jobs, id)?;
    let job_id = job.get("id").and_then(Value::as_str).ok_or_else(|| bad(RESUME, "export job is missing an id"))?;
    let dir = job.get("dir").and_then(Value::as_str).ok_or_else(|| bad(RESUME, "export job is missing its output directory"))?;
    if dry_run {
        let mut row = export_job_row(&job);
        row["dryRun"] = json!(true);
        return Ok(row);
    }
    let plan = MultiBatch::prepare(s, &json!({"resume": job_id, "dir": dir})).map_err(|e| bad(RESUME, e))?;
    let mut result = plan.run(&mut write_file_new, &mut |_, _, _| true).map_err(|e| bad(RESUME, e))?;
    result["kind"] = json!("export");
    result["dryRun"] = json!(false);
    Ok(result)
}

fn pick_export_job(jobs: &[Value], id: Option<&str>) -> Result<Value> {
    if let Some(id) = id {
        return jobs
            .iter()
            .find(|job| job.get("id").and_then(Value::as_str) == Some(id))
            .cloned()
            .ok_or_else(|| bad(RESUME, format!("no export job {id}")));
    }
    jobs.iter()
        .find(|job| export_job_row(job).get("resumable").and_then(Value::as_bool) == Some(true))
        .cloned()
        .ok_or_else(|| bad(RESUME, "there is no resumable export job in this library"))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use lightcraft_catalog::{Flag, PhotoId};
    use serde_json::json;

    use super::*;
    use crate::agent_state::photo_version_token;
    use crate::export::{Destination, ExportOptions, export_batch};
    use crate::import::resume::{CopyImportItem, CopyImportJob, ItemState};

    fn demo() -> Session {
        Session::with_demo()
    }

    fn ids(s: &Session, n: usize) -> Vec<u64> {
        let mut ids: Vec<u64> = s.catalog.photos().filter(|photo| !photo.deleted).map(|photo| photo.id.0).collect();
        ids.sort_unstable();
        ids.into_iter().take(n).collect()
    }

    fn photo(s: &Session, id: u64) -> &Photo {
        s.catalog.photo(PhotoId(id)).expect("photo")
    }

    fn snapshot(s: &Session, ids: &[u64]) -> Vec<(u8, Flag, Vec<String>, usize, Option<f64>)> {
        ids.iter()
            .map(|id| {
                let p = photo(s, *id);
                (p.rating, p.flag, p.meta.keywords.clone(), p.history.len(), controls::get(&p.develop, "light.exposure"))
            })
            .collect()
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lc-agent-batch-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_png(path: &Path, seed: u8) {
        let image = lightcraft_raster::Rgba8::from_fn(24, 16, |x, y| [(x * 7) as u8, (y * 9) as u8, seed, 255]);
        let bytes = lightcraft_codecs::encode_png(&lightcraft_codecs::EncodeImage::rgba8(&image), &lightcraft_codecs::EncodeMeta::default()).unwrap();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn version_tokens_follow_selection_without_changing_it() {
        let mut s = demo();
        let all = ids(&s, 3);
        s.execute("library.select", &json!({"ids": [all[0], all[2]]})).unwrap();
        let before = s.selection.clone();
        let listed = s.execute("agent.version", &json!({})).unwrap();
        assert_eq!(listed["versions"].as_array().unwrap().len(), 2);
        assert_eq!(listed["versions"][0]["photoId"], all[0]);
        assert_eq!(s.selection, before);
        let one = s.execute("agent.version", &json!({"id": all[1]})).unwrap();
        assert_eq!(one["versions"][0]["photoId"], all[1]);
        assert_eq!(one["versions"][0]["versionToken"].as_str().unwrap().len(), 64);
        assert_eq!(s.selection, before);
        let token = photo_version_token(photo(&s, all[1]));
        assert_eq!(one["versions"][0]["versionToken"], token);
    }

    #[test]
    fn heterogeneous_batch_is_one_undo_and_leaves_selection() {
        let mut s = demo();
        let all = ids(&s, 3);
        s.execute("library.select", &json!({"ids": [all[0]]})).unwrap();
        let before_sel = s.selection.clone();
        let before = snapshot(&s, &all);
        let undo_before = s.undo.len();
        let result = s
            .execute(
                "agent.applyBatch",
                &json!({
                    "label": "Agent mix",
                    "items": [
                        {"photoId": all[0], "develop": {"light.exposure": 1.25}, "rating": 4},
                        {"photoId": all[1], "flag": "pick", "addKeywords": ["travel"]},
                        {"photoId": all[2], "develop": {"light.contrast": 20.0}, "rating": 2, "flag": "reject", "addKeywords": ["studio"]}
                    ]
                }),
            )
            .unwrap();
        assert_eq!(result["applied"], 3);
        assert_eq!(result["replayed"], false);
        assert_eq!(s.undo.len(), undo_before + 1);
        assert_eq!(s.selection, before_sel);
        assert_eq!(photo(&s, all[0]).rating, 4);
        assert!((controls::get(&photo(&s, all[0]).develop, "light.exposure").unwrap() - 1.25).abs() < 1e-9);
        assert_eq!(photo(&s, all[1]).flag, Flag::Pick);
        assert!(photo(&s, all[1]).meta.keywords.iter().any(|k| k == "travel"));
        assert_eq!(photo(&s, all[2]).rating, 2);
        assert_eq!(photo(&s, all[2]).flag, Flag::Reject);
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(snapshot(&s, &all), before);
        assert_eq!(s.selection, before_sel);
    }

    #[test]
    fn version_conflict_rejects_the_whole_batch_with_no_writes() {
        let mut s = demo();
        let all = ids(&s, 3);
        let versions = s.execute("agent.version", &json!({"ids": all})).unwrap();
        let token = |i: usize| versions["versions"][i]["versionToken"].as_str().unwrap().to_string();
        s.execute("library.select", &json!({"ids": [all[1]]})).unwrap();
        s.execute("photo.rate", &json!({"rating": 5})).unwrap();
        let before = snapshot(&s, &all);
        let undo_before = s.undo.len();
        let err = s
            .execute(
                "agent.applyBatch",
                &json!({
                    "items": [
                        {"photoId": all[0], "expectedVersion": token(0), "rating": 1},
                        {"photoId": all[1], "expectedVersion": token(1), "rating": 2},
                        {"photoId": all[2], "expectedVersion": token(2), "rating": 3}
                    ]
                }),
            )
            .unwrap_err()
            .to_string();
        assert!(err.contains("version conflict"), "{err}");
        assert!(err.contains(&all[1].to_string()), "{err}");
        assert_eq!(snapshot(&s, &all), before);
        assert_eq!(s.undo.len(), undo_before);
        assert_eq!(photo(&s, all[0]).rating, before[0].0);
        assert_eq!(photo(&s, all[2]).rating, before[2].0);
    }

    #[test]
    fn last_item_validation_failure_writes_nothing() {
        let mut s = demo();
        let all = ids(&s, 3);
        let before = snapshot(&s, &all);
        let undo_before = s.undo.len();
        let err = s
            .execute(
                "agent.applyBatch",
                &json!({
                    "items": [
                        {"photoId": all[0], "rating": 1},
                        {"photoId": all[1], "flag": "pick"},
                        {"photoId": all[2], "rating": 9}
                    ]
                }),
            )
            .unwrap_err()
            .to_string();
        assert!(err.contains("rating"), "{err}");
        assert_eq!(snapshot(&s, &all), before);
        assert_eq!(s.undo.len(), undo_before);
    }

    #[test]
    fn dry_run_previews_without_mutating() {
        let mut s = demo();
        let all = ids(&s, 2);
        let before = snapshot(&s, &all);
        let undo_before = s.undo.len();
        let preview = s
            .execute(
                "agent.applyBatch",
                &json!({
                    "dryRun": true,
                    "items": [
                        {"photoId": all[0], "rating": 3, "develop": {"light.exposure": 0.5}},
                        {"photoId": all[1], "flag": "pick"}
                    ]
                }),
            )
            .unwrap();
        assert_eq!(preview["dryRun"], true);
        assert_eq!(preview["valid"], true);
        assert_eq!(preview["count"], 2);
        assert_eq!(preview["items"][0]["photoId"], all[0]);
        assert!(!preview["items"][0]["changes"].as_array().unwrap().is_empty());
        assert_eq!(snapshot(&s, &all), before);
        assert_eq!(s.undo.len(), undo_before);
    }

    #[test]
    fn request_id_replays_and_refuses_a_different_payload() {
        let mut s = demo();
        let all = ids(&s, 1);
        let payload = json!({"requestId": "req-1", "items": [{"photoId": all[0], "rating": 3}]});
        let first = s.execute("agent.applyBatch", &payload).unwrap();
        assert_eq!(first["replayed"], false);
        let undo_after = s.undo.len();
        let rating = photo(&s, all[0]).rating;
        let replay = s.execute("agent.applyBatch", &payload).unwrap();
        assert_eq!(replay["replayed"], true);
        assert_eq!(replay["applied"], first["applied"]);
        assert_eq!(s.undo.len(), undo_after);
        assert_eq!(photo(&s, all[0]).rating, rating);
        let err = s.execute("agent.applyBatch", &json!({"requestId": "req-1", "items": [{"photoId": all[0], "rating": 1}]})).unwrap_err().to_string();
        assert!(err.contains("requestId conflict"), "{err}");
        assert_eq!(photo(&s, all[0]).rating, rating);
        assert_eq!(s.undo.len(), undo_after);
    }

    #[test]
    fn empty_or_duplicate_items_are_refused_before_any_write() {
        let mut s = demo();
        let all = ids(&s, 1);
        let before = snapshot(&s, &all);
        assert!(s.execute("agent.applyBatch", &json!({"items": []})).is_err());
        assert!(s.execute("agent.applyBatch", &json!({"items": [{"photoId": all[0], "rating": 1}, {"photoId": all[0], "rating": 2}]})).is_err());
        assert_eq!(snapshot(&s, &all), before);
    }

    #[test]
    fn unknown_fields_and_empty_items_are_refused_before_any_write() {
        let mut s = demo();
        let all = ids(&s, 2);
        let before = snapshot(&s, &all);
        let undo_before = s.undo.len();
        let empty = s.execute("agent.applyBatch", &json!({"items": [{"photoId": all[0]}]})).unwrap_err().to_string();
        assert!(empty.contains("at least one edit"), "{empty}");
        let typo = s.execute("agent.applyBatch", &json!({"items": [{"photoId": all[0], "rative": 3}]})).unwrap_err().to_string();
        assert!(typo.contains("unknown field `rative`"), "{typo}");
        let mixed = s
            .execute("agent.applyBatch", &json!({"items": [{"photoId": all[0], "rating": 2}, {"photoId": all[1], "flag": "pick", "oops": true}]}))
            .unwrap_err()
            .to_string();
        assert!(mixed.contains("unknown field `oops`"), "{mixed}");
        let empty_keywords =
            s.execute("agent.applyBatch", &json!({"items": [{"photoId": all[0], "addKeywords": [], "removeKeywords": []}]})).unwrap_err().to_string();
        assert!(empty_keywords.contains("at least one edit"), "{empty_keywords}");
        assert_eq!(snapshot(&s, &all), before, "no item of a refused batch is written");
        assert_eq!(s.undo.len(), undo_before);
    }

    #[test]
    fn request_id_digest_normalizes_numbers_and_wrong_types_are_refused() {
        let mut s = demo();
        let all = ids(&s, 1);
        let first = s.execute("agent.applyBatch", &json!({"requestId": "req-num", "items": [{"photoId": all[0], "rating": 3}]})).unwrap();
        assert_eq!(first["replayed"], false);
        let undo_after = s.undo.len();
        let replay = s.execute("agent.applyBatch", &json!({"requestId": "req-num", "items": [{"photoId": all[0], "rating": 3.0}]})).unwrap();
        assert_eq!(replay["replayed"], true, "3 and 3.0 are the same rating");
        assert_eq!(s.undo.len(), undo_after, "a replay writes nothing");
        assert_eq!(photo(&s, all[0]).rating, 3);
        let err =
            s.execute("agent.applyBatch", &json!({"requestId": "req-num", "items": [{"photoId": all[0], "rating": 1}]})).unwrap_err().to_string();
        assert!(err.contains("requestId conflict"), "{err}");

        let before = snapshot(&s, &all);
        for payload in [
            json!({"requestId": 7, "items": [{"photoId": all[0], "rating": 1}]}),
            json!({"dryRun": "yes", "items": [{"photoId": all[0], "rating": 1}]}),
            json!({"items": [{"photoId": all[0], "rating": 1, "expectedVersion": 5}]}),
        ] {
            assert!(s.execute("agent.applyBatch", &payload).is_err(), "{payload} must be refused");
        }
        assert_eq!(snapshot(&s, &all), before, "wrong-typed parameters write nothing");
        assert!(s.execute("agent.resumeJob", &json!({"kind": "import", "id": 9})).is_err());
        assert!(s.execute("agent.resumeJob", &json!({"kind": "import", "dryRun": "yes"})).is_err());
        assert!(s.execute("agent.jobs", &json!({"verify": 1})).is_err());
    }

    #[test]
    fn version_token_tracks_versions_history_trash_and_virtual_copies() {
        let mut s = demo();
        let id = ids(&s, 1)[0];
        s.execute("library.select", &json!({"ids": [id]})).unwrap();
        let token = |s: &Session| photo_version_token(photo(s, id));
        let t0 = token(&s);
        s.execute("version.create", &json!({"name": "Look A"})).unwrap();
        let t1 = token(&s);
        assert_ne!(t1, t0, "creating a version changes the token");
        s.execute("develop.set", &json!({"control": "light.exposure", "value": 0.6})).unwrap();
        assert_ne!(token(&s), t1, "an edit changes the token");
        s.execute("develop.set", &json!({"control": "light.contrast", "value": 12.0})).unwrap();
        let t2 = token(&s);
        assert_ne!(t2, t1, "a second edit changes the token");
        s.execute("history.previous", &json!({})).unwrap();
        assert_ne!(token(&s), t2, "moving the history cursor changes the token");
        s.execute("history.next", &json!({})).unwrap();
        assert_eq!(token(&s), t2, "moving the cursor back restores the token");
        s.execute("photo.delete", &json!({"ids": [id]})).unwrap();
        let deleted = token(&s);
        assert_ne!(deleted, t2, "moving to Recently Deleted changes the token");
        s.execute("photo.restore", &json!({"ids": [id]})).unwrap();
        let restored = token(&s);
        assert_ne!(restored, deleted, "restoring changes the token again");
        let mut trashed = photo(&s, id).clone();
        trashed.deleted = true;
        assert_ne!(photo_version_token(&trashed), restored, "deleted is part of the token");

        let mut copy = photo(&s, id).clone();
        copy.copy_of = Some(PhotoId(id + 1));
        assert_ne!(photo_version_token(&copy), t2, "copy_of is part of the token");
        copy.copy_of = None;
        copy.local = true;
        assert_ne!(photo_version_token(&copy), t2, "local is part of the token");
        s.execute("library.select", &json!({"ids": [id]})).unwrap();
        let made = s.execute("photo.virtualCopy", &json!({})).unwrap()["ids"][0].as_u64().unwrap();
        assert_ne!(photo_version_token(photo(&s, made)), t2, "a virtual copy has its own token");
    }

    #[test]
    fn jobs_list_and_resume_an_interrupted_copy_import() {
        let root = temp_dir("jobs");
        let library = root.join("library");
        let src = root.join("src");
        let destination = root.join("destination");
        fs::create_dir_all(&destination).unwrap();
        let source = src.join("one.png");
        let copied = destination.join("one.png");
        write_png(&source, 7);
        fs::copy(&source, &copied).unwrap();
        let hash = lightcraft_denoise_core::hash::sha256_file(&copied).unwrap();
        let len = fs::metadata(&copied).unwrap().len();

        let mut s = Session::new().with_fs();
        s.open_library(&library, false).unwrap();
        let job = CopyImportJob {
            id: "agent-import".into(),
            created_at: "2026-01-14T05:58:48".into(),
            status: JobStatus::Interrupted,
            destination: std::path::absolute(&destination).unwrap().to_string_lossy().into_owned(),
            organize: "flat".into(),
            rename: None,
            album: None,
            preset: None,
            keywords: Vec::new(),
            dng: false,
            items: vec![CopyImportItem {
                source: source.to_string_lossy().into_owned(),
                destination: Some(copied.to_string_lossy().into_owned()),
                source_hash: Some(hash),
                source_len: Some(len),
                state: ItemState::Copied,
                photo_id: None,
                error: None,
            }],
        };
        let manifest = json!({"version": 1, "jobs": [job]});
        fs::write(library.join("import-jobs.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();

        let listed = s.execute("agent.jobs", &json!({"kind": "import"})).unwrap();
        assert_eq!(listed["jobs"][0]["kind"], "import");
        assert_eq!(listed["jobs"][0]["id"], "agent-import");
        assert_eq!(listed["jobs"][0]["resumable"], true);

        let dry = s.execute("agent.resumeJob", &json!({"kind": "import", "id": "agent-import", "dryRun": true})).unwrap();
        assert_eq!(dry["dryRun"], true);
        assert_eq!(s.catalog.len(), 0);

        let resumed = s.execute("agent.resumeJob", &json!({"kind": "import", "id": "agent-import"})).unwrap();
        assert_eq!(resumed["kind"], "import");
        assert_eq!(resumed["status"], "Completed");
        assert_eq!(s.catalog.len(), 1);

        let out = root.join("export");
        fs::create_dir_all(&out).unwrap();
        let photo_id = s.catalog.photos().next().unwrap().id;
        let options = ExportOptions { resize: Some(crate::export::Resize::long_edge(32)), ..Default::default() };
        let to = Destination { dir: out.to_string_lossy().into_owned(), exact: None };
        export_batch(&mut s, &[photo_id], &options, &to, &mut crate::export::write_file_new, crate::export::Disk::native()).unwrap();
        let exports = s.execute("agent.jobs", &json!({"kind": "export"})).unwrap();
        assert_eq!(exports["jobs"][0]["kind"], "export");
        assert!(exports["jobs"][0]["id"].as_str().is_some());

        drop(s);
        let _ = fs::remove_dir_all(root);
    }
}
