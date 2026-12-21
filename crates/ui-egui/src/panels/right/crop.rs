//! Host adapter for the Crop / Geometry, Remove, Red Eye and shared Tool Overlay panels.
//!
//! The independent views live in `lightcraft-workspace-ui`, their snapshots and registered-command
//! mappings in `lightcraft-workspace-runtime`, and the pure models in `lightcraft-workspace-api`.
//! This module keeps only host state: session caches, edit leases, toasts and translation.
use std::sync::Arc;

use lightcraft_catalog::PhotoId;
use lightcraft_engine::Session;
#[cfg(test)]
use lightcraft_workspace_api::crop::ASPECT_PRESETS;
use lightcraft_workspace_api::{
    PhotoRef,
    crop::{self as crop_api, Action as CropAction, CropEdit, CropOverlay, CropStyle, Upright},
    edit::{EditPhase, Gesture, Object, SpotField, Target},
    red_eye::{self as eye_api, Action as RedEyeAction},
    remove::{self as remove_api, Action as RemoveAction, SpotEdit},
    tool_overlay::{Action as ToolOverlayAction, Mode as OverlayMode},
};
use lightcraft_workspace_runtime::{
    crop as crop_runtime, edit as edit_runtime, photos, red_eye as eye_runtime, remove as remove_runtime, tool_overlay as overlay_runtime,
};
use lightcraft_workspace_ui::{
    crop as crop_view, labels::Labels, red_eye as eye_view, remove as remove_view, slider as slider_view, tool_overlay as overlay_view,
};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

use crate::LightcraftApp;
use crate::state::InteractionOwner;

#[cfg(test)]
pub(super) use crop_api::aspect_label;

