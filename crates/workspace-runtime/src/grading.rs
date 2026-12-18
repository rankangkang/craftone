//! Color Grading snapshots and registered-command adaptation.
use std::sync::Arc;

use lightcraft_engine::{Session, catalog::PhotoId, develop::DevelopSettings};
use lightcraft_workspace_api::{
    PhotoRef,
    grading::{Action, Grading, Mode, WheelState},
};
use serde_json::Value;

pub type Command = (&'static str, Value);

/// UI-owned grading choices that affect the displayed model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub mode: Mode,
    pub hidden: [bool; 3],
}

impl Default for State {
    fn default() -> Self {
        Self { mode: Mode::ThreeWay, hidden: [false; 3] }
    }
}

struct Snapshot {
    photo: PhotoRef,
    settings: Arc<DevelopSettings>,
    state: State,
    view: Arc<Grading>,
}

/// Bounded single-snapshot cache for the Color Grading section.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, photo: PhotoRef, state: State) -> Option<Arc<Grading>> {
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
pub fn read(s: &Session, photo: PhotoRef, state: State) -> Option<Grading> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    Some(build(photo, &settings, state))
}

fn build(photo: PhotoRef, d: &DevelopSettings, state: State) -> Grading {
    let wheels = [
        WheelState { hue: d.grading.shadows.hue as f32, sat: d.grading.shadows.sat as f32, hidden: state.hidden[0] },
        WheelState { hue: d.grading.midtones.hue as f32, sat: d.grading.midtones.sat as f32, hidden: state.hidden[1] },
        WheelState { hue: d.grading.highlights.hue as f32, sat: d.grading.highlights.sat as f32, hidden: state.hidden[2] },
    ];
    let ids: Vec<String> = if state.mode == Mode::ThreeWay {
        vec!["grading.shadows.lum".into(), "grading.midtones.lum".into(), "grading.highlights.lum".into()]
    } else if let Some(wheel) = state.mode.wheel() {
        ["hue", "sat", "lum"].iter().map(|part| format!("grading.{}.{part}", wheel.key())).collect()
    } else {
        Vec::new()
    };
    let mut scalars: Vec<_> = ids.iter().filter_map(|id| crate::edit::scalar(d, id, true)).collect();
    scalars.extend(["grading.blending", "grading.balance"].into_iter().filter_map(|id| crate::edit::scalar(d, id, true)));
    Grading { photo, mode: state.mode, wheels, scalars }
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

/// Map one grading action to its registered engine command, or a UI-only no-op.
pub fn command(s: &Session, action: &Action) -> Result<Option<Command>, String> {
    match action {
        Action::SetMode { photo, .. } | Action::BeginDrag { photo, .. } | Action::EndDrag { photo, .. } | Action::CancelDrag { photo, .. } => {
            active_photo(s, *photo)?;
            Ok(None)
        }
        Action::ToggleHidden { photo, .. } => {
            // Hiding a wheel changes only this photo's temporary preview state.
            active_photo(s, *photo)?;
            Ok(None)
        }
        Action::UpdateDrag { photo, wheel, hue, sat } => {
            active_photo(s, *photo)?;
            if !hue.is_finite() || !sat.is_finite() {
                return Err("The color grading gesture is invalid".into());
            }
            Ok(Some(crate::edit::grading(wheel.key(), *hue, *sat)))
        }
        Action::Reset { photo, wheel } => {
            active_photo(s, *photo)?;
            Ok(Some(crate::edit::grading(wheel.key(), 0.0, 0.0)))
        }
    }
}
