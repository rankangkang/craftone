//! Host adapter between the installed Masking panel and the independent masking surfaces.
use std::sync::Arc;

use lightcraft_catalog::PhotoId;
use lightcraft_workspace_api::{
    PhotoRef,
    edit::{Gesture, Object, Target},
    masking::{
        AdjustmentAction, AdjustmentEdit, Adjustments, Brush, BrushAction, BrushOwner, BrushState, EditEvent, EditTarget, Overlay, OverlayAction,
        OverlayState, RangeEdit, RangeEvent,
    },
};
use lightcraft_workspace_runtime::{edit as edit_runtime, masking as runtime, photos};
use lightcraft_workspace_ui::{basic, labels::Labels, masking as view};

use crate::LightcraftApp;

/// Translated strings for the independent Masking views, cached per UI language.
pub(super) fn words(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("workspace-masking-words");
    if let Some((_, text)) = ctx.data(|data| data.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return text;
    }
    let mut keys = view::KEYS.to_vec();
    keys.extend(basic::KEYS.iter().copied());
    let text = Arc::new(Labels::new(keys.into_iter().map(|key| {
        let value = match key {
            "{name} value" => crate::i18n::tr_format!("{name} value", name = "{name}"),
            "{name} — double-click to reset it" => {
                crate::i18n::tr_format!("{name} — double-click to reset it", name = "{name}")
            }
            "Reset {name}" => crate::i18n::tr_format!("Reset {name}", name = "{name}"),
            "Enter a number from {min} to {max}. Esc cancels." => {
                crate::i18n::tr_format!("Enter a number from {min} to {max}. Esc cancels.", min = "{min}", max = "{max}")
            }
            "{} sample{}" => crate::i18n::tr_format!("{} sample{}", "{}", "{}"),
            _ => crate::i18n::tr(key).to_owned(),
        };
        (key, value)
    })));
    ctx.data_mut(|data| data.insert_temp(id, (language, text.clone())));
    text
}

fn key(app: &LightcraftApp, id: PhotoId) -> PhotoRef {
    photos::key(&app.session, id)
}

/// The active mask's adjustments, or the disabled empty preview when there is no active mask.
pub(super) fn adjustments(app: &mut LightcraftApp, id: PhotoId, mask: Option<u32>) -> Option<Arc<Adjustments>> {
    let photo = key(app, id);
    match mask {
        Some(mask) => app.caches.masking.read(&app.session, photo, mask),
        None => app.caches.masking.read_empty(&app.session, photo),
    }
}

fn overlay_state(app: &LightcraftApp, id: PhotoId, active_mask: Option<u32>) -> OverlayState {
    let active_hidden = app.session.active() == Some(id) && active_mask.is_some_and(|mask| app.ui.mask_overlay_hidden.contains(&(id, mask)));
    OverlayState {
        shown: app.ui.mask_overlay,
        mode: runtime::overlay_mode(&app.ui.mask_overlay_mode),
        color: app.ui.mask_overlay_color,
        opacity: f64::from(app.ui.mask_overlay_opacity),
        pins: app.ui.mask_pins,
        overlay_all: app.ui.mask_overlay_all,
        active_hidden,
    }
}

/// The photo's overlay preferences with the selected mask's effective visibility.
pub(super) fn overlay(app: &mut LightcraftApp, id: PhotoId) -> Option<Arc<Overlay>> {
    let photo = key(app, id);
    let active_mask = (app.session.active() == Some(id)).then_some(app.session.active_mask).flatten();
    let state = overlay_state(app, id, active_mask);
    app.caches.masking.read_overlay(&app.session, photo, state)
}