type Command = (&'static str, Value);

// ------------------------------------------------------------------ shared host helpers

fn slider_context(ui: &egui::Ui) -> slider_view::Context {
    let workspace = crate::workspace::in_workspace(ui.ctx());
    let epoch = crate::workspace::parameter_scope(ui, egui::Id::NULL).epoch;
    slider_view::Context { workspace, epoch }
}

/// Translated strings for the retouch panels, cached per UI language.
fn words(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("workspace-retouch-words");
    if let Some((_, text)) = ctx.data(|data| data.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return text;
    }
    let mut keys = Vec::new();
    keys.extend_from_slice(crop_view::KEYS);
    keys.extend_from_slice(remove_view::KEYS);
    keys.extend_from_slice(eye_view::KEYS);
    keys.extend_from_slice(overlay_view::KEYS);
    keys.extend_from_slice(slider_view::KEYS);
    let text = Arc::new(Labels::new(keys.into_iter().map(|key| {
        let value = match key {
            "{name} value" => crate::i18n::tr_format!("{name} value", name = "{name}"),
            "{name} — double-click to reset it" => crate::i18n::tr_format!("{name} — double-click to reset it", name = "{name}"),
            "Reset {name}" => crate::i18n::tr_format!("Reset {name}", name = "{name}"),
            "Enter a number from {min} to {max}. Esc cancels." => {
                crate::i18n::tr_format!("Enter a number from {min} to {max}. Esc cancels.", min = "{min}", max = "{max}")
            }
            "{} of 4 guides — drag along lines that should be vertical or horizontal." => {
                crate::i18n::tr_format!("{} of 4 guides — drag along lines that should be vertical or horizontal.", "{}")
            }
            "{} spot(s) on this photo" => crate::i18n::tr_format!("{} spot(s) on this photo", "{}"),
            "{mode} spot {} of {}" => crate::i18n::tr_format!("{mode} spot {} of {}", "{}", "{}", mode = "{mode}"),
            "{label} {index} of {n}" => {
                crate::i18n::tr_format!("{label} {index} of {n}", label = "{label}", index = "{index}", n = "{n}")
            }
            other => crate::i18n::tr(other).to_owned(),
        };
        (key, value)
    })));
    ctx.data_mut(|data| data.insert_temp(id, (language, text.clone())));
    text
}

fn run(app: &mut LightcraftApp, commands: Vec<Command>) {
    for (id, params) in commands {
        let _ = app.run(id, params);
    }
}

fn clear_lease(app: &mut LightcraftApp, lease: &Gesture) {
    if app.caches.parameter_drag.as_ref().is_some_and(|g| g.serial == lease.serial && g.control == lease.control) {
        app.caches.parameter_drag = None;
    }
    if app.ui.dragging_control.as_deref() == Some(lease.control.as_str()) {
        app.ui.dragging_control = None;
    }
}

fn lease_for(app: &LightcraftApp, control: &str, target: Target) -> Option<Gesture> {
    app.caches.parameter_drag.as_ref().filter(|g| g.control == control && g.target == target).cloned()
}

fn begin_lease(app: &mut LightcraftApp, control: &str, target: Target, map: impl FnOnce(&Session) -> Result<Vec<Command>, String>) -> bool {
    if !edit_runtime::current(app.runtime().session(), target, app.ui.eye) {
        return false;
    }
    let Ok(commands) = map(app.runtime().session()) else { return false };
    for (id, params) in commands {
        if app.run(id, params).is_err() {
            return false;
        }
    }
    let Some(serial) = app.runtime().interaction_serial() else { return false };
    app.caches.parameter_drag = Some(Gesture { target, control: control.to_owned(), serial });
    app.ui.dragging_control = Some(control.to_owned());
    true
}

/// Continue, commit, end or cancel a lease this panel began. A drag only ever closes the exact
/// engine interaction it owns; a foreign interaction is left alone.
fn step_lease(
    app: &mut LightcraftApp,
    control: &str,
    target: Target,
    phase: EditPhase,
    map: impl FnOnce(&Session, u64) -> Result<Vec<Command>, String>,
) {
    let Some(lease) = lease_for(app, control, target) else { return };
    let live = edit_runtime::owns(app.runtime().session(), &lease) && edit_runtime::current(app.runtime().session(), lease.target, app.ui.eye);
    if !live {
        crate::workspace::editing::close(app, control, true);
        return;
    }
    match phase {
        EditPhase::Cancel => crate::workspace::editing::close(app, control, true),
        EditPhase::End => {
            if let Ok(commands) = map(app.runtime().session(), lease.serial) {
                run(app, commands);
            }
            clear_lease(app, &lease);
        }
        EditPhase::Live | EditPhase::Commit => {
            match map(app.runtime().session(), lease.serial) {
                Ok(commands) => run(app, commands),
                Err(e) => {
                    crate::workspace::editing::close(app, control, true);
                    app.ui.status = e;
                    return;
                }
            }
            if phase == EditPhase::Commit {
                clear_lease(app, &lease);
            }
        }
        EditPhase::Begin | EditPhase::Set | EditPhase::Direct => {}
    }
}

// ------------------------------------------------------------------ Crop & Geometry

#[derive(Clone, Copy, Debug, Default)]
struct AngleDrag {
    owned: bool,
    field: bool,
    serial: Option<u64>,
}

fn angle_drag_key() -> egui::Id {
    egui::Id::unique("crop-angle-drag-owner")
}

fn angle_interaction(app: &LightcraftApp, ui: &egui::Ui) -> crop_view::Interaction {
    let drag: AngleDrag = ui.data(|data| data.get_temp(angle_drag_key())).unwrap_or_default();
    crop_view::Interaction { angle_owned: drag.owned, angle_field: drag.field, angle_from: app.ui.crop_angle_from.map(api_geometry) }
}

fn api_geometry(geometry: lightcraft_geom::CropGeometry) -> crop_api::CropGeometry {
    crop_api::CropGeometry { rect: [geometry.rect.x0, geometry.rect.y0, geometry.rect.x1, geometry.rect.y1], angle: geometry.angle }
}

fn host_geometry(geometry: crop_api::CropGeometry) -> lightcraft_geom::CropGeometry {
    lightcraft_geom::CropGeometry {
        rect: lightcraft_geom::Rect::new(geometry.rect[0], geometry.rect[1], geometry.rect[2], geometry.rect[3]),
        angle: geometry.angle,
    }
}

/// Persist the angle drag state after the pass: a failed begin owns nothing, and an ended drag
/// releases both the crop it began with and the pointer owner.
fn sync_angle(app: &mut LightcraftApp, ui: &egui::Ui, interaction: crop_view::Interaction) {
    let stored: AngleDrag = ui.data(|data| data.get_temp(angle_drag_key())).unwrap_or_default();
    if interaction.angle_owned && stored.owned {
        app.ui.crop_angle_from = interaction.angle_from.map(host_geometry);
        return;
    }
    app.ui.crop_angle_from = None;
    if stored.owned {
        ui.data_mut(|data| data.remove::<AngleDrag>(angle_drag_key()));
    }
    if matches!(app.ui.dragging_control.as_deref(), Some("crop.angle") | Some("cropAngleField")) {
        app.ui.dragging_control = None;
        app.ui.dragging_interaction = None;
    }
}

fn api_overlay(overlay: crate::state::CropOverlay) -> CropOverlay {
    use crate::state::CropOverlay as O;
    match overlay {
        O::Thirds => CropOverlay::Thirds,
        O::Grid => CropOverlay::Grid,
        O::Golden => CropOverlay::Golden,
        O::Diagonal => CropOverlay::Diagonal,
        O::Triangle => CropOverlay::Triangle,
        O::Spiral => CropOverlay::Spiral,
        O::None => CropOverlay::None,
    }
}

fn host_overlay(overlay: CropOverlay) -> crate::state::CropOverlay {
    use crate::state::CropOverlay as O;
    match overlay {
        CropOverlay::Thirds => O::Thirds,
        CropOverlay::Grid => O::Grid,
        CropOverlay::Golden => O::Golden,
        CropOverlay::Diagonal => O::Diagonal,
        CropOverlay::Triangle => O::Triangle,
        CropOverlay::Spiral => O::Spiral,
        CropOverlay::None => O::None,
    }
}

fn overlay_mode(mode: crate::state::ToolOverlay) -> OverlayMode {
    use crate::state::ToolOverlay as T;
    match mode {
        T::Auto => OverlayMode::Auto,
        T::Always => OverlayMode::Always,
        T::Selected => OverlayMode::Selected,
        T::Never => OverlayMode::Never,
    }
}

fn crop_state(app: &LightcraftApp, id: PhotoId) -> crop_runtime::State {
    crop_runtime::State {
        aspect: app.crop_tool_aspect(),
        size: crate::panels::detail::crop_size_text(app, id),
        overlay: api_overlay(app.ui.crop_overlay),
        overlay_orientation: app.ui.crop_overlay_orient,
        style: if app.ui.settings.crop_lightroom() { CropStyle::Lightroom } else { CropStyle::Photoshop },
        straighten_active: app.ui.tool == "straighten",
        drawing_guides: app.ui.tool == "guidedUpright",
    }
}

fn auto_straighten(app: &mut LightcraftApp, ctx: &egui::Context, photo: PhotoRef) {
    let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::AutoStraighten { photo }) else { return };
    for (id, params) in commands {
        match app.run(id, params) {
            Ok(r) if r.get("changed").and_then(Value::as_bool) == Some(false) => {
                app.toast(ctx, crate::i18n::tr("No horizon or vertical lines to level by"));
            }
            Ok(_) => {}
            Err(e) => app.toast(ctx, e),
        }
    }
}

