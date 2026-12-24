//! Mask effect preset snapshots and registered-command adaptation.
use std::{cell::RefCell, collections::BTreeMap, sync::Arc};

use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    cmd::mask_effects::{self as fx, EFFECT_FIELDS, MaskEffect},
    develop::{DevelopSettings, Mask},
};
use lightcraft_workspace_api::PhotoRef;
use lightcraft_workspace_api::mask_effects as model;
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// Host affordances that affect the model and the enabled state of menu actions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub can_import: bool,
    pub can_export: bool,
}

/// The settings a hover preview puts on the photo for one effect.
pub struct HoverPreviewSettings {
    pub name: String,
    pub display_name: String,
    pub settings: DevelopSettings,
}

struct MenuSnapshot {
    photo: PhotoRef,
    mask: u32,
    active: Option<PhotoId>,
    active_mask: Option<u32>,
    revision: u64,
    settings: Arc<DevelopSettings>,
    effects: Vec<MaskEffect>,
    tool_effects: BTreeMap<String, String>,
    selection_count: usize,
    caps: Capabilities,
    view: Arc<model::EffectMenuModel>,
}

struct SaveSnapshot {
    library: u64,
    active: Option<PhotoId>,
    active_mask: Option<u32>,
    revision: u64,
    settings: Option<Arc<DevelopSettings>>,
    effects: Vec<MaskEffect>,
    view: Arc<model::SaveEffectModel>,
}

struct ManageSnapshot {
    library: u64,
    active: Option<PhotoId>,
    active_mask: Option<u32>,
    revision: u64,
    settings: Option<Arc<DevelopSettings>>,
    effects: Vec<MaskEffect>,
    export_enabled: bool,
    view: Arc<model::ManageEffectsModel>,
}

/// Bounded single-snapshot caches for the Effect menu, New Effect Preset dialog and manager.
///
/// The session's preset vector and tool-effect map can be edited directly by tests and restored
/// from preferences, so both are compared by value alongside the settings `Arc` identity.
#[derive(Default)]
pub struct Cache {
    menu: RefCell<Option<MenuSnapshot>>,
    save: RefCell<Option<SaveSnapshot>>,
    manage: RefCell<Option<ManageSnapshot>>,
}

