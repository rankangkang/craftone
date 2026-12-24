//! Remove-tool snapshots and registered-command adaptation.
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    develop::{DevelopSettings, SpotMode as EngineSpotMode},
};
use lightcraft_workspace_api::{
    PhotoRef,
    edit::{EditPhase, Slider, SpotField},
    remove::{
        self, Action, FEATHER_SPEC, OPACITY_SPEC, SIZE_SPEC, SelectedSpot, SpotEdit, SpotMode, THRESHOLD_SPEC, field_key, field_label, field_spec,
        to_display, to_stored,
    },
    tool_overlay,
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// Host-owned UI state that participates in the Remove snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub mode: remove::Mode,
    /// Stored brush values: size as a long-edge fraction, feather and opacity in 0..=100.
    pub brush: [f64; 3],
    pub visualize_spots: bool,
    pub threshold: f64,
    pub tool_overlay: tool_overlay::Mode,
    pub mask_pins: bool,
}

struct Snapshot {
    photo: PhotoRef,
    revision: u64,
    active: Option<PhotoId>,
    active_spot: Option<usize>,
    settings: Arc<DevelopSettings>,
    state: State,
    view: Arc<remove::Remove>,
}

/// Bounded single-snapshot cache for the Remove panel.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, photo: PhotoRef, state: State) -> Option<Arc<remove::Remove>> {
        let id = crate::photos::resolve(s, photo).ok()?;
        let settings = s.develop_of(id)?;
        let revision = s.catalog.revision;
        let active = s.active();
        let active_spot = (active == Some(id)).then_some(s.active_spot).flatten();
        if let Some(old) = &self.snapshot
            && old.photo == photo
            && old.revision == revision
            && old.active == active
            && old.active_spot == active_spot
            && old.state == state
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let view = Arc::new(build(s, id, photo, revision, &settings, &state, active_spot)?);
        self.snapshot = Some(Snapshot { photo, revision, active, active_spot, settings, state, view: view.clone() });
        Some(view)
    }
}

/// Uncached read for adapters and tests.
pub fn read(s: &Session, photo: PhotoRef, state: State) -> Option<remove::Remove> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    let active_spot = (s.active() == Some(id)).then_some(s.active_spot).flatten();
    build(s, id, photo, s.catalog.revision, &settings, &state, active_spot)
}

const fn spot_mode(mode: EngineSpotMode) -> SpotMode {
    match mode {
        EngineSpotMode::Remove => SpotMode::Remove,
        EngineSpotMode::Heal => SpotMode::Heal,
        EngineSpotMode::Clone => SpotMode::Clone,
        EngineSpotMode::Fill => SpotMode::ContentAware,
    }
}

fn slider(spec: lightcraft_workspace_api::edit::SliderSpec, value: f64, enabled: bool) -> Slider {
    spec.slider(value, enabled)
}

