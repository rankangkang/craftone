//! Light, HDR and SDR Rendition snapshots and UI state validation.
use std::sync::Arc;

use lightcraft_engine::{Session, catalog::PhotoId, develop::DevelopSettings};
use lightcraft_workspace_api::{
    PhotoRef,
    light::{Action, Light},
};
use serde_json::Value;

pub type Command = (&'static str, Value);

const LIGHT: [&str; 6] = ["light.exposure", "light.contrast", "light.highlights", "light.shadows", "light.whites", "light.blacks"];

const SDR: [&str; 6] = ["hdr.sdrBrightness", "hdr.sdrContrast", "hdr.sdrHighlights", "hdr.sdrShadows", "hdr.sdrWhites", "hdr.sdrClarity"];

/// UI-owned Light section state that changes the displayed rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub hdr_visualize: bool,
    pub sdr_open: bool,
}

struct Snapshot {
    photo: PhotoRef,
    settings: Arc<DevelopSettings>,
    state: State,
    view: Arc<Light>,
}

/// Bounded single-snapshot cache for the Light section.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, photo: PhotoRef, state: State) -> Option<Arc<Light>> {
        let id = crate::photos::resolve(s, photo).ok()?;
        let settings = s.develop_of(id)?;
        if let Some(old) = &self.snapshot
            && old.photo == photo
            && old.state == state
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let view = Arc::new(build(photo, &settings, state));
        self.snapshot = Some(Snapshot { photo, settings, state, view: view.clone() });
        Some(view)
    }
}

/// Uncached read for adapters and tests that already hold a live session.
pub fn read(s: &Session, photo: PhotoRef, state: State) -> Option<Light> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    Some(build(photo, &settings, state))
}

fn build(photo: PhotoRef, d: &DevelopSettings, state: State) -> Light {
    let mut rows = Vec::with_capacity(1 + LIGHT.len() + SDR.len());
    rows.extend(crate::edit::scalar(d, "hdr.maxEv", true));
    rows.extend(LIGHT.iter().filter_map(|id| crate::edit::scalar(d, id, true)));
    if d.hdr.enabled && state.sdr_open {
        rows.extend(SDR.iter().filter_map(|id| crate::edit::scalar(d, id, true)));
    }
    Light { photo, hdr: d.hdr.enabled, hdr_visualize: state.hdr_visualize, sdr_open: state.sdr_open && d.hdr.enabled, rows }
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

/// Validate UI-only Light section actions and return no engine command.
pub fn command(s: &Session, action: &Action) -> Result<Option<Command>, String> {
    match action {
        Action::SetHdrVisualize { photo, .. } => {
            active_photo(s, *photo)?;
            Ok(None)
        }
        Action::ToggleSdr { photo } => {
            let id = active_photo(s, *photo)?;
            if s.develop_of(id).is_none_or(|d| !d.hdr.enabled) {
                return Err("HDR settings are not shown".into());
            }
            Ok(None)
        }
    }
}