fn upright_mode(app: &mut LightcraftApp, ctx: &egui::Context, photo: PhotoRef, mode: Upright) {
    let mut result = None;
    if let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::SetUpright { photo, mode }) {
        for (id, params) in commands {
            match app.run(id, params) {
                Ok(v) => result = Some(v),
                Err(e) => app.ui.status = e,
            }
        }
    }
    upright_note(app, ctx, result.as_ref());
    app.ui.tool = if mode == Upright::Guided { "guidedUpright".into() } else { String::new() };
}

fn apply_crop_angle(app: &mut LightcraftApp, ui: &mut egui::Ui, mut edit: CropEdit) {
    if edit.phase == EditPhase::Begin {
        edit.from = None;
        edit.interaction = None;
        let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::Straighten(edit)) else { return };
        let mut ok = true;
        for (id, params) in commands {
            if app.run(id, params).is_err() {
                ok = false;
            }
        }
        if ok && let Some(serial) = app.runtime().interaction_serial() {
            ui.data_mut(|data| {
                data.insert_temp(angle_drag_key(), AngleDrag { owned: true, field: edit.field, serial: Some(serial) });
            });
            if edit.field {
                app.ui.dragging_control = Some("cropAngleField".into());
            } else {
                app.ui.dragging_control = Some("crop.angle".into());
                app.ui.dragging_interaction = app.runtime().session().interaction.as_ref().map(InteractionOwner::of);
            }
        }
        return;
    }
    if matches!(edit.phase, EditPhase::Live | EditPhase::Commit | EditPhase::End | EditPhase::Cancel) && edit.interaction.is_none() {
        let drag: AngleDrag = ui.data(|data| data.get_temp(angle_drag_key())).unwrap_or_default();
        if drag.owned && drag.field == edit.field {
            edit.interaction = drag.serial;
        }
    }
    if let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::Straighten(edit)) {
        run(app, commands);
    }
    if matches!(edit.phase, EditPhase::Commit | EditPhase::End | EditPhase::Cancel | EditPhase::Set) {
        ui.data_mut(|data| data.remove::<AngleDrag>(angle_drag_key()));
        if matches!(app.ui.dragging_control.as_deref(), Some("crop.angle") | Some("cropAngleField")) {
            app.ui.dragging_control = None;
            app.ui.dragging_interaction = None;
        }
    }
}

