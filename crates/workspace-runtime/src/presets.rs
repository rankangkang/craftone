//! Preset panel models, caches and registered-command validation.
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    develop::{DevelopSettings, Preset},
};
use lightcraft_workspace_api::presets::{Applied, Operation, PresetEntry, PresetGroup, PresetPanel, Request, Scope, grouped};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// The panel snapshot for the current library and preset-list generation.
#[derive(Default)]
pub struct Cache(Option<Arc<PresetPanel>>);

impl Cache {
    pub fn read(&mut self, s: &Session) -> Arc<PresetPanel> {
        let library = s.library_generation();
        let generation = s.presets.generation();
        if let Some(panel) = &self.0
            && panel.library == library
            && panel.generation == generation
        {
            return panel.clone();
        }
        let entries: Vec<PresetEntry> = s
            .presets
            .iter()
            .map(|preset| PresetEntry {
                id: preset.id.clone(),
                name: preset.name.clone(),
                group: preset.group.clone(),
                builtin: preset.builtin,
                favorite: preset.favorite,
            })
            .collect();
        let created: Vec<String> = s.presets.created_groups().iter().cloned().collect();
        let favorites: Vec<String> = s.presets.favorite_groups().iter().cloned().collect();
        let groups: Vec<PresetGroup> = grouped(&entries, &created, &favorites);
        let panel = Arc::new(PresetPanel { library, generation, entries: entries.into(), groups: groups.into() });
        self.0 = Some(panel.clone());
        panel
    }
}

/// What the current selection and undo history look like to one Presets panel pass.
pub fn scope(s: &Session) -> Scope {
    let selected: Vec<u64> = s.selection.ids.iter().map(|id| id.0).collect();
    Scope::new(s.library_generation(), s.active().map(|id| id.0), &selected, s.commits())
}

fn same_scope(s: &Session, expected: &Scope) -> Result<(), String> {
    if s.library_generation() != expected.library {
        return Err("The library changed before the preset action".into());
    }
    if scope(s) != *expected {
        return Err("The photo selection changed before the preset action".into());
    }
    Ok(())
}

fn check_stamp(s: &Session, request: &Request) -> Result<(), String> {
    if s.library_generation() != request.library {
        return Err("The library changed before the preset action".into());
    }
    if s.presets.generation() != request.generation {
        return Err("The presets changed before the action".into());
    }
    Ok(())
}

fn preset<'a>(s: &'a Session, id: &str) -> Result<&'a Preset, String> {
    s.presets.iter().find(|preset| preset.id == id).ok_or_else(|| format!("unknown preset `{id}`"))
}

fn user_preset<'a>(s: &'a Session, id: &str, command: &str) -> Result<&'a Preset, String> {
    let preset = preset(s, id)?;
    if preset.builtin {
        let message = if command == "preset.delete" { "built-in presets can't be deleted" } else { "built-in presets can't be changed" };
        return Err(message.into());
    }
    Ok(preset)
}

fn group_exists(s: &Session, name: &str) -> bool {
    s.presets.created_groups().contains(name) || s.presets.iter().any(|preset| preset.group == name)
}

fn group_ids(s: &Session, name: &str) -> Vec<String> {
    s.presets.iter().filter(|preset| preset.group == name).map(|preset| preset.id.clone()).collect()
}

fn check_amount(amount: f64) -> Result<f64, String> {
    if amount.is_finite() { Ok(amount.clamp(0.0, 200.0)) } else { Err("The preset amount must be a number".into()) }
}

fn check_amount_undo(s: &Session, id: &str) -> Result<(), String> {
    let preset = preset(s, id)?;
    let owns = s.interaction.is_none() && s.redo.is_empty() && s.undo.last().is_some_and(|entry| entry.label == format!("Preset: {}", preset.name));
    if owns { Ok(()) } else { Err("Another edit owns the undo step; apply the preset again".into()) }
}