/// The selected mask's brush preferences in panel units.
pub(super) fn brush(app: &mut LightcraftApp, id: PhotoId) -> Option<Arc<Brush>> {
    if app.session.active() != Some(id) {
        return None;
    }
    let mask = app.session.active_mask?;
    let photo = key(app, id);
    let owner = BrushOwner { photo, mask };
    let state = BrushState {
        size: app.ui.brush_size,
        feather: app.ui.brush_feather,
        flow: app.ui.brush_flow,
        density: app.ui.brush_density,
        auto_mask: app.ui.brush_auto_mask,
        pressure: app.ui.brush_pressure,
        erase: app.ui.brush_erase,
        workspace: app.ui.presentation().workspace_controls,
    };
    app.caches.masking.read_brush(&app.session, owner, state)
}

pub(super) fn note_focus(ctx: &egui::Context, roots: impl IntoIterator<Item = egui::Id>) {
    for root in roots {
        crate::widgets::note_slider_focus(ctx, root);
    }
}

fn run_command(app: &mut LightcraftApp, ctx: &egui::Context, command: runtime::Command, object_box: bool) -> bool {
    let (id, params) = command;
    match app.run_typed(id, params) {
        Ok(_) => true,
        Err(error) => {
            if object_box {
                app.ai_error(ctx, error, Some(("object", "new")));
            } else if error.message != "The editing target has changed" {
                app.ui.status = error.message;
            }
            false
        }
    }
}

fn execute(app: &mut LightcraftApp, ctx: &egui::Context, action: &AdjustmentAction, object_box: bool) -> Result<bool, String> {
    let command = runtime::command(&app.session, action)?;
    Ok(command.is_some_and(|command| run_command(app, ctx, command, object_box)))
}

fn object_for(mask: u32, target: EditTarget) -> Object {
    match target {
        EditTarget::Adjustment(_) => Object::Mask(mask),
        EditTarget::ComponentScalar { component, .. } | EditTarget::RadialFeather { component } => Object::Component(mask, component),
    }
}

fn lease(app: &LightcraftApp, photo: PhotoRef, object: Object, control: &str, require_live: bool, require_current: bool) -> Option<Gesture> {
    let gesture = app.caches.parameter_drag.as_ref()?;
    if gesture.control != control || gesture.target.photo != photo || gesture.target.object != object {
        return None;
    }
    if require_live && !edit_runtime::owns(&app.session, gesture) {
        return None;
    }
    if require_current && !edit_runtime::current(&app.session, gesture.target, app.ui.eye) {
        return None;
    }
    Some(gesture.clone())
}

fn clear_lease(app: &mut LightcraftApp, gesture: &Gesture) {
    if app.caches.parameter_drag.as_ref().is_some_and(|g| g.serial == gesture.serial && g.control == gesture.control) {
        app.caches.parameter_drag = None;
        if app.ui.dragging_control.as_deref() == Some(gesture.control.as_str()) {
            app.ui.dragging_control = None;
        }
    }
}

fn begin_lease(app: &mut LightcraftApp, ctx: &egui::Context, photo: PhotoRef, object: Object, control: &str, action: &AdjustmentAction) -> bool {
    let Ok(Some(command)) = runtime::command(&app.session, action) else { return false };
    if !run_command(app, ctx, command, false) {
        return false;
    }
    let Some(serial) = app.session.interaction_serial() else { return false };
    app.caches.parameter_drag = Some(Gesture { target: Target { photo, object }, control: control.to_owned(), serial });
    app.ui.dragging_control = Some(control.to_owned());
    true
}