fn apply_crop_geometry(app: &mut LightcraftApp, edit: CropEdit) {
    let control = edit.control.key();
    let target = Target { photo: edit.photo, object: Object::Global };
    match edit.phase {
        EditPhase::Begin => {
            let _ = begin_lease(app, control, target, |s| {
                let mut e = edit;
                e.interaction = None;
                e.from = None;
                crop_runtime::commands(s, &CropAction::Geometry(e))
            });
        }
        EditPhase::Set | EditPhase::Direct => {
            if let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::Geometry(edit)) {
                run(app, commands);
            }
            if edit.phase == EditPhase::Set
                && let Some(lease) = lease_for(app, control, target)
            {
                clear_lease(app, &lease);
            }
        }
        _ => step_lease(app, control, target, edit.phase, |s, serial| {
            let mut e = edit;
            e.interaction = Some(serial);
            crop_runtime::commands(s, &CropAction::Geometry(e))
        }),
    }
}

fn apply_crop_action(app: &mut LightcraftApp, ui: &mut egui::Ui, action: CropAction) {
    let ctx = ui.ctx().clone();
    match action {
        CropAction::Aspect { photo, aspect } => {
            if let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::Aspect { photo, aspect }) {
                run(app, commands);
            }
        }
        CropAction::RotateLeft { photo } => {
            if let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::RotateLeft { photo }) {
                run(app, commands);
            }
        }
        CropAction::RotateRight { photo } => {
            if let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::RotateRight { photo }) {
                run(app, commands);
            }
        }
        CropAction::FlipHorizontal { photo } => {
            if let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::FlipHorizontal { photo }) {
                run(app, commands);
            }
        }
        CropAction::FlipVertical { photo } => {
            if let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::FlipVertical { photo }) {
                run(app, commands);
            }
        }
        CropAction::SwapAspect { photo } => {
            if let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::SwapAspect { photo }) {
                run(app, commands);
            }
        }
        CropAction::Reset { photo } => {
            if let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::Reset { photo }) {
                run(app, commands);
            }
        }
        CropAction::Straighten(edit) => apply_crop_angle(app, ui, edit),
        CropAction::AutoStraighten { photo } => auto_straighten(app, &ctx, photo),
        CropAction::ToggleStraightenTool { photo, active } => {
            if crop_runtime::commands(app.runtime().session(), &CropAction::ToggleStraightenTool { photo, active }).is_ok() {
                app.ui.tool = if active { "straighten".into() } else { String::new() };
            }
        }
        CropAction::SetOverlay { photo, overlay } => {
            if crop_runtime::commands(app.runtime().session(), &CropAction::SetOverlay { photo, overlay }).is_ok() {
                app.ui.crop_overlay = host_overlay(overlay);
            }
        }
        CropAction::FlipOverlay { photo } => {
            if let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::FlipOverlay { photo }) {
                run(app, commands);
            }
        }
        CropAction::SetStyle { photo, style } => {
            if crop_runtime::commands(app.runtime().session(), &CropAction::SetStyle { photo, style }).is_ok() {
                app.ui.settings.crop_interaction_style = style.key().to_owned();
            }
        }
        CropAction::SetUpright { photo, mode } => upright_mode(app, &ctx, photo, mode),
        CropAction::UpdateUpright { photo } => {
            if let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::UpdateUpright { photo }) {
                for (id, params) in commands {
                    let r = app.run(id, params);
                    upright_note(app, &ctx, r.as_ref().ok());
                }
            }
        }
        CropAction::ToggleGuides { photo, drawing } => {
            if crop_runtime::commands(app.runtime().session(), &CropAction::ToggleGuides { photo, drawing }).is_ok() {
                app.ui.tool = if drawing { "guidedUpright".into() } else { String::new() };
            }
        }
        CropAction::ClearGuides { photo } => {
            if let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::ClearGuides { photo }) {
                run(app, commands);
            }
        }
        CropAction::SetConstrainCrop { photo, on } => {
            if let Ok(commands) = crop_runtime::commands(app.runtime().session(), &CropAction::SetConstrainCrop { photo, on }) {
                run(app, commands);
            }
        }
        CropAction::Geometry(edit) => apply_crop_geometry(app, edit),
    }
}