fn build(
    s: &Session,
    id: PhotoId,
    photo: PhotoRef,
    revision: u64,
    d: &DevelopSettings,
    state: &State,
    active_spot: Option<usize>,
) -> Option<remove::Remove> {
    s.catalog.photo(id)?;
    let selected_index = active_spot.filter(|index| *index < d.spots.len());
    let selected = selected_index.map(|index| {
        let spot = &d.spots[index];
        SelectedSpot { index, count: d.spots.len(), mode: spot_mode(spot.mode), size: spot.size, feather: spot.feather, opacity: spot.opacity }
    });
    let (size, feather, opacity) =
        selected.as_ref().map_or((state.brush[0], state.brush[1], state.brush[2]), |spot| (spot.size, spot.feather, spot.opacity));
    Some(remove::Remove {
        photo,
        revision,
        active: s.active() == Some(id),
        mode: state.mode,
        spots: d.spots.len(),
        selected,
        size: slider(SIZE_SPEC, to_display(SpotField::Size, size), true),
        feather: slider(FEATHER_SPEC, feather, true),
        opacity: slider(OPACITY_SPEC, opacity, true),
        visualize_spots: state.visualize_spots,
        threshold: slider(THRESHOLD_SPEC, state.threshold, state.visualize_spots),
        overlay: tool_overlay::Options { owner: Some(photo), masking: false, mask_pins: state.mask_pins, mode: state.tool_overlay },
    })
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

fn live_interaction(s: &Session, id: PhotoId, interaction: Option<u64>) -> Result<(), String> {
    let serial = interaction.ok_or("The editing target has changed")?;
    if s.interaction_serial() != Some(serial) || s.interaction.as_ref().is_none_or(|interaction| interaction.photo != id) {
        return Err("The editing target has changed".into());
    }
    Ok(())
}

fn edit_commands(s: &Session, edit: &SpotEdit) -> Result<Vec<Command>, String> {
    let id = active_photo(s, edit.photo)?;
    let label = field_label(edit.field);
    let spec = field_spec(edit.field);
    let key = field_key(edit.field);
    let display = spec.clamp(edit.value);
    let stored = to_stored(edit.field, display);
    let update = ("spot.update", json!({ (key): stored }));
    let spot_selected = s.active_spot == Some(edit.spot) && s.develop_of(id).is_some_and(|d| d.spots.get(edit.spot).is_some());
    match edit.phase {
        EditPhase::Begin => {
            if !edit.value.is_finite() || !spot_selected {
                return Err("Select a spot".into());
            }
            Ok(vec![("develop.beginInteraction", json!({"label": label}))])
        }
        EditPhase::Set => {
            if !edit.value.is_finite() || !spot_selected {
                return Err("Select a spot".into());
            }
            Ok(vec![("develop.beginInteraction", json!({"label": label})), update, ("develop.endInteraction", json!({}))])
        }
        EditPhase::Direct => {
            if !edit.value.is_finite() || !spot_selected {
                return Err("Select a spot".into());
            }
            Ok(vec![update])
        }
        EditPhase::Live | EditPhase::Commit => {
            if !edit.value.is_finite() || !spot_selected {
                return Err("Select a spot".into());
            }
            live_interaction(s, id, edit.interaction)?;
            if edit.phase == EditPhase::Commit { Ok(vec![update, ("develop.endInteraction", json!({}))]) } else { Ok(vec![update]) }
        }
        EditPhase::End => {
            live_interaction(s, id, edit.interaction)?;
            Ok(vec![("develop.endInteraction", json!({}))])
        }
        EditPhase::Cancel => {
            live_interaction(s, id, edit.interaction)?;
            Ok(vec![("develop.cancelInteraction", json!({}))])
        }
    }
}

/// Map one typed Remove action to its registered commands. UI-only preferences return no commands
/// after their active photo has been validated.
pub fn commands(s: &Session, action: &Action) -> Result<Vec<Command>, String> {
    match action {
        Action::SetMode { photo, .. }
        | Action::SetBrush { photo, .. }
        | Action::SetVisualizeSpots { photo, .. }
        | Action::SetThreshold { photo, .. } => {
            active_photo(s, *photo)?;
            Ok(Vec::new())
        }
        Action::FindDust { photo } => {
            active_photo(s, *photo)?;
            Ok(vec![("spot.findDust", json!({}))])
        }
        Action::Edit(edit) => edit_commands(s, edit),
        Action::RefreshSource { photo, index } | Action::DeleteSpot { photo, index } => {
            let id = active_photo(s, *photo)?;
            if s.active_spot != Some(*index) || s.develop_of(id).is_none_or(|d| d.spots.get(*index).is_none()) {
                return Err("Select a spot".into());
            }
            let command = if matches!(action, Action::RefreshSource { .. }) { "spot.refreshSource" } else { "spot.delete" };
            Ok(vec![(command, json!({}))])
        }
        Action::DeleteAll { photo } => {
            let id = active_photo(s, *photo)?;
            let count = s.develop_of(id).map_or(0, |d| d.spots.len());
            Ok((0..count).rev().map(|index| ("spot.delete", json!({"index": index}))).collect())
        }
        Action::ToolOverlay(action) => super::tool_overlay::commands(s, action),
    }
}
