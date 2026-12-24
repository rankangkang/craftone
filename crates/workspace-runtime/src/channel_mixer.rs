//! Channel Mixer snapshots and registered-command adaptation.
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    develop::{DevelopSettings, controls},
};
use lightcraft_workspace_api::{
    PhotoRef,
    channel_mixer::{Action, ChannelMixer, Output},
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// UI-owned Channel Mixer state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub picker: bool,
}

struct Snapshot {
    photo: PhotoRef,
    settings: Arc<DevelopSettings>,
    state: State,
    view: Arc<ChannelMixer>,
}

/// Bounded single-snapshot cache for the Channel Mixer.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, photo: PhotoRef, state: State) -> Option<Arc<ChannelMixer>> {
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
pub fn read(s: &Session, photo: PhotoRef, state: State) -> Option<ChannelMixer> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    Some(build(photo, &settings, state))
}

fn build(photo: PhotoRef, d: &DevelopSettings, state: State) -> ChannelMixer {
    let mut scalars = Vec::with_capacity(Output::ALL.len() * Output::ALL.len());
    for output in Output::ALL {
        for input in Output::ALL {
            let id = format!("channelMixer.{}.{}", output.key(), input.key());
            let Some(spec) = controls::find(&id) else { continue };
            let value = controls::get(d, &id).unwrap_or(spec.default);
            let parameter = crate::edit::parameter(spec, value, true);
            scalars.push(lightcraft_workspace_api::edit::Scalar {
                parameter,
                label: input.name(),
                id: None,
                spoken: Some(spec.label),
                shown: crate::edit::shown_value(spec, value),
                ramp: crate::edit::ramp(&spec.track),
            });
        }
    }
    ChannelMixer { photo, picker: state.picker, scalars }
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

/// Map one Channel Mixer action to a registered engine or UI command.
pub fn command(s: &Session, action: &Action) -> Result<Option<Command>, String> {
    Ok(match action {
        Action::TogglePicker { photo, active } => {
            active_photo(s, *photo)?;
            (!active).then(|| ("tool.mixerPicker", json!({})))
        }
        Action::SwapRedBlue { photo } => {
            active_photo(s, *photo)?;
            Some(("develop.mixerSwapRB", json!({})))
        }
    })
}