fn same_settings(left: &Option<Arc<DevelopSettings>>, right: &Option<Arc<DevelopSettings>>) -> bool {
    match (left, right) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

impl Cache {
    /// The selected mask's Effect menu snapshot.
    pub fn read_menu(&self, s: &Session, photo: PhotoRef, mask: u32, caps: Capabilities) -> Option<Arc<model::EffectMenuModel>> {
        let id = crate::photos::resolve(s, photo).ok()?;
        if s.active() != Some(id) || s.active_mask != Some(mask) {
            return None;
        }
        let settings = s.develop_of(id)?;
        if !settings.masks.iter().any(|candidate| candidate.id == mask) {
            return None;
        }
        let revision = s.catalog.revision;
        let mut slot = self.menu.borrow_mut();
        if let Some(old) = slot.as_ref()
            && old.photo == photo
            && old.mask == mask
            && old.active == Some(id)
            && old.active_mask == Some(mask)
            && old.revision == revision
            && Arc::ptr_eq(&old.settings, &settings)
            && old.effects == s.mask_effects
            && old.tool_effects == s.mask_tool_effects
            && old.selection_count == s.selection.ids.len()
            && old.caps == caps
        {
            return Some(old.view.clone());
        }
        let view = Arc::new(build_menu(s, photo, mask, &settings, caps));
        *slot = Some(MenuSnapshot {
            photo,
            mask,
            active: Some(id),
            active_mask: Some(mask),
            revision,
            settings,
            effects: s.mask_effects.clone(),
            tool_effects: s.mask_tool_effects.clone(),
            selection_count: s.selection.ids.len(),
            caps,
            view: view.clone(),
        });
        Some(view)
    }

    /// The New Effect Preset dialog snapshot; always available, even after the selected mask vanishes.
    pub fn read_save(&self, s: &Session) -> Arc<model::SaveEffectModel> {
        let active = s.active();
        let settings = active.and_then(|id| s.develop_of(id));
        let active_mask: Option<u32> =
            settings.as_ref().and_then(|settings| s.active_mask.filter(|mask| settings.masks.iter().any(|candidate| candidate.id == *mask)));
        let revision = s.catalog.revision;
        let mut slot = self.save.borrow_mut();
        if let Some(old) = slot.as_ref()
            && old.library == s.library_generation()
            && old.active == active
            && old.active_mask == active_mask
            && old.revision == revision
            && same_settings(&old.settings, &settings)
            && old.effects == s.mask_effects
        {
            return old.view.clone();
        }
        let view = Arc::new(build_save(s, active, settings.as_ref(), active_mask));
        *slot = Some(SaveSnapshot {
            library: s.library_generation(),
            active,
            active_mask,
            revision,
            settings,
            effects: s.mask_effects.clone(),
            view: view.clone(),
        });
        view
    }

    /// The Manage Effect Presets window snapshot.
    pub fn read_manage(&self, s: &Session, export_enabled: bool) -> Arc<model::ManageEffectsModel> {
        let active = s.active();
        let settings = active.and_then(|id| s.develop_of(id));
        let active_mask: Option<u32> =
            settings.as_ref().and_then(|settings| s.active_mask.filter(|mask| settings.masks.iter().any(|candidate| candidate.id == *mask)));
        let revision = s.catalog.revision;
        let mut slot = self.manage.borrow_mut();
        if let Some(old) = slot.as_ref()
            && old.library == s.library_generation()
            && old.active == active
            && old.active_mask == active_mask
            && old.revision == revision
            && same_settings(&old.settings, &settings)
            && old.effects == s.mask_effects
            && old.export_enabled == export_enabled
        {
            return old.view.clone();
        }
        let view = Arc::new(build_manage(s, active, settings.as_ref(), active_mask, export_enabled));
        *slot = Some(ManageSnapshot {
            library: s.library_generation(),
            active,
            active_mask,
            revision,
            settings,
            effects: s.mask_effects.clone(),
            export_enabled,
            view: view.clone(),
        });
        view
    }
}

/// Uncached Effect menu snapshot for callers that hold the live session.
pub fn read_menu(s: &Session, photo: PhotoRef, mask: u32, caps: Capabilities) -> Option<model::EffectMenuModel> {
    let id = crate::photos::resolve(s, photo).ok()?;
    if s.active() != Some(id) || s.active_mask != Some(mask) {
        return None;
    }
    let settings = s.develop_of(id)?;
    if !settings.masks.iter().any(|candidate| candidate.id == mask) {
        return None;
    }
    Some(build_menu(s, photo, mask, &settings, caps))
}

/// Uncached New Effect Preset snapshot.
pub fn read_save(s: &Session) -> model::SaveEffectModel {
    let active = s.active();
    let settings = active.and_then(|id| s.develop_of(id));
    let active_mask: Option<u32> =
        settings.as_ref().and_then(|settings| s.active_mask.filter(|mask| settings.masks.iter().any(|candidate| candidate.id == *mask)));
    build_save(s, active, settings.as_ref(), active_mask)
}

/// Uncached Manage Effect Presets snapshot.
pub fn read_manage(s: &Session, export_enabled: bool) -> model::ManageEffectsModel {
    let active = s.active();
    let settings = active.and_then(|id| s.develop_of(id));
    let active_mask: Option<u32> =
        settings.as_ref().and_then(|settings| s.active_mask.filter(|mask| settings.masks.iter().any(|candidate| candidate.id == *mask)));
    build_manage(s, active, settings.as_ref(), active_mask, export_enabled)
}

/// The raw summary parts of one preset, formatted but not yet localised.
pub fn summary_parts(effect: &MaskEffect) -> Vec<model::EffectSummaryPart> {
    let fields = effect.field_list();
    let mut parts: Vec<model::EffectSummaryPart> = fx::changed_fields(&effect.adjust)
        .iter()
        .filter(|key| fields.contains(&key.as_str()) && key.as_str() != "color_hue")
        .map(|key| {
            let value = fx::get(&effect.adjust, key);
            let label = model::field_label(key);
            let value = match key.as_str() {
                "curves" => String::new(),
                key if key == "exposure" || key.starts_with("zone_") => format!("{value:+.2}"),
                "color_sat" => format!("{:.0}°/{:.0}", effect.adjust.color_hue, value),
                _ => format!("{value:+.0}"),
            };
            model::EffectSummaryPart { label, value }
        })
        .collect();
    if effect.with_amount {
        parts.push(model::EffectSummaryPart { label: "Amount", value: format!("{:.0}", effect.adjust.amount) });
    }
    if parts.is_empty() {
        parts.push(model::EffectSummaryPart { label: "No change", value: String::new() });
    }
    parts
}

fn entry(effect: &MaskEffect) -> model::EffectEntry {
    let parts = summary_parts(effect);
    model::EffectEntry {
        name: effect.name.clone(),
        display_name: model::display_name(&effect.name),
        group: effect.group.clone(),
        favorite: effect.favorite,
        summary: model::format_summary(&parts, |label| label.to_owned()),
        summary_parts: parts,
        extra_unmapped: effect.extra.keys().cloned().collect(),
    }
}

fn groups(effects: &[MaskEffect]) -> Vec<model::EffectGroup> {
    fx::menu_order(effects)
        .into_iter()
        .map(|(name, indices)| model::EffectGroup { name, entries: indices.iter().filter_map(|index| effects.get(*index)).map(entry).collect() })
        .collect()
}

fn last_applied(s: &Session, mask: &Mask) -> Option<String> {
    let tool = fx::mask_tool(mask)?;
    let name = s.mask_tool_effects.get(&tool)?;
    s.mask_effects.iter().find(|effect| effect.name.eq_ignore_ascii_case(name)).map(|effect| effect.name.clone())
}

fn build_menu(s: &Session, photo: PhotoRef, mask_id: u32, settings: &DevelopSettings, caps: Capabilities) -> model::EffectMenuModel {
    let mask = settings.masks.iter().find(|candidate| candidate.id == mask_id);
    let matching_effect = mask.and_then(|mask| fx::matching_effect(s, &mask.adjust));
    let last_applied = mask.and_then(|mask| last_applied(s, mask));
    let menu_groups = groups(&s.mask_effects);
    let mut move_groups: Vec<String> = menu_groups.iter().map(|group| group.name.clone()).filter(|group| !group.is_empty()).collect();
    move_groups.push(String::new());
    let mut favorite_refs: Vec<&MaskEffect> = s.mask_effects.iter().filter(|effect| effect.favorite).collect();
    favorite_refs.sort_by(|a, b| fx::natural_cmp(&a.name, &b.name));
    let favorites = favorite_refs.into_iter().map(entry).collect();
    model::EffectMenuModel {
        library: s.library_generation(),
        photo,
        mask: mask_id,
        active_mask_name: mask.map(|mask| mask.name.clone()).unwrap_or_default(),
        matching_effect,
        last_applied,
        groups: menu_groups,
        favorites,
        move_groups,
        mask_count: settings.masks.len(),
        selection_count: s.selection.ids.len(),
        multi_photo_selected: s.selection.ids.len() > 1,
        has_effects: !s.mask_effects.is_empty(),
        can_import: caps.can_import,
        can_export: caps.can_export,
    }
}

fn build_save(s: &Session, active: Option<PhotoId>, settings: Option<&Arc<DevelopSettings>>, active_mask: Option<u32>) -> model::SaveEffectModel {
    let mask = active_mask.and_then(|mask| settings.and_then(|settings| settings.masks.iter().find(|candidate| candidate.id == mask)));
    let changed = mask.map(|mask| fx::changed_fields(&mask.adjust)).unwrap_or_default();
    let checklist = EFFECT_FIELDS
        .iter()
        .copied()
        .filter(|field| *field != "color_hue")
        .map(|field| model::SaveFieldItem {
            field: field.to_string(),
            label: model::field_label(field),
            changed: changed.iter().any(|key| key == field),
        })
        .collect();
    let groups = fx::menu_order(&s.mask_effects).into_iter().map(|(name, _)| name).collect();
    model::SaveEffectModel {
        library: s.library_generation(),
        photo: active.map(|id| crate::photos::key(s, id)),
        mask: active_mask,
        active_mask_name: mask.map(|mask| mask.name.clone()),
        groups,
        checklist,
    }
}

fn build_manage(
    s: &Session,
    active: Option<PhotoId>,
    settings: Option<&Arc<DevelopSettings>>,
    active_mask: Option<u32>,
    export_enabled: bool,
) -> model::ManageEffectsModel {
    let mask = active_mask.and_then(|mask| settings.and_then(|settings| settings.masks.iter().find(|candidate| candidate.id == mask)));
    let menu_groups = groups(&s.mask_effects);
    let group_names = menu_groups.iter().map(|group| group.name.clone()).collect();
    model::ManageEffectsModel {
        library: s.library_generation(),
        photo: active.map(|id| crate::photos::key(s, id)),
        active_mask,
        active_mask_name: mask.map(|mask| mask.name.clone()),
        total: s.mask_effects.len(),
        group_names,
        groups: menu_groups,
        export_enabled,
    }
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

fn active_mask(s: &Session, photo: PhotoRef, mask: u32) -> Result<(PhotoId, Arc<DevelopSettings>, Mask), String> {
    let id = active_photo(s, photo)?;
    if s.active_mask != Some(mask) {
        return Err("The editing target has changed".into());
    }
    let settings = s.develop_of(id).ok_or("The editing target has changed")?;
    let found = settings.masks.iter().find(|candidate| candidate.id == mask).cloned().ok_or("The editing target has changed")?;
    Ok((id, settings, found))
}

fn check_library(s: &Session, library: u64) -> Result<(), String> {
    if s.library_generation() != library { Err("Photo no longer available".into()) } else { Ok(()) }
}

fn clamped_brush(brush: model::EffectBrush) -> model::EffectBrush {
    let clamp = |value: f32, lo: f32, hi: f32, fallback: f32| if value.is_finite() { value.clamp(lo, hi) } else { fallback };
    model::EffectBrush {
        size: clamp(brush.size, 0.002, 0.5, 0.04),
        feather: clamp(brush.feather, 0.0, 100.0, 50.0),
        flow: clamp(brush.flow, 1.0, 100.0, 100.0),
        density: clamp(brush.density, 1.0, 100.0, 100.0),
        auto_mask: brush.auto_mask,
    }
}

fn brush_json(brush: model::EffectBrush) -> Value {
    json!({
        "size": brush.size,
        "feather": brush.feather,
        "flow": brush.flow,
        "density": brush.density,
        "auto_mask": brush.auto_mask,
    })
}

/// Validate a Save Effect request and construct the registered command's parameters.
pub fn save_payload(save: &model::SaveEffectModel, request: &model::SaveEffectRequest) -> Result<Value, model::SaveEffectError> {
    save.validate(request)?;
    let mut fields = request.fields.clone();
    if fields.iter().any(|field| field == "color_sat") && !fields.iter().any(|field| field == "color_hue") {
        fields.push("color_hue".into());
    }
    let all = save.checklist.iter().all(|item| fields.iter().any(|field| field == &item.field));
    let mut params = json!({
        "name": request.name.trim(),
        "group": request.group.trim(),
        "amount": request.amount,
    });
    params["fields"] = if all { json!("all") } else { json!(fields) };
    if let Some(brush) = request.brush {
        params["brush"] = brush_json(clamped_brush(brush));
    }
    Ok(params)
}

/// Validate the active mask and build the `mask.saveEffect` command.
pub fn save_command(s: &Session, save: &model::SaveEffectModel, request: &model::SaveEffectRequest) -> Result<Command, model::SaveEffectError> {
    check_library(s, save.library).map_err(|_| model::SaveEffectError::Stale)?;
    let Some(photo) = save.photo else { return Err(model::SaveEffectError::Stale) };
    let Some(mask) = save.mask else { return Err(model::SaveEffectError::Stale) };
    active_mask(s, photo, mask).map_err(|_| model::SaveEffectError::Stale)?;
    let payload = save_payload(save, request)?;
    Ok(("mask.saveEffect", payload))
}

/// The photo with `name` applied to `mask`, shown while a menu row is hovered.
pub fn hover_preview(s: &Session, photo: PhotoRef, mask: u32, name: &str) -> Option<HoverPreviewSettings> {
    let (id, _, _) = active_mask(s, photo, mask).ok()?;
    let effect = s.mask_effects.iter().find(|effect| effect.name == name)?;
    let settings = s.develop_of(id)?;
    let mut preview = (*settings).clone();
    let current = preview.masks.iter_mut().find(|candidate| candidate.id == mask)?;
    current.adjust = effect.apply(&current.adjust);
    Some(HoverPreviewSettings { name: effect.name.clone(), display_name: model::display_name(&effect.name), settings: preview })
}

fn apply_params(model: &model::EffectMenuModel, name: &str, target: model::EffectApplyTarget) -> Value {
    match target {
        model::EffectApplyTarget::Mask => json!({"name": name, "id": model.mask}),
        model::EffectApplyTarget::AllMasks => json!({"name": name, "all": true}),
        model::EffectApplyTarget::SelectedPhotos => json!({"name": name, "id": model.mask, "photos": "selected"}),
    }
}

/// Map one Effect menu action to zero or more registered commands.
///
/// Host-owned prompt/dialog actions validate their scope first and return an empty list.
pub fn menu_commands(s: &Session, menu: &model::EffectMenuModel, action: &model::EffectMenuAction) -> Result<Vec<Command>, String> {
    match action {
        model::EffectMenuAction::Apply { name, target } => {
            active_photo(s, menu.photo)?;
            if !matches!(target, model::EffectApplyTarget::AllMasks) {
                active_mask(s, menu.photo, menu.mask)?;
            }
            Ok(vec![("mask.applyEffect", apply_params(menu, name, *target))])
        }
        model::EffectMenuAction::HoverPreview { .. } => {
            active_mask(s, menu.photo, menu.mask)?;
            Ok(Vec::new())
        }
        model::EffectMenuAction::ResetSliders => {
            let (_, _, mask) = active_mask(s, menu.photo, menu.mask)?;
            let zero: serde_json::Map<String, Value> =
                EFFECT_FIELDS.iter().map(|field| (field.to_string(), if *field == "curves" { Value::Null } else { json!(0.0) })).collect();
            let mut commands = vec![("mask.adjust", json!({"id": menu.mask, "values": zero}))];
            if let Some(tool) = fx::mask_tool(&mask) {
                commands.push(("mask.toolEffect", json!({"tool": tool})));
            }
            Ok(commands)
        }
        model::EffectMenuAction::OpenSave => {
            active_mask(s, menu.photo, menu.mask)?;
            Ok(Vec::new())
        }
        model::EffectMenuAction::Update { name } => {
            active_mask(s, menu.photo, menu.mask)?;
            Ok(vec![("mask.updateEffect", json!({"name": name, "id": menu.mask}))])
        }
        model::EffectMenuAction::OpenManage => {
            active_photo(s, menu.photo)?;
            Ok(Vec::new())
        }
        model::EffectMenuAction::Import => {
            active_photo(s, menu.photo)?;
            Ok(vec![("file.importPresets", json!({}))])
        }
        model::EffectMenuAction::Export => {
            active_photo(s, menu.photo)?;
            Ok(vec![("file.exportMaskEffects", json!({}))])
        }
        model::EffectMenuAction::RenamePrompt { .. } => {
            active_photo(s, menu.photo)?;
            Ok(Vec::new())
        }
        model::EffectMenuAction::Duplicate { name } => {
            active_photo(s, menu.photo)?;
            Ok(vec![("mask.duplicateEffect", json!({"name": name}))])
        }
        model::EffectMenuAction::SetFavorite { names, favorite } => {
            active_photo(s, menu.photo)?;
            Ok(vec![("mask.favoriteEffect", json!({"names": names, "favorite": favorite}))])
        }
        model::EffectMenuAction::MoveToGroup { names, group } => {
            active_photo(s, menu.photo)?;
            Ok(vec![("mask.setEffectGroup", json!({"names": names, "group": group.trim()}))])
        }
        model::EffectMenuAction::NewGroupPrompt { .. } | model::EffectMenuAction::ConfirmDelete { .. } => {
            active_photo(s, menu.photo)?;
            Ok(Vec::new())
        }
    }
}

fn manage_mask_scope(s: &Session, manage: &model::ManageEffectsModel, mask: u32) -> Result<(), String> {
    let active_mask_id = manage.active_mask.ok_or("The editing target has changed")?;
    if active_mask_id != mask {
        return Err("The editing target has changed".into());
    }
    let photo = manage.photo.ok_or("The editing target has changed")?;
    active_mask(s, photo, mask)?;
    Ok(())
}

/// Map one Manage Effect Presets action to zero or more registered commands.
pub fn manage_commands(s: &Session, manage: &model::ManageEffectsModel, action: &model::ManageEffectsAction) -> Result<Vec<Command>, String> {
    check_library(s, manage.library)?;
    match action {
        model::ManageEffectsAction::Select { .. } => Ok(Vec::new()),
        model::ManageEffectsAction::Rename { name, to } => {
            let to = to.trim();
            if to.is_empty() || to == name { Ok(Vec::new()) } else { Ok(vec![("mask.renameEffect", json!({"name": name, "to": to}))]) }
        }
        model::ManageEffectsAction::SetFavorite { names, favorite } => {
            if names.is_empty() {
                Ok(Vec::new())
            } else {
                Ok(vec![("mask.favoriteEffect", json!({"names": names, "favorite": favorite}))])
            }
        }
        model::ManageEffectsAction::Duplicate { name } => Ok(vec![("mask.duplicateEffect", json!({"name": name}))]),
        model::ManageEffectsAction::Update { name, mask } => {
            manage_mask_scope(s, manage, *mask)?;
            Ok(vec![("mask.updateEffect", json!({"name": name, "id": mask}))])
        }
        model::ManageEffectsAction::Apply { name, mask } => {
            manage_mask_scope(s, manage, *mask)?;
            Ok(vec![("mask.applyEffect", json!({"name": name, "id": mask}))])
        }
        model::ManageEffectsAction::MoveToGroup { names, group } => Ok(vec![("mask.setEffectGroup", json!({"names": names, "group": group.trim()}))]),
        model::ManageEffectsAction::NewGroup { names, group } => {
            let group = group.trim();
            if group.is_empty() { Ok(Vec::new()) } else { Ok(vec![("mask.setEffectGroup", json!({"names": names, "group": group}))]) }
        }
        model::ManageEffectsAction::ConfirmDelete { names } => {
            if names.is_empty() {
                Ok(Vec::new())
            } else {
                Ok(vec![("mask.deleteEffect", json!({"names": names}))])
            }
        }
        model::ManageEffectsAction::Export { names } => Ok(vec![("file.exportMaskEffects", json!({"names": names}))]),
    }
}
