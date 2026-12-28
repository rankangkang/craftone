//! Agent-facing session state: photo version tokens, request idempotency, independent browse
//! sessions, develop drafts, and 1:1 tile tokens.

use std::collections::{HashMap, VecDeque};

use lightcraft_catalog::{Photo, PhotoId};
use lightcraft_develop::DevelopSettings;
use serde_json::{Map, Value, json};

use crate::Result;
use crate::cmd::bad;

/// How many completed `requestId` results the session keeps.
pub(crate) const IDEMPOTENCY_CAP: usize = 256;
/// How many independent browse sessions the session keeps.
pub(crate) const BROWSE_CAP: usize = 32;
/// How many independent develop drafts the session keeps.
pub(crate) const DRAFT_CAP: usize = 32;
/// How many 1:1 tile tokens the session keeps.
pub(crate) const TILE_CAP: usize = 64;

/// Session-scoped agent state. Browse cursors, develop drafts and tile tokens live here and never
/// touch the user's view, filter or selection.
#[derive(Clone, Debug)]
pub struct AgentState {
    pub(crate) idempotency: IdempotencyStore,
    pub(crate) browse: BoundedStore<BrowseSession>,
    pub(crate) drafts: BoundedStore<DevelopDraft>,
    pub(crate) tiles: BoundedStore<TileToken>,
    next_browse: u64,
    next_draft: u64,
    next_tile: u64,
}

impl Default for AgentState {
    fn default() -> Self {
        Self {
            idempotency: IdempotencyStore::default(),
            browse: BoundedStore::new(BROWSE_CAP),
            drafts: BoundedStore::new(DRAFT_CAP),
            tiles: BoundedStore::new(TILE_CAP),
            next_browse: 1,
            next_draft: 1,
            next_tile: 1,
        }
    }
}

impl AgentState {
    /// Drop everything scoped to the library that was open: browse sessions, drafts, tile tokens
    /// and `requestId` outcomes. ID counters stay monotonic so ids never repeat across libraries.
    pub fn library_changed(&mut self) {
        self.idempotency = IdempotencyStore::default();
        self.browse = BoundedStore::new(BROWSE_CAP);
        self.drafts = BoundedStore::new(DRAFT_CAP);
        self.tiles = BoundedStore::new(TILE_CAP);
    }

    pub(crate) fn alloc_browse_id(&mut self) -> String {
        let id = format!("browse-{}", self.next_browse);
        self.next_browse = self.next_browse.saturating_add(1);
        id
    }

    pub(crate) fn alloc_draft_id(&mut self) -> String {
        let id = format!("draft-{}", self.next_draft);
        self.next_draft = self.next_draft.saturating_add(1);
        id
    }

    pub(crate) fn alloc_tile_id(&mut self) -> String {
        let id = format!("tile-{}", self.next_tile);
        self.next_tile = self.next_tile.saturating_add(1);
        id
    }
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

/// Insertion-ordered map that drops the oldest entry when it is full.
#[derive(Clone, Debug)]
pub(crate) struct BoundedStore<T> {
    cap: usize,
    order: VecDeque<String>,
    entries: HashMap<String, T>,
}

impl<T> BoundedStore<T> {
    pub(crate) fn new(cap: usize) -> Self {
        Self { cap: cap.max(1), order: VecDeque::new(), entries: HashMap::new() }
    }

    pub(crate) fn get(&self, id: &str) -> Option<&T> {
        self.entries.get(id)
    }

    pub(crate) fn get_mut(&mut self, id: &str) -> Option<&mut T> {
        self.entries.get_mut(id)
    }

    pub(crate) fn insert(&mut self, id: String, value: T) {
        if let Some(slot) = self.entries.get_mut(&id) {
            *slot = value;
            return;
        }
        while self.entries.len() >= self.cap {
            let Some(old) = self.order.pop_front() else { break };
            self.entries.remove(&old);
        }
        self.order.push_back(id.clone());
        self.entries.insert(id, value);
    }

    pub(crate) fn remove(&mut self, id: &str) -> Option<T> {
        let value = self.entries.remove(id)?;
        self.order.retain(|kept| kept != id);
        Some(value)
    }
}

impl<T> Default for BoundedStore<T> {
    fn default() -> Self {
        Self::new(32)
    }
}

/// Frozen photo list and independent cursor for one agent browse session.
#[derive(Clone, Debug)]
pub(crate) struct BrowseSession {
    pub id: String,
    pub ids: Vec<PhotoId>,
    pub page_size: usize,
    pub cursor: usize,
}

/// In-memory develop settings that can be previewed without writing the catalog.
#[derive(Clone, Debug)]
pub(crate) struct DevelopDraft {
    pub id: String,
    pub photo_id: PhotoId,
    pub base_version: String,
    pub base_settings: DevelopSettings,
    pub settings: DevelopSettings,
    /// Bumped by every successful change so tiles rendered before it are refused as stale.
    pub revision: u64,
}

/// One 1:1 (or scaled) sub-region preview, used later by cross-tile heal/clone.
#[derive(Clone, Debug)]
pub(crate) struct TileToken {
    pub id: String,
    pub photo_id: PhotoId,
    pub draft_id: Option<String>,
    pub draft_revision: Option<u64>,
    pub version_token: String,
    pub image_w: usize,
    pub image_h: usize,
    /// The full-output pixel window this tile rendered.
    pub region_px: [usize; 4],
    pub region_norm: [f64; 4],
    pub output_w: usize,
    pub output_h: usize,
}

/// An optional boolean parameter: absent or `null` is `None`; any other non-boolean is an error.
pub(crate) fn bool_param(p: &Value, key: &str, cmd: &str) -> Result<Option<bool>> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(bad(cmd, format!("`{key}` must be true or false"))),
    }
}

/// An optional string parameter: absent or `null` is `None`; any other non-string is an error.
pub(crate) fn opt_str<'a>(p: &'a Value, key: &str, cmd: &str) -> Result<Option<&'a str>> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value)),
        Some(_) => Err(bad(cmd, format!("`{key}` must be a string"))),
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

/// Deterministic version token for one photo: source identity, develop, meta, versions, history
/// position, trash state and virtual-copy origin.
pub fn photo_version_token(photo: &Photo) -> String {
    let source = match &photo.source {
        lightcraft_catalog::Source::File { path } => json!({"type": "file", "path": path}),
        lightcraft_catalog::Source::Demo { scene } => json!({"type": "demo", "scene": scene}),
    };
    let versions: Vec<Value> = photo.versions.iter().map(|version| json!({"name": version.name, "settings": version.settings})).collect();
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
        "copyOf": photo.copy_of,
        "deleted": photo.deleted,
        "local": photo.local,
        "historyLen": photo.history.len(),
        "historyCursor": photo.history_cursor,
        "versions": versions,
    });
    digest_value(&payload)
}

/// Digest of a normalized `agent.applyBatch` payload (`items` and `label` only).
pub(crate) fn apply_batch_digest(items: &Value, label: Option<&str>) -> String {
    digest_value(&json!({"items": items, "label": label}))
}
