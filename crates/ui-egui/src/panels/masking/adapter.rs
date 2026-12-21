//! Host adapter between the installed Masking panel and the independent masking surfaces.
use std::sync::Arc;

use lightcraft_catalog::PhotoId;
use lightcraft_workspace_api::{
    PhotoRef,
    edit::{Gesture, Object, Target},
    masking::{
        AdjustmentAction, AdjustmentEdit, Adjustments, Brush, BrushAction, BrushOwner, BrushState, CreateAction, CreateKind, CreationModel,
        EditEvent, EditTarget, MaskKind, MaskStack, Overlay, OverlayAction, OverlayState, PeoplePicker, RangeEdit, RangeEvent, StackAction, Surface,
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
            "Duplicate \"{label}\"" => crate::i18n::tr_format!("Duplicate \"{label}\"", label = "{label}"),
            "Delete \"{label}\"" => crate::i18n::tr_format!("Delete \"{label}\"", label = "{label}"),
            "Delete \"{label}\" (and the mask)" => {
                crate::i18n::tr_format!("Delete \"{label}\" (and the mask)", label = "{label}")
            }
            "{n} components" => crate::i18n::tr_format!("{n} components", n = "{n}"),
            "Estimated coverage {percent}%" => {
                crate::i18n::tr_format!("Estimated coverage {percent}%", percent = "{percent}")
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
    photos::key(app.runtime().session(), id)
}

/// The active mask's adjustments, or the disabled empty preview when there is no active mask.
pub(super) fn adjustments(app: &mut LightcraftApp, id: PhotoId, mask: Option<u32>) -> Option<Arc<Adjustments>> {
    let photo = key(app, id);
    let (runtime, caches) = app.split_runtime_caches();
    match mask {
        Some(mask) => caches.masking.read(runtime.session(), photo, mask),
        None => caches.masking.read_empty(runtime.session(), photo),
    }
}

fn overlay_state(app: &LightcraftApp, id: PhotoId, active_mask: Option<u32>) -> OverlayState {
    let active_hidden =
        app.runtime().active_photo_id() == Some(id) && active_mask.is_some_and(|mask| app.ui.mask_overlay_hidden.contains(&(id, mask)));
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
    let active_mask = (app.runtime().active_photo_id() == Some(id)).then_some(app.runtime().session().active_mask).flatten();
    let state = overlay_state(app, id, active_mask);
    let (runtime, caches) = app.split_runtime_caches();
    caches.masking.read_overlay(runtime.session(), photo, state)
}

/// The selected mask's brush preferences in panel units.
pub(super) fn brush(app: &mut LightcraftApp, id: PhotoId) -> Option<Arc<Brush>> {
    if app.runtime().active_photo_id() != Some(id) {
        return None;
    }
    let mask = app.runtime().session().active_mask?;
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
    let (runtime, caches) = app.split_runtime_caches();
    caches.masking.read_brush(runtime.session(), owner, state)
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
    let command = runtime::command(app.runtime().session(), action)?;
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
    if require_live && !edit_runtime::owns(app.runtime().session(), gesture) {
        return None;
    }
    if require_current && !edit_runtime::current(app.runtime().session(), gesture.target, app.ui.eye) {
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
    let Ok(Some(command)) = runtime::command(app.runtime().session(), action) else { return false };
    if !run_command(app, ctx, command, false) {
        return false;
    }
    let Some(serial) = app.runtime().interaction_serial() else { return false };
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
            let _ = runtime::command(app.runtime().session(), &action).map(|command| {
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
            match runtime::command(app.runtime().session(), &action) {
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
            let _ = runtime::command(app.runtime().session(), &action).map(|command| {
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
            if let Ok(Some(command)) = runtime::command(app.runtime().session(), &action) {
                run_command(app, ctx, command, false);
            }
        }
        event => {
            let object_box = matches!(event, RangeEvent::SetObjectBounds { .. });
            let action = AdjustmentAction::Range(edit);
            match runtime::command(app.runtime().session(), &action) {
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
                    && app.runtime().session().active_mask == Some(mask)
                    && let Some(active) = app.runtime().active_photo_id()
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
            let active = app.runtime().active_photo_id();
            if execute(app, ctx, &action, false).is_ok()
                && let Some(active) = active
                && app.runtime().active_photo_id() == Some(active)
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
        match runtime::overlay_command(app.runtime().session(), &action) {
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
        if runtime::brush_command(app.runtime().session(), &action).is_err() {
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

pub(super) fn stack(app: &mut LightcraftApp, id: PhotoId) -> Option<Arc<MaskStack>> {
    let photo = key(app, id);
    let (runtime, caches) = app.split_runtime_caches();
    caches.masking.read_stack(runtime.session(), photo)
}

pub(super) fn creation(app: &mut LightcraftApp, id: PhotoId, workspace: bool) -> Option<Arc<CreationModel>> {
    let photo = key(app, id);
    runtime::read_creation(app.runtime().session(), photo, app.ui.detail_due.is_some(), app.ui.dialog.is_some(), workspace).map(Arc::new)
}

pub(super) fn people(app: &mut LightcraftApp) -> Option<Arc<PeoplePicker>> {
    let (runtime, caches) = app.split_runtime_caches();
    caches.masking.read_people(runtime.session())
}

fn focus_kind(app: &mut LightcraftApp, mask: u32, component: usize, kind: MaskKind) {
    app.ui.mask_focus = app.runtime().active_photo_id().map(|photo| (photo, mask, component));
    app.ui.tool = match kind {
        MaskKind::Brush => "brush",
        MaskKind::ColorRange => "colorRange",
        _ => "",
    }
    .into();
}

fn stale(error: &str) -> bool {
    matches!(error, "The editing target has changed" | "Photo no longer available")
}

/// Run the typed stack/component actions from the Classic list or Craftone browser.
pub(super) fn apply_stack(app: &mut LightcraftApp, ctx: &egui::Context, actions: Vec<StackAction>) {
    for action in actions {
        let command = match runtime::stack_command(app.runtime().session(), &action) {
            Ok(command) => command,
            Err(error) => {
                if !stale(&error) {
                    app.toast_error(ctx, error);
                }
                continue;
            }
        };
        let Some((id, params)) = command else {
            match action {
                StackAction::BeginRename { mask, name, .. } => app.ui.renaming_mask = Some((mask, name)),
                StackAction::BeginComponentRename { target, label } => {
                    app.ui.renaming_component = Some((target.mask, target.component, label));
                }
                StackAction::FocusComponent { mask, component, kind, .. } => focus_kind(app, mask, component, kind),
                StackAction::ClearFocus { .. } => {
                    app.ui.mask_focus = None;
                    app.ui.tool.clear();
                }
                _ => {}
            }
            continue;
        };
        let deleted = if let StackAction::Delete { photo, mask } = &action { Some((*photo, *mask)) } else { None };
        match app.run(id, params) {
            Ok(_) => {
                if let Some((photo, mask)) = deleted
                    && app.runtime().active_photo_id() == Some(PhotoId(photo.id))
                    && app.runtime().library_generation() == photo.library
                {
                    app.ui.mask_overlay_hidden.retain(|entry| *entry != (PhotoId(photo.id), mask));
                }
            }
            Err(error) if !stale(&error) => app.toast_error(ctx, error),
            Err(_) => {}
        }
    }
}

fn ai_then(kind: CreateKind, op: &str) -> Option<(&'static str, &str)> {
    match kind {
        CreateKind::Object => Some(("object", op)),
        CreateKind::Prompt => Some(("prompt", op)),
        CreateKind::People => Some(("people", op)),
        _ => None,
    }
}

fn toast_color_range(app: &mut LightcraftApp, ctx: &egui::Context) {
    app.toast(ctx, crate::i18n::tr("Click the photo to pick a colour · ⇧-click adds more"));
}

/// Run the typed creation, describe, people and highlight actions from the Masking views.
pub(super) fn apply_create(app: &mut LightcraftApp, ctx: &egui::Context, actions: Vec<CreateAction>) {
    for action in actions {
        let command = match runtime::create_command(app.runtime().session(), &action) {
            Ok(command) => command,
            Err(error) => {
                if !stale(&error) {
                    app.toast_error(ctx, error);
                }
                continue;
            }
        };
        match action {
            CreateAction::ClearPickedGradient { .. } => app.ui.tool.clear(),
            CreateAction::AddMask { kind, surface, .. } => {
                if kind == CreateKind::Highlights {
                    super::highlights::start(app, ctx, "new");
                    continue;
                }
                let Some((id, params)) = command else { continue };
                let ai = matches!(kind, CreateKind::Object | CreateKind::Prompt | CreateKind::People);
                let result = if ai { app.run_typed(id, params) } else { app.run(id, params).map_err(crate::CommandError::from) };
                match result {
                    Ok(_) => {
                        if kind == CreateKind::ColorRange
                            || (surface == Surface::Workspace && matches!(kind, CreateKind::Linear | CreateKind::Radial))
                        {
                            app.ui.tool = kind.key().into();
                        }
                        if kind == CreateKind::ColorRange {
                            toast_color_range(app, ctx);
                        }
                    }
                    Err(error) => {
                        if ai {
                            app.ai_error(ctx, error, ai_then(kind, "new"));
                        } else {
                            app.toast_error(ctx, error.to_string());
                        }
                    }
                }
            }
            CreateAction::AddComponent { kind, op, surface, .. } => {
                let Some((id, params)) = command else { continue };
                if surface == Surface::Classic && crate::panels::detail::gradient_tool(&app.ui.tool).is_some() {
                    // Any component choice that is not a gradient puts a picked gradient down.
                    app.ui.tool.clear();
                }
                let ai = matches!(kind, CreateKind::Object | CreateKind::Prompt | CreateKind::People);
                let result = if ai { app.run_typed(id, params) } else { app.run(id, params).map_err(crate::CommandError::from) };
                match result {
                    Ok(_) => {
                        if app.ui.presentation().workspace_controls
                            && let Some(active) = app.runtime().active_photo_id()
                            && let Some(develop) = app.runtime().session().develop_of(active)
                            && let Some(mask) = develop.masks.iter().find(|mask| Some(mask.id) == app.runtime().session().active_mask)
                            && let Some((index, component)) = mask.components.iter().enumerate().next_back()
                        {
                            super::focus_shape(app, mask.id, index, &component.shape);
                            if matches!(kind, CreateKind::Linear | CreateKind::Radial) {
                                app.ui.tool = kind.key().into();
                            }
                            if kind == CreateKind::ColorRange {
                                toast_color_range(app, ctx);
                            }
                        }
                    }
                    Err(error) => {
                        if ai {
                            app.ai_error(ctx, error, ai_then(kind, op.key()));
                        } else {
                            app.toast_error(ctx, error.to_string());
                        }
                    }
                }
            }
            CreateAction::StartGradient { .. } => {
                if let Some((id, params)) = command {
                    let _ = app.run(id, params);
                }
            }
            CreateAction::StartBrush { surface, .. } => {
                let Some((id, params)) = command else { continue };
                if surface == Surface::Workspace {
                    if let Err(error) = app.run(id, params) {
                        app.toast_error(ctx, error);
                    }
                } else {
                    let _ = app.run(id, params);
                }
            }
            CreateAction::BeginObject { op, .. } => {
                super::start_object(app, ctx, op.key());
            }
            CreateAction::BeginDescribe { op, .. } => {
                super::start_describe(app, op.key());
            }
            CreateAction::SubmitDescribe { op, .. } => {
                let Some((id, params)) = command else { continue };
                match app.run_typed(id, params) {
                    Ok(_) => app.ui.describe = None,
                    Err(error) => app.ai_error(ctx, error, Some(("prompt", op.key()))),
                }
            }
            CreateAction::FindPeople { .. } => {
                let Some((id, params)) = command else { continue };
                if let Err(error) = app.run_typed(id, params) {
                    app.ai_error(ctx, error, Some(("findPeople", "new")));
                }
            }
            CreateAction::CreatePeople { .. } => {
                let Some((id, params)) = command else { continue };
                if let Err(error) = app.run(id, params) {
                    app.toast_error(ctx, error);
                }
            }
            CreateAction::DismissPeople { .. } => {
                if let Some((id, params)) = command {
                    let _ = app.run(id, params);
                }
            }
            CreateAction::OpenSamDownload { .. } => app.offer_sam_download(None),
            CreateAction::BeginHighlights { op, .. } => super::highlights::start(app, ctx, op.key()),
            CreateAction::ApplyHighlights { .. } => {
                let Some((id, params)) = command else { continue };
                match app.run(id, params) {
                    Ok(_) => super::highlights::clear(ctx),
                    Err(error) => app.toast_error(ctx, error),
                }
            }
            CreateAction::CancelHighlights { .. } => {
                super::highlights::clear(ctx);
            }
        }
    }
}