fn apply_edit(app: &mut LightcraftApp, ctx: &egui::Context, mut edit: AdjustmentEdit) {
    let object = object_for(edit.mask, edit.target);
    match edit.event {
        EditEvent::Begin { .. } => {
            let action = AdjustmentAction::Edit(edit.clone());
            begin_lease(app, ctx, edit.photo, object, &edit.control, &action);
        }
        EditEvent::End | EditEvent::Cancel | EditEvent::Retire { .. } => {
            let Some(gesture) = lease(app, edit.photo, object, &edit.control, false, false) else { return };
            edit.interaction = Some(gesture.serial);
            let action = AdjustmentAction::Edit(edit);
            let _ = runtime::command(&app.session, &action).map(|command| {
                if let Some(command) = command {
                    run_command(app, ctx, command, false);
                }
            });
            clear_lease(app, &gesture);
        }
        _ => {
            let needs_lease = matches!(edit.event, EditEvent::Live { .. }) || edit.live || edit.interaction.is_some();
            if needs_lease {
                let Some(gesture) = lease(app, edit.photo, object, &edit.control, true, true) else { return };
                edit.live = true;
                edit.interaction = Some(gesture.serial);
            }
            let action = AdjustmentAction::Edit(edit);
            match runtime::command(&app.session, &action) {
                Ok(Some(command)) => {
                    run_command(app, ctx, command, false);
                }
                Ok(None) => {}
                Err(error) if !needs_lease && error != "The editing target has changed" => app.ui.status = error,
                Err(_) => {}
            }
        }
    }
}

fn apply_range(app: &mut LightcraftApp, ctx: &egui::Context, mut edit: RangeEdit) {
    let object = Object::Component(edit.mask, edit.component);
    match edit.event {
        RangeEvent::Begin { .. } => {
            let action = AdjustmentAction::Range(edit.clone());
            begin_lease(app, ctx, edit.photo, object, &edit.control, &action);
        }
        RangeEvent::End | RangeEvent::Cancel => {
            let Some(gesture) = lease(app, edit.photo, object, &edit.control, false, false) else { return };
            edit.interaction = Some(gesture.serial);
            let action = AdjustmentAction::Range(edit);
            let _ = runtime::command(&app.session, &action).map(|command| {
                if let Some(command) = command {
                    run_command(app, ctx, command, false);
                }
            });
            clear_lease(app, &gesture);
        }
        RangeEvent::SetLuminance { .. } | RangeEvent::SetDepth { .. } => {
            let Some(gesture) = lease(app, edit.photo, object, &edit.control, true, true) else { return };
            edit.interaction = Some(gesture.serial);
            let action = AdjustmentAction::Range(edit);
            if let Ok(Some(command)) = runtime::command(&app.session, &action) {
                run_command(app, ctx, command, false);
            }
        }
        event => {
            let object_box = matches!(event, RangeEvent::SetObjectBounds { .. });
            let action = AdjustmentAction::Range(edit);
            match runtime::command(&app.session, &action) {
                Ok(Some(command)) => {
                    run_command(app, ctx, command, object_box);
                }
                Ok(None) => {}
                Err(error) if error != "The editing target has changed" => app.ui.status = error,
                Err(_) => {}
            }
        }
    }
}