/// The Crop and Geometry panels for photo `id`.
pub(super) fn crop(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let photo = photos::key(app.runtime().session(), id);
    let state = crop_state(app, id);
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.crop.read(runtime.session(), photo, state)
    };
    let Some(model) = model else { return };
    let text = words(ui.ctx());
    let context = slider_context(ui);
    let interaction = angle_interaction(app, ui);
    let output = crop_view::panel_view(ui, &model, interaction, context, &text);
    for action in output.actions {
        apply_crop_action(app, ui, action);
    }
    sync_angle(app, ui, output.interaction);
    for root in output.focus {
        crate::widgets::note_slider_focus(ui.ctx(), root);
    }
}

/// The actual preset/custom popup used by the Crop panel and its flow tests.
#[cfg(test)]
pub(super) fn aspect_picker(app: &mut LightcraftApp, ui: &mut egui::Ui, owner: PhotoId, original: Option<f64>) {
    let photo = photos::key(&app.session, owner);
    let state = crop_state(app, owner);
    let (aspect, enabled) = match app.caches.crop.read(&app.session, photo, state) {
        Some(model) => (model.aspect, model.active),
        None => (app.crop_tool_aspect(), false),
    };
    let current = aspect_label(aspect, original);
    let text = words(ui.ctx());
    let picked = crop_view::aspect_picker(ui, owner.0, &current, enabled, &text);
    if enabled
        && app.session.active() == Some(owner)
        && let Some(value) = picked
        && let Ok(commands) = crop_runtime::commands(&app.session, &CropAction::Aspect { photo, aspect: value })
    {
        run(app, commands);
    }
}

// ------------------------------------------------------------------ Remove

fn find_dust(app: &mut LightcraftApp, ctx: &egui::Context, photo: PhotoRef) {
    let Ok(commands) = remove_runtime::commands(app.runtime().session(), &RemoveAction::FindDust { photo }) else { return };
    for (id, params) in commands {
        match app.run(id, params) {
            Ok(r) => {
                let count = r["added"].as_u64().unwrap_or(0);
                app.toast(
                    ctx,
                    if count == 0 {
                        crate::i18n::tr("No dust spots found").to_string()
                    } else {
                        crate::i18n::tr_format!("Healed {n} dust spot{}", if count == 1 { "" } else { "s" }, n = count)
                    },
                );
            }
            Err(e) => app.toast(ctx, e),
        }
    }
}

