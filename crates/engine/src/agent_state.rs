//! Agent-facing session state: photo version tokens, request idempotency, and room for later
//! browse/draft work (Wave 5C).

use std::collections::{HashMap, VecDeque};

use lightcraft_catalog::Photo;
use serde_json::{Map, Value, json};

/// How many completed `requestId` results the session keeps.
pub(crate) const IDEMPOTENCY_CAP: usize = 256;

/// Session-scoped agent state. Browse cursors and develop drafts will live here later.
#[derive(Clone, Debug, Default)]
pub struct AgentState {
    pub(crate) idempotency: IdempotencyStore,
}

/// One stored `requestId` outcome.
#[derive(Clone, Debug)]
pub(crate) struct IdempotencyEntry {
    pub digest: String,
    pub result: Value,
}

/// Bounded map of `requestId` → digest + result. Oldest entries leave first.
#[derive(Clone, Debug, Default)]
pub(crate) struct IdempotencyStore {
    order: VecDeque<String>,
    entries: HashMap<String, IdempotencyEntry>,
}

impl IdempotencyStore {
    pub(crate) fn get(&self, request_id: &str) -> Option<&IdempotencyEntry> {
        self.entries.get(request_id)
    }

    pub(crate) fn insert(&mut self, request_id: String, digest: String, result: Value) {
        if self.entries.contains_key(&request_id) {
            if let Some(entry) = self.entries.get_mut(&request_id) {
                entry.digest = digest;
                entry.result = result;
            }
            return;
        }
        while self.entries.len() >= IDEMPOTENCY_CAP {
            let Some(old) = self.order.pop_front() else { break };
            self.entries.remove(&old);
        }
        self.order.push_back(request_id.clone());
        self.entries.insert(request_id, IdempotencyEntry { digest, result });
    }
}

/// Lowercase hex SHA-256 of `bytes`.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    lightcraft_denoise_core::hash::sha256_hex(bytes)
}

/// JSON with object keys sorted, so two equal payloads hash the same.
pub(crate) fn canonical_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = Map::new();
            for key in keys {
                if let Some(child) = map.get(key) {
                    out.insert(key.clone(), canonical_json(child));
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical_json).collect()),
        other => other.clone(),
    }
}

/// SHA-256 of the canonical JSON of `value`.
pub(crate) fn digest_value(value: &Value) -> String {
    let canonical = canonical_json(value);
    let bytes = serde_json::to_vec(&canonical).unwrap_or_default();
    sha256_hex(&bytes)
}

/// Deterministic version token for one photo: source identity plus develop, meta and history length.
pub fn photo_version_token(photo: &Photo) -> String {
    let source = match &photo.source {
        lightcraft_catalog::Source::File { path } => json!({"type": "file", "path": path}),
        lightcraft_catalog::Source::Demo { scene } => json!({"type": "demo", "scene": scene}),
    };
    let payload = json!({
        "id": photo.id.0,
        "source": source,
        "contentHash": photo.content_hash,
        "fileModified": photo.file_modified,
        "fileLen": photo.file_size,
        "develop": photo.develop.as_ref(),
        "meta": photo.meta,
        "rating": photo.rating,
        "flag": photo.flag,
        "colorLabel": photo.label,
        "copyName": photo.copy_name,
        "historyLen": photo.history.len(),
    });
    digest_value(&payload)
}

/// Digest of a normalized `agent.applyBatch` payload (`items` and `label` only).
pub(crate) fn apply_batch_digest(items: &Value, label: Option<&str>) -> String {
    digest_value(&json!({"items": items, "label": label}))
}
