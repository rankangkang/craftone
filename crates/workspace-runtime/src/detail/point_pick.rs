//! Point-picker snapshots and registered-command adaptation.
use lightcraft_engine::Session;
use lightcraft_workspace_api::{
    PhotoRef,
    detail::point_pick::{Intent, Picker},
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// Read-only state of the armed point picker for one photo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointPick {
    pub photo: PhotoRef,
    pub library_generation: u64,
    pub revision: u64,
    pub picker: Option<Picker>,
    pub point_colors: usize,
}

/// Build the active photo's point-picker snapshot.
pub fn read(s: &Session, picker: Option<Picker>) -> Option<PointPick> {
    let id = s.active()?;
    s.catalog.photo(id)?;
    let d = s.develop_of(id)?;
    Some(PointPick {
        photo: PhotoRef { library: s.library_generation(), id: id.0 },
        library_generation: s.library_generation(),
        revision: s.catalog.revision,
        picker,
        point_colors: d.point_colors.len(),
    })
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<lightcraft_engine::catalog::PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The displayed photo has changed".into());
    }
    Ok(id)
}

/// Validate one point-pick intent and map it to its registered command.
pub fn commands(s: &Session, intent: &Intent) -> Result<Vec<Command>, String> {
    active_photo(s, intent.photo())?;
    let picker = intent.picker();
    match intent {
        Intent::Cancel { .. } => Ok(Vec::new()),
        Intent::Move { point, .. } => {
            if !point.finite() {
                return Err("The picker point is not finite".into());
            }
            Ok(Vec::new())
        }
        Intent::Confirm { point, .. } => {
            if !point.finite() {
                return Err("The picker point is not finite".into());
            }
            let params = match picker {
                Picker::WhiteBalance => ("develop.wbPick", json!({"x": point.x, "y": point.y})),
                Picker::MixerNeutral => ("develop.mixerNeutralPick", json!({"x": point.x, "y": point.y})),
                Picker::PointColor => ("pointColor.pick", json!({"x": point.x, "y": point.y})),
                Picker::NegativeBase => ("develop.negativePick", json!({"x": point.x, "y": point.y, "target": "base"})),
                Picker::NegativeGray => ("develop.negativePick", json!({"x": point.x, "y": point.y, "target": "gray"})),
            };
            Ok(vec![params])
        }
    }
}

/// The Point Color index returned by `pointColor.pick`.
pub fn point_color_index(value: &Value) -> usize {
    value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize
}

/// The exposure loss reported by `develop.mixerNeutralPick`.
pub fn mixer_darker(value: &Value) -> f64 {
    value.get("darker").and_then(Value::as_f64).unwrap_or(0.0)
}

/// Whether a Channel Mixer refusal means no spot can make the current mix neutral.
pub fn mixer_impossible(message: &str) -> bool {
    message.contains(lightcraft_engine::pipeline::colorops::MIXER_IMPOSSIBLE_ERROR)
}