fn apply_spot_edit(app: &mut LightcraftApp, edit: SpotEdit) {
    let control = remove_api::field_slider_id(edit.field);
    let target = Target { photo: edit.photo, object: Object::Spot(edit.spot) };
    match edit.phase {
        EditPhase::Begin => {
            let _ = begin_lease(app, control, target, |s| {
                let mut e = edit;
                e.interaction = None;
                remove_runtime::commands(s, &RemoveAction::Edit(e))
            });
        }
        EditPhase::Set | EditPhase::Direct => {
            if !edit_runtime::current(app.runtime().session(), target, app.ui.eye) {
                return;
            }
            if let Ok(commands) = remove_runtime::commands(app.runtime().session(), &RemoveAction::Edit(edit)) {
                run(app, commands);
            }
            if edit.phase == EditPhase::Set
                && let Some(lease) = lease_for(app, control, target)
            {
                clear_lease(app, &lease);
            }
        }
        _ => step_lease(app, control, target, edit.phase, |s, serial| {
            let mut e = edit;
            e.interaction = Some(serial);
            remove_runtime::commands(s, &RemoveAction::Edit(e))
        }),
    }
}

fn apply_remove_action(app: &mut LightcraftApp, ctx: &egui::Context, action: RemoveAction) {
    match action {
        RemoveAction::SetMode { photo, mode } => {
            if remove_runtime::commands(app.runtime().session(), &RemoveAction::SetMode { photo, mode }).is_ok() {
                app.ui.tool = mode.tool().to_owned();
            }
        }
        RemoveAction::FindDust { photo } => find_dust(app, ctx, photo),
        RemoveAction::Edit(edit) => apply_spot_edit(app, edit),
        RemoveAction::SetBrush { photo, field, value } => {
            if remove_runtime::commands(app.runtime().session(), &RemoveAction::SetBrush { photo, field, value }).is_ok() {
                match field {
                    SpotField::Size => app.ui.remove_size = remove_api::to_stored(field, value) as f32,
                    SpotField::Feather => app.ui.remove_feather = value as f32,
                    SpotField::Opacity => app.ui.remove_opacity = value as f32,
                }
            }
        }
        RemoveAction::RefreshSource { photo, index } => {
            if let Ok(commands) = remove_runtime::commands(app.runtime().session(), &RemoveAction::RefreshSource { photo, index }) {
                run(app, commands);
            }
        }
        RemoveAction::DeleteSpot { photo, index } => {
            if let Ok(commands) = remove_runtime::commands(app.runtime().session(), &RemoveAction::DeleteSpot { photo, index }) {
                run(app, commands);
            }
        }
        RemoveAction::DeleteAll { photo } => {
            if let Ok(commands) = remove_runtime::commands(app.runtime().session(), &RemoveAction::DeleteAll { photo }) {
                run(app, commands);
            }
        }
        RemoveAction::SetVisualizeSpots { photo, on } => {
            if remove_runtime::commands(app.runtime().session(), &RemoveAction::SetVisualizeSpots { photo, on }).is_ok() {
                app.ui.visualize_spots = on;
            }
        }
        RemoveAction::SetThreshold { photo, value } => {
            if remove_runtime::commands(app.runtime().session(), &RemoveAction::SetThreshold { photo, value }).is_ok() {
                app.ui.spots_threshold = value as f32;
            }
        }
        RemoveAction::ToolOverlay(action) => apply_tool_overlay(app, action),
    }
}

/// The Remove panel for photo `id`.
pub(super) fn remove(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let photo = photos::key(app.runtime().session(), id);
    let state = remove_runtime::State {
        mode: remove_api::Mode::from_tool(&app.ui.tool),
        brush: [f64::from(app.ui.remove_size), f64::from(app.ui.remove_feather), f64::from(app.ui.remove_opacity)],
        visualize_spots: app.ui.visualize_spots,
        threshold: f64::from(app.ui.spots_threshold),
        tool_overlay: overlay_mode(app.ui.tool_overlay),
        mask_pins: app.ui.mask_pins,
    };
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.remove.read(runtime.session(), photo, state)
    };
    let Some(model) = model else { return };
    let real = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
    if real
        && ui.is_enabled()
        && model.active
        && let Some(spot) = &model.selected
    {
        app.ui.remove_size = spot.size as f32;
        app.ui.remove_feather = spot.feather as f32;
        app.ui.remove_opacity = spot.opacity as f32;
    }
    let text = words(ui.ctx());
    let context = slider_context(ui);
    let output = remove_view::panel_view(ui, &model, context, &text);
    for control in &output.cancel {
        if app.ui.dragging_control.as_deref() == Some(control.as_str()) {
            crate::workspace::editing::close(app, control, true);
        }
    }
    let ctx = ui.ctx().clone();
    for action in output.actions {
        apply_remove_action(app, &ctx, action);
    }
    for root in output.focus {
        crate::widgets::note_slider_focus(ui.ctx(), root);
    }
}

