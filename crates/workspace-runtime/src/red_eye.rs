//! Red Eye / Pet Eye snapshots and indexed develop-control adaptation.
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    develop::{DevelopSettings, controls},
};
use lightcraft_workspace_api::{
    PhotoRef,
    edit::{EditPhase, Slider},
    red_eye::{self, Action, Field, Owner, Selected},
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub pet_mode: bool,
    pub selected: usize,
}

struct Snapshot {
    photo: PhotoRef,
    revision: u64,
    active: Option<PhotoId>,
    settings: Arc<DevelopSettings>,
    state: State,
    view: Arc<red_eye::RedEye>,
}

/// Bounded single-snapshot cache for the Red Eye panel.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, photo: PhotoRef, state: State) -> Option<Arc<red_eye::RedEye>> {
        let id = crate::photos::resolve(s, photo).ok()?;
        let settings = s.develop_of(id)?;
        let revision = s.catalog.revision;
        let active = s.active();
        if let Some(old) = &self.snapshot
            && old.photo == photo
            && old.revision == revision
            && old.active == active
            && old.state == state
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let view = Arc::new(build(s, id, photo, revision, &settings, state)?);
        self.snapshot = Some(Snapshot { photo, revision, active, settings, state, view: view.clone() });
        Some(view)
    }
}

/// Uncached read for adapters and tests.
pub fn read(s: &Session, photo: PhotoRef, state: State) -> Option<red_eye::RedEye> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    build(s, id, photo, s.catalog.revision, &settings, state)
}

fn indexed_slider(s: &Session, id: PhotoId, index: usize, field: Field) -> Option<Slider> {
    let control = field.control(index);
    // `controls::find` resolves indexed ids (`redEye.0.pupilSize`) to the template spec.
    let spec = controls::find(&control)?;
    let value = s.develop_of(id).and_then(|d| controls::get(&d, &control)).unwrap_or(spec.default);
    let mut slider = crate::edit::slider(spec, value, true);
    slider.control = Some(control);
    Some(slider)
}

fn build(s: &Session, id: PhotoId, photo: PhotoRef, revision: u64, d: &DevelopSettings, state: State) -> Option<red_eye::RedEye> {
    s.catalog.photo(id)?;
    let count = d.red_eye.len();
    let selected = if count == 0 {
        None
    } else {
        let index = state.selected.min(count - 1);
        let eye = d.red_eye[index];
        Some(Selected {
            owner: Owner {
                photo,
                index,
                count,
                geometry: [eye.center.x.to_bits(), eye.center.y.to_bits(), eye.rx.to_bits(), eye.ry.to_bits()],
                pet: eye.pet,
            },
            catchlight: eye.catchlight.is_some(),
            pupil: indexed_slider(s, id, index, Field::PupilSize)?,
            darken: indexed_slider(s, id, index, Field::Darken)?,
        })
    };
    Some(red_eye::RedEye { photo, revision, active: s.active() == Some(id), pet_mode: state.pet_mode, count, selected })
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

fn owner_current(d: &DevelopSettings, owner: Owner) -> bool {
    d.red_eye.get(owner.index).is_some_and(|eye| {
        d.red_eye.len() == owner.count
            && eye.pet == owner.pet
            && [eye.center.x.to_bits(), eye.center.y.to_bits(), eye.rx.to_bits(), eye.ry.to_bits()] == owner.geometry
    })
}

fn edit_commands(s: &Session, edit: &red_eye::Edit) -> Result<Vec<Command>, String> {
    let id = active_photo(s, edit.owner.photo)?;
    let d = s.develop_of(id).ok_or("The editing target has changed")?;
    match edit.phase {
        EditPhase::End => {
            live_interaction(s, id, edit.interaction)?;
            return Ok(vec![("develop.endInteraction", json!({}))]);
        }
        EditPhase::Cancel => {
            live_interaction(s, id, edit.interaction)?;
            return Ok(vec![("develop.cancelInteraction", json!({}))]);
        }
        _ => {}
    }
    if !owner_current(&d, edit.owner) || !edit.value.is_finite() {
        return Err("The editing target has changed".into());
    }
    let control = edit.field.control(edit.owner.index);
    let spec = controls::find(&control).ok_or("The editing target has changed")?;
    let label = spec.label;
    let value = spec.clamp(edit.value);
    let set = ("develop.set", json!({"control": control, "value": value}));
    match edit.phase {
        EditPhase::Begin => Ok(vec![("develop.beginInteraction", json!({"label": label}))]),
        EditPhase::Set => Ok(vec![("develop.beginInteraction", json!({"label": label})), set, ("develop.endInteraction", json!({}))]),
        EditPhase::Direct => Ok(vec![set]),
        EditPhase::Live | EditPhase::Commit => {
            live_interaction(s, id, edit.interaction)?;
            if edit.phase == EditPhase::Commit { Ok(vec![set, ("develop.endInteraction", json!({}))]) } else { Ok(vec![set]) }
        }
        EditPhase::End | EditPhase::Cancel => Err("The editing target has changed".into()),
    }
}

/// Map one typed Red Eye action to its registered commands. Indexed controls are sent to
/// `develop.set` while the UI keeps its unindexed aliases.
pub fn commands(s: &Session, action: &Action) -> Result<Vec<Command>, String> {
    match action {
        Action::SetPet { photo, .. } => {
            active_photo(s, *photo)?;
            Ok(Vec::new())
        }
        Action::Edit(edit) => edit_commands(s, edit),
        Action::SetCatchlight { photo, index, pet, on } => {
            let id = active_photo(s, *photo)?;
            let eye = s.develop_of(id).and_then(|d| d.red_eye.get(*index).copied()).ok_or("The editing target has changed")?;
            if !eye.pet || eye.pet != *pet {
                return Err("The editing target has changed".into());
            }
            Ok(vec![("redeye.catchlight", json!({"index": index, "on": on}))])
        }
        Action::Delete { photo, index } => {
            let id = active_photo(s, *photo)?;
            if s.develop_of(id).is_none_or(|d| *index >= d.red_eye.len()) {
                return Err("The editing target has changed".into());
            }
            Ok(vec![("redeye.delete", json!({"index": index}))])
        }
        Action::DeleteAll { photo } => {
            let id = active_photo(s, *photo)?;
            let count = s.develop_of(id).map_or(0, |d| d.red_eye.len());
            Ok((0..count).rev().map(|index| ("redeye.delete", json!({"index": index}))).collect())
        }
    }
}