fn apply_action(app: &mut LightcraftApp, ctx: &egui::Context, action: AdjustmentAction) {
    match action {
        AdjustmentAction::Edit(edit) => apply_edit(app, ctx, edit),
        AdjustmentAction::Range(edit) => apply_range(app, ctx, edit),
        AdjustmentAction::SetColorPicking { photo, mask, component, on } => {
            let action = AdjustmentAction::SetColorPicking { photo, mask, component, on };
            if execute(app, ctx, &action, false).is_err() {
                return;
            }
            if on {
                app.ui.tool = "colorRange".into();
                if app.ui.presentation().workspace_controls
                    && app.session.active_mask == Some(mask)
                    && let Some(active) = app.session.active()
                {
                    app.ui.mask_focus = Some((active, mask, component));
                }
            } else if app.ui.tool == "colorRange" {
                app.ui.tool.clear();
            }
        }
        AdjustmentAction::SetLuminanceMap { photo, on } => {
            let action = AdjustmentAction::SetLuminanceMap { photo, on };
            if execute(app, ctx, &action, false).is_err() {
                return;
            }
            if on {
                app.ui.luminance_map_restore = Some((app.ui.mask_overlay, app.ui.mask_overlay_mode.clone()));
                app.ui.mask_overlay = true;
                app.ui.mask_overlay_mode = "colorOnBw".into();
            } else {
                let (overlay, mode) = app.ui.luminance_map_restore.take().unwrap_or((false, "color".into()));
                app.ui.mask_overlay = overlay;
                app.ui.mask_overlay_mode = if mode == "colorOnBw" { "color".into() } else { mode };
            }
        }
        AdjustmentAction::SetDepthMap { photo, on } => {
            let action = AdjustmentAction::SetDepthMap { photo, on };
            let _ = execute(app, ctx, &action, false);
        }
        AdjustmentAction::ToggleLensBlurFolded { photo, mask } => {
            let action = AdjustmentAction::ToggleLensBlurFolded { photo, mask };
            if execute(app, ctx, &action, false).is_ok() {
                app.ui.toggle_folded("maskLensBlur");
            }
        }
        AdjustmentAction::SetLensBlurEnabled { photo, mask, on } => {
            let action = AdjustmentAction::SetLensBlurEnabled { photo, mask, on };
            let _ = execute(app, ctx, &action, false);
        }
        AdjustmentAction::SetLensBlurOutside { photo, mask, outside } => {
            let action = AdjustmentAction::SetLensBlurOutside { photo, mask, outside };
            let _ = execute(app, ctx, &action, false);
        }
        AdjustmentAction::InvertMask { photo, mask } => {
            let action = AdjustmentAction::InvertMask { photo, mask };
            let _ = execute(app, ctx, &action, false);
        }
        AdjustmentAction::DeleteMask { photo, mask } => {
            let action = AdjustmentAction::DeleteMask { photo, mask };
            let active = app.session.active();
            if execute(app, ctx, &action, false).is_ok()
                && let Some(active) = active
                && app.session.active() == Some(active)
            {
                app.ui.mask_overlay_hidden.retain(|entry| *entry != (active, mask));
            }
        }
    }
}

pub(super) fn apply_adjustments(app: &mut LightcraftApp, ctx: &egui::Context, actions: Vec<AdjustmentAction>) {
    for action in actions {
        apply_action(app, ctx, action);
    }
}

pub(super) fn apply_overlay(app: &mut LightcraftApp, ctx: &egui::Context, actions: Vec<OverlayAction>) {
    for action in actions {
        match runtime::overlay_command(&app.session, &action) {
            Ok(Some(command)) => {
                run_command(app, ctx, command, false);
            }
            Ok(None) => {
                if let OverlayAction::SetOpacity { value, .. } = action
                    && value.is_finite()
                {
                    app.ui.mask_overlay_opacity = value.clamp(0.0, 100.0) as f32;
                }
            }
            Err(_) => {}
        }
    }
}

pub(super) fn apply_brush(app: &mut LightcraftApp, _ctx: &egui::Context, actions: Vec<BrushAction>) {
    for action in actions {
        if runtime::brush_command(&app.session, &action).is_err() {
            continue;
        }
        match action {
            BrushAction::SetField { field, value, .. } => {
                if !value.is_finite() {
                    continue;
                }
                let spec = field.spec();
                let value = value.clamp(spec.min, spec.max);
                let value = runtime::brush_value(field, value);
                match field {
                    lightcraft_workspace_api::masking::BrushField::Size => app.ui.brush_size = value,
                    lightcraft_workspace_api::masking::BrushField::Feather => app.ui.brush_feather = value,
                    lightcraft_workspace_api::masking::BrushField::Flow => app.ui.brush_flow = value,
                    lightcraft_workspace_api::masking::BrushField::Density => app.ui.brush_density = value,
                }
            }
            BrushAction::SetAutoMask { on, .. } => app.ui.brush_auto_mask = on,
            BrushAction::SetPressure { on, .. } => app.ui.brush_pressure = on,
            BrushAction::SetMode { erase, .. } => app.ui.brush_erase = erase,
        }
    }
}