// ------------------------------------------------------------------ Red Eye

fn apply_eye_edit(app: &mut LightcraftApp, edit: eye_api::Edit) {
    let control = edit.field.template_id();
    let target = Target { photo: edit.owner.photo, object: Object::Eye(edit.owner.index) };
    match edit.phase {
        EditPhase::Begin => {
            let _ = begin_lease(app, control, target, |s| {
                let mut e = edit;
                e.interaction = None;
                eye_runtime::commands(s, &RedEyeAction::Edit(e))
            });
        }
        EditPhase::Set | EditPhase::Direct => {
            if !edit_runtime::current(app.runtime().session(), target, app.ui.eye) {
                return;
            }
            if let Ok(commands) = eye_runtime::commands(app.runtime().session(), &RedEyeAction::Edit(edit)) {
                run(app, commands);
            }
            if edit.phase == EditPhase::Set
                && let Some(lease) = lease_for(app, control, target)
            {
                clear_lease(app, &lease);
            }
        }
        _ => step_lease(app, control, target, edit.phase, |s, serial| {
            let mut e = edit;
            e.interaction = Some(serial);
            eye_runtime::commands(s, &RedEyeAction::Edit(e))
        }),
    }
}

fn apply_red_eye_action(app: &mut LightcraftApp, action: RedEyeAction) {
    match action {
        RedEyeAction::SetPet { photo, pet } => {
            if eye_runtime::commands(app.runtime().session(), &RedEyeAction::SetPet { photo, pet }).is_ok() {
                app.ui.eye_pet = pet;
            }
        }
        RedEyeAction::Edit(edit) => apply_eye_edit(app, edit),
        RedEyeAction::SetCatchlight { photo, index, pet, on } => {
            if app.ui.eye == index
                && let Ok(commands) = eye_runtime::commands(app.runtime().session(), &RedEyeAction::SetCatchlight { photo, index, pet, on })
            {
                run(app, commands);
            }
        }
        RedEyeAction::Delete { photo, index } => {
            if app.ui.eye == index
                && let Ok(commands) = eye_runtime::commands(app.runtime().session(), &RedEyeAction::Delete { photo, index })
            {
                run(app, commands);
            }
        }
        RedEyeAction::DeleteAll { photo } => {
            if let Ok(commands) = eye_runtime::commands(app.runtime().session(), &RedEyeAction::DeleteAll { photo }) {
                run(app, commands);
            }
        }
    }
}

