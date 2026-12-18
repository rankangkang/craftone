//! White Balance snapshots, effective-value presentation and registered-command adaptation.
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    develop::{DevelopSettings, KelvinScale, WbMode as EngineWbMode, controls},
};
use lightcraft_workspace_api::{
    PhotoRef,
    edit::Scalar,
    white_balance::{Action, TemperatureScale, WbMode, WhiteBalance},
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// UI-owned choices that affect the displayed White Balance model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub scale: TemperatureScale,
    pub picker: bool,
}

impl Default for State {
    fn default() -> Self {
        Self { scale: TemperatureScale::Lightroom, picker: false }
    }
}

/// Convert the API temperature scale into the engine's Kelvin track choice.
pub fn engine_scale(scale: TemperatureScale) -> KelvinScale {
    match scale {
        TemperatureScale::Lightroom => KelvinScale::Lightroom,
        TemperatureScale::Logarithmic => KelvinScale::Logarithmic,
        TemperatureScale::Mired => KelvinScale::Mired,
    }
}

/// Convert the configured engine scale into the API's read-only presentation choice.
pub fn api_scale(scale: KelvinScale) -> TemperatureScale {
    match scale {
        KelvinScale::Lightroom => TemperatureScale::Lightroom,
        KelvinScale::Logarithmic => TemperatureScale::Logarithmic,
        KelvinScale::Mired => TemperatureScale::Mired,
    }
}

fn mode(mode: EngineWbMode) -> WbMode {
    match mode {
        EngineWbMode::AsShot => WbMode::AsShot,
        EngineWbMode::Auto => WbMode::Auto,
        EngineWbMode::Daylight => WbMode::Daylight,
        EngineWbMode::Cloudy => WbMode::Cloudy,
        EngineWbMode::Shade => WbMode::Shade,
        EngineWbMode::Tungsten => WbMode::Tungsten,
        EngineWbMode::Fluorescent => WbMode::Fluorescent,
        EngineWbMode::Flash => WbMode::Flash,
        EngineWbMode::Custom => WbMode::Custom,
    }
}

struct Snapshot {
    photo: PhotoRef,
    settings: Arc<DevelopSettings>,
    revision: u64,
    raw: bool,
    relative: bool,
    effective: Option<(u64, u64)>,
    state: State,
    view: Arc<WhiteBalance>,
}

/// Bounded single-snapshot cache for the White Balance section.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, photo: PhotoRef, state: State) -> Option<Arc<WhiteBalance>> {
        let (_, settings, raw, relative, effective) = source(s, photo)?;
        let revision = s.catalog.revision;
        if let Some(old) = &self.snapshot
            && old.photo == photo
            && old.revision == revision
            && old.raw == raw
            && old.relative == relative
            && old.effective == effective
            && old.state == state
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let view = Arc::new(build(photo, &settings, raw, relative, effective, state));
        self.snapshot = Some(Snapshot { photo, settings, revision, raw, relative, effective, state, view: view.clone() });
        Some(view)
    }
}

/// Uncached read for adapters and tests that already hold a live session.
pub fn read(s: &Session, photo: PhotoRef, state: State) -> Option<WhiteBalance> {
    let (_, settings, raw, relative, effective) = source(s, photo)?;
    Some(build(photo, &settings, raw, relative, effective, state))
}

fn source(s: &Session, photo: PhotoRef) -> Option<(PhotoId, Arc<DevelopSettings>, bool, bool, Option<(u64, u64)>)> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    let raw = s.catalog.photo(id).is_some_and(|p| p.develops_raw() && !p.relative_wb());
    let relative = s.catalog.photo(id).is_some_and(|p| p.relative_wb());
    let effective = raw.then(|| {
        let (temp, tint) = lightcraft_engine::pipeline::local::effective_wb(&s.source_info(id), &settings);
        (temp.to_bits(), tint.to_bits())
    });
    Some((id, settings, raw, relative, effective))
}

fn build(photo: PhotoRef, d: &DevelopSettings, raw: bool, relative: bool, effective: Option<(u64, u64)>, state: State) -> WhiteBalance {
    let kelvin = engine_scale(state.scale);
    let (temp, tint) = if d.wb.mode == EngineWbMode::AsShot && relative {
        (6500.0, 0.0)
    } else if let Some((temp, tint)) = effective {
        (f64::from_bits(temp), f64::from_bits(tint))
    } else {
        (d.wb.temp, d.wb.tint)
    };
    let mut scalars = Vec::with_capacity(2);
    if raw {
        for (id, value) in [("wb.temp", temp), ("wb.tint", tint)] {
            if let Some(spec) = controls::find(id) {
                scalars.push(scalar(spec, value, kelvin));
            }
        }
    } else {
        scalars.push(scalar(&crate::edit::REL_TEMP, crate::edit::relative_temperature(temp), kelvin));
        scalars.push(scalar(&crate::edit::REL_TINT, tint.clamp(-100.0, 100.0), kelvin));
    }
    WhiteBalance { photo, raw, scale: state.scale, mode: mode(d.wb.mode), picker: state.picker, scalars }
}

fn scalar(spec: &'static lightcraft_engine::develop::ControlSpec, value: f64, kelvin: KelvinScale) -> Scalar {
    let parameter = crate::edit::parameter_on(spec, value, true, kelvin);
    Scalar {
        parameter,
        label: spec.label,
        id: None,
        spoken: None,
        shown: crate::edit::shown_value(spec, value),
        ramp: crate::edit::ramp(&spec.track),
    }
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

/// Map one White Balance action to a registered engine or UI command.
pub fn command(s: &Session, action: &Action) -> Result<Option<Command>, String> {
    Ok(match action {
        Action::SetMode { photo, mode } => {
            active_photo(s, *photo)?;
            if !WbMode::SELECTABLE.contains(mode) {
                return Err("Select a White Balance preset".into());
            }
            Some(("develop.wb", json!({"mode": mode.key()})))
        }
        Action::TogglePicker { photo, active } => {
            active_photo(s, *photo)?;
            (!active).then(|| ("tool.wbPicker", json!({})))
        }
    })
}