/// Map one validated panel request to the registered command it runs.
pub fn command(s: &Session, request: &Request) -> Result<Command, String> {
    check_stamp(s, request)?;
    match &request.operation {
        Operation::Apply { id, amount } => {
            same_scope(s, &request.scope)?;
            preset(s, id)?;
            let amount = check_amount(*amount)?;
            Ok(("preset.apply", json!({"id": id, "amount": amount})))
        }
        Operation::Amount { id, amount } => {
            same_scope(s, &request.scope)?;
            check_amount_undo(s, id)?;
            let amount = check_amount(*amount)?;
            Ok(("preset.apply", json!({"id": id, "amount": amount})))
        }
        Operation::Favorite { id, favorite } => {
            preset(s, id)?;
            Ok(("preset.favorite", json!({"id": id, "favorite": favorite})))
        }
        Operation::Update { id } => {
            if s.active().is_none() {
                return Err("no active photo".into());
            }
            if request.scope.active != s.active().map(|photo| photo.0) {
                return Err("The active photo changed before the preset action".into());
            }
            user_preset(s, id, "preset.update")?;
            Ok(("preset.update", json!({"id": id})))
        }
        Operation::Rename { id, name } => {
            user_preset(s, id, "preset.rename")?;
            if name.trim().is_empty() {
                return Err("missing name".into());
            }
            Ok(("preset.rename", json!({"id": id, "name": name})))
        }
        Operation::Move { id, group } => {
            user_preset(s, id, "preset.move")?;
            if group.trim().is_empty() {
                return Err("missing group".into());
            }
            Ok(("preset.move", json!({"id": id, "group": group})))
        }
        Operation::Delete { id } => {
            user_preset(s, id, "preset.delete")?;
            Ok(("preset.delete", json!({"id": id})))
        }
        Operation::CreateGroup { name } => {
            if name.trim().is_empty() {
                return Err("missing name".into());
            }
            if group_exists(s, name) {
                return Err(format!("there is already a group named “{name}”"));
            }
            Ok(("preset.createGroup", json!({"name": name})))
        }
        Operation::RenameGroup { name, to } => {
            if !group_exists(s, name) {
                return Err(format!("unknown group “{name}”"));
            }
            if s.presets.iter().any(|preset| preset.group == *name && preset.builtin) {
                return Err("a group holding built-in presets can't be renamed".into());
            }
            if name != to && group_exists(s, to) {
                return Err(format!("there is already a group named “{to}”"));
            }
            if to.trim().is_empty() {
                return Err("missing to".into());
            }
            Ok(("preset.renameGroup", json!({"name": name, "to": to})))
        }
        Operation::FavoriteGroup { name, favorite } => {
            if !group_exists(s, name) {
                return Err(format!("unknown group “{name}”"));
            }
            Ok(("preset.favoriteGroup", json!({"name": name, "favorite": favorite})))
        }
        Operation::DeleteGroup { name, expect } => {
            if !group_exists(s, name) {
                return Err(format!("unknown group “{name}”"));
            }
            if s.presets.iter().any(|preset| preset.group == *name && preset.builtin) {
                return Err("a group holding built-in presets can't be deleted".into());
            }
            let mut params = json!({"name": name});
            if let Some(expect) = expect {
                let mut expected = expect.clone();
                expected.sort_unstable();
                let mut now = group_ids(s, name);
                now.sort_unstable();
                if expected != now {
                    return Err("the group's presets changed since you were asked".into());
                }
                params["expect"] = json!(expect);
            }
            Ok(("preset.deleteGroup", params))
        }
        Operation::Import => Ok(("file.importPresets", json!({}))),
        Operation::ExportUsers => Ok(("file.exportPresets", json!({}))),
        Operation::ExportGroup { group } => Ok(("file.exportPresets", json!({"group": group}))),
    }
}

/// The two commands that replace the preset apply undo step with a new amount.
pub fn amount_commands(s: &Session, request: &Request) -> Result<Vec<Command>, String> {
    let apply = command(s, request)?;
    match request.operation {
        Operation::Amount { .. } => Ok(vec![("edit.undo", json!({})), apply]),
        _ => Err("preset amount requests must use Operation::Amount".into()),
    }
}

/// The last preset applied to the current selection, together with the exact selection and
/// commit generation whose undo step it owns.
#[derive(Clone, Debug, PartialEq)]
pub struct AppliedPreset {
    pub id: String,
    pub amount: f64,
    library: u64,
    selected: Vec<PhotoId>,
    active: Option<PhotoId>,
    commits: u64,
}

impl AppliedPreset {
    pub fn new(session: &Session, id: String, amount: f64) -> Self {
        Self {
            id,
            amount,
            library: session.library_generation(),
            selected: session.selection.ids.clone(),
            active: session.active(),
            commits: session.commits(),
        }
    }

    pub fn applied(&self) -> Applied {
        Applied { id: self.id.clone(), amount: self.amount }
    }

    pub fn is_current(&self, session: &Session) -> bool {
        self.library == session.library_generation()
            && self.selected == session.selection.ids
            && self.active == session.active()
            && !self.is_stale(session)
    }

    /// A later edit, undo or redo (on any photo) owns the undo step: the slider may never replace it.
    pub fn is_stale(&self, session: &Session) -> bool {
        !(self.library == session.library_generation()
            && self.commits == session.commits()
            && session.interaction.is_none()
            && session.redo.is_empty()
            && session
                .undo
                .last()
                .is_some_and(|entry| session.presets.iter().any(|preset| preset.id == self.id && entry.label == format!("Preset: {}", preset.name))))
    }
}

/// The preview settings for a preset on `active`, without committing anything.
pub fn preview(session: &mut Session, active: Option<PhotoId>, id: &str, amount: f64) -> Option<DevelopSettings> {
    let preset = session.presets.iter().find(|preset| preset.id == id)?.clone();
    session.preset_applied(active?, &preset, amount)
}