/// The Red Eye / Pet Eye panel for photo `id`.
pub(super) fn red_eye(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let photo = photos::key(app.runtime().session(), id);
    let state = eye_runtime::State { pet_mode: app.ui.eye_pet, selected: app.ui.eye };
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.red_eye.read(runtime.session(), photo, state)
    };
    let Some(model) = model else { return };
    if model.count > 0 && app.ui.eye >= model.count {
        app.ui.eye = model.count - 1;
    }
    let text = words(ui.ctx());
    let context = slider_context(ui);
    let pending = eye_view::pending(ui.ctx());
    let owns = pending.as_ref().is_some_and(|gesture| {
        app.caches.parameter_drag.as_ref().is_some_and(|lease| {
            lease.control == gesture.control && lease.serial == gesture.serial && edit_runtime::owns(app.runtime().session(), lease)
        })
    });
    let dragging_matches = pending.as_ref().is_some_and(|gesture| app.ui.dragging_control.as_deref() == Some(gesture.control.as_str()));
    let host = eye_view::Host { owns, interaction_open: app.runtime().session().interaction.is_some(), dragging_matches };
    let output = eye_view::panel_view(ui, &model, host, context, &text);
    if let Some(gesture) = &output.cancel {
        let matches = app.caches.parameter_drag.as_ref().is_some_and(|lease| {
            lease.control == gesture.control && lease.serial == gesture.serial && edit_runtime::owns(app.runtime().session(), lease)
        });
        if matches {
            crate::workspace::editing::close(app, &gesture.control, true);
        }
    }
    if let Some(gesture) = &output.clear_dragging {
        if app.runtime().session().interaction.is_none() && app.ui.dragging_control.as_deref() == Some(gesture.control.as_str()) {
            app.ui.dragging_control = None;
        }
        if app.caches.parameter_drag.as_ref().is_some_and(|lease| lease.control == gesture.control && lease.serial == gesture.serial) {
            app.caches.parameter_drag = None;
        }
    }
    for action in output.actions {
        apply_red_eye_action(app, action);
    }
    if let Some((owner, control)) = output.gesture_start
        && let Some(serial) = app.runtime().interaction_serial()
        && app.caches.parameter_drag.as_ref().is_some_and(|lease| lease.control == control && lease.serial == serial)
    {
        eye_view::record(ui, eye_view::Gesture { owner, control, serial });
    }
    for root in output.focus {
        crate::widgets::note_slider_focus(ui.ctx(), root);
    }
}

// ------------------------------------------------------------------ Tool Overlay

fn apply_tool_overlay(app: &mut LightcraftApp, action: ToolOverlayAction) {
    use crate::state::RightPanel;
    let Some(id) = app.runtime().active_photo_id() else { return };
    if photos::key(app.runtime().session(), id) != action.photo {
        return;
    }
    if (app.ui.right == RightPanel::Masking) != action.masking {
        return;
    }
    if action.masking && !app.ui.mask_pins {
        return;
    }
    if let Ok(commands) = overlay_runtime::commands(app.runtime().session(), &action) {
        run(app, commands);
    }
}

/// Tool Overlay: when the spot and mask pins show on the photo (Auto / Always / Selected / Never;
/// Shift+H steps through them). Remove and Masking panels.
pub(crate) fn tool_overlay_options(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    use crate::state::RightPanel;
    let owner_id = app.runtime().active_photo_id();
    let owner = owner_id.map(|id| photos::key(app.runtime().session(), id));
    let masking = app.ui.right == RightPanel::Masking;
    let state = overlay_runtime::State { owner, masking, mask_pins: app.ui.mask_pins, mode: overlay_mode(app.ui.tool_overlay) };
    let text = words(ui.ctx());
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.tool_overlay.read(runtime.session(), state)
    };
    let Some(model) = model else { return };
    if let Some(action) = overlay_view::options(ui, &model, owner_id.map(|id| id.0), &text) {
        apply_tool_overlay(app, action);
    }
}

/// Upright that found nothing to correct says why, as a note over the photo.
pub(crate) fn upright_note(app: &mut LightcraftApp, ctx: &egui::Context, result: Option<&Value>) {
    if let Some(note) = result.and_then(|r| r.get("note")).and_then(Value::as_str) {
        app.toast_for(ctx, note.to_string(), 8.0);
    }
}

#[cfg(test)]
#[path = "shared_tool_overlay_flow_tests.rs"]
mod shared_tool_overlay_flow_tests;

#[cfg(test)]
#[path = "crop_checkboxes_external155_tests.rs"]
mod crop_checkboxes_external155_tests;

#[cfg(test)]
#[path = "crop_aspect_flow_tests.rs"]
mod crop_aspect_flow_tests;

#[cfg(test)]
#[path = "remove_controls_flow_tests.rs"]
mod remove_controls_flow_tests;

#[cfg(test)]
#[path = "red_eye_controls_flow_tests.rs"]
mod red_eye_controls_flow_tests;

#[cfg(test)]
#[path = "crop_overlay_flow_tests.rs"]
mod crop_overlay_flow_tests;
