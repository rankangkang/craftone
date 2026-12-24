//! Edit header, top strips and Quick Develop snapshots and registered-command adaptation.
use std::{
    hash::{Hash, Hasher},
    sync::Arc,
};

use lightcraft_engine::{Session, catalog::PhotoId, develop::DevelopSettings};
use lightcraft_workspace_api::{
    PhotoRef,
    header::{Action, Header, QUICK_ROWS, QuickDevelop, QuickView},
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// Host-owned display choices that change the header model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub workspace_controls: bool,
    pub quick_view: Option<QuickView>,
    pub quick_owner: Option<u64>,
}

/// Stable identity of the multi-photo grid context that owns Quick Develop.
pub fn quick_owner<V: Hash>(s: &Session, view: V) -> u64 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (s.library_generation(), view, s.active(), &s.selection.ids).hash(&mut hash);
    hash.finish()
}

struct Snapshot {
    photo: PhotoRef,
    settings: Arc<DevelopSettings>,
    revision: u64,
    state: State,
    selection: usize,
    owner: Option<u64>,
    auto_sync: bool,
    local_tone: bool,
    view: Arc<Header>,
}

/// Bounded single-snapshot cache for the Edit header and top strips.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, photo: PhotoRef, state: State) -> Option<Arc<Header>> {
        let id = crate::photos::resolve(s, photo).ok()?;
        let settings = s.develop_of(id)?;
        let revision = s.catalog.revision;
        let selection = s.selection.ids.len();
        let owner = if selection > 1 { state.quick_owner } else { None };
        let auto_sync = s.auto_sync;
        let local_tone = s.source_info(id).local_tone.is_some();
        if let Some(old) = &self.snapshot
            && old.photo == photo
            && old.revision == revision
            && old.state == state
            && old.selection == selection
            && old.owner == owner
            && old.auto_sync == auto_sync
            && old.local_tone == local_tone
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let view = Arc::new(build(s, id, photo, &settings, state, selection, owner));
        self.snapshot = Some(Snapshot { photo, settings, revision, state, selection, owner, auto_sync, local_tone, view: view.clone() });
        Some(view)
    }
}

/// Uncached read for adapters and tests that already hold a live session.
pub fn read(s: &Session, photo: PhotoRef, state: State) -> Option<Header> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    let selection = s.selection.ids.len();
    let owner = if selection > 1 { state.quick_owner } else { None };
    Some(build(s, id, photo, &settings, state, selection, owner))
}

fn build(s: &Session, id: PhotoId, photo: PhotoRef, d: &DevelopSettings, state: State, selection: usize, owner: Option<u64>) -> Header {
    let catalog = s.catalog.photo(id);
    let camera = (!state.workspace_controls).then(|| catalog.and_then(|p| p.meta.camera_name())).flatten();
    let preview_only = catalog.and_then(|p| p.preview_only.clone());
    let quick = match (selection > 1, state.quick_view, owner) {
        (true, Some(view), Some(owner)) => Some(QuickDevelop { photo, owner, view, selected: selection, rows: QUICK_ROWS }),
        _ => None,
    };
    let profile_amount = (d.profile.id != "lc.color").then(|| crate::edit::scalar(d, "profile.amount", true)).flatten();
    let camera_local_tone = s.source_info(id).local_tone.is_some().then_some(d.profile.camera_local_tone);
    Header {
        photo,
        workspace_controls: state.workspace_controls,
        bw: crate::mixer::is_bw(d),
        hdr: d.hdr.enabled,
        camera,
        preview_only,
        auto_sync: (s.auto_sync && selection > 1).then_some(selection),
        quick,
        profile_amount,
        camera_local_tone,
    }
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

/// Map one header or top-strip action to a registered engine command.
///
/// `quick_view` is the host's live grid mode; passing it separately lets a Quick
/// Develop request from a previous grid be refused before it reaches the engine.
pub fn command(s: &Session, action: &Action, quick_view: Option<QuickView>, quick_owner: Option<u64>) -> Result<Command, String> {
    Ok(match action {
        Action::SetTreatment { photo, bw } => {
            active_photo(s, *photo)?;
            ("develop.treatment", json!({"bw": bw}))
        }
        Action::Auto { photo, preserve } => {
            active_photo(s, *photo)?;
            ("develop.auto", if *preserve { json!({"colorPolicy":"preserve"}) } else { json!({}) })
        }
        Action::Hdr { photo, enabled } => {
            active_photo(s, *photo)?;
            ("develop.hdr", json!({"enabled": enabled}))
        }
        Action::Reset { photo } => {
            active_photo(s, *photo)?;
            ("develop.reset", json!({}))
        }
        Action::AutoSync { photo, on } => {
            active_photo(s, *photo)?;
            ("develop.autoSync", json!({"on": on}))
        }
        Action::QuickAdjust { photo, owner, view, control, delta } => {
            let id = active_photo(s, *photo)?;
            if s.selection.ids.len() < 2 || !s.selection.ids.contains(&id) {
                return Err("Quick Develop needs several selected photos".into());
            }
            if quick_view != Some(*view) {
                return Err("The Quick Develop view changed".into());
            }
            if quick_owner != Some(*owner) {
                return Err("The Quick Develop selection changed".into());
            }
            let row = QUICK_ROWS.iter().find(|row| row.control == *control).ok_or("Unknown Quick Develop control")?;
            let allowed = [-row.big, -row.small, row.small, row.big];
            if !delta.is_finite() || !allowed.iter().any(|step| (*step - *delta).abs() <= 1e-9) {
                return Err("Unknown Quick Develop step".into());
            }
            ("develop.quickAdjust", json!({"control": control, "delta": delta}))
        }
        Action::CameraLocalTone { photo, on } => {
            let id = active_photo(s, *photo)?;
            if s.source_info(id).local_tone.is_none() {
                return Err("This photo has no camera local tone mapping".into());
            }
            ("develop.merge", json!({"settings": {"profile": {"camera_local_tone": on}}, "label": "Camera Local Tone Mapping"}))
        }
        Action::Reload { photo } => {
            active_photo(s, *photo)?;
            ("photo.reload", json!({"ids": [photo.id]}))
        }
    })
}
