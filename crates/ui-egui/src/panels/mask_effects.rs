//! Host adapter for the independent Mask Effect Preset surfaces.
//!
//! Models and command mapping live in the workspace crates; this module only translates labels,
//! runs registered commands through `LightcraftApp`, and bridges the host dialog state.
use std::sync::Arc;

use lightcraft_develop::Mask;
use lightcraft_engine::cmd::mask_effects::MaskEffect;
use lightcraft_workspace_api::mask_effects::{self as api, EffectMenuAction, ManageEffectsAction, SaveEffectRequest};
use lightcraft_workspace_runtime::{mask_effects as runtime, photos};
use lightcraft_workspace_ui::{labels::Labels, mask_effects as view};
use serde_json::{Value, json};

use crate::LightcraftApp;
use crate::state::Dialog;
#[cfg(test)]
use egui::vec2;

/// A slider's label in the effect lists (the colour tint's hue and saturation are one "Color").
pub fn field_label(k: &str) -> &'static str {
    api::field_label(k)
}

/// "Exposure +0.50 · Clarity −20" — what an effect sets, for the lists.
pub fn summary(effect: &MaskEffect) -> String {
    let parts = runtime::summary_parts(effect);
    api::format_summary(&parts, |label| crate::i18n::tr(label).to_owned())
}

/// An effect's name as shown: runs of spaces collapsed.
pub fn display_name(name: &str) -> String {
    api::display_name(name)
}

/// Translated strings for the independent mask-effect views, cached per UI language.
fn words(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("workspace-mask-effects-words");
    if let Some((_, text)) = ctx.data(|data| data.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return text;
    }
    let text = Arc::new(Labels::new(view::KEYS.iter().copied().map(|key| {
        let value = match key {
            "Update “{name}” with Current Settings" => {
                crate::i18n::tr_format!("Update “{name}” with Current Settings", name = "{name}")
            }
            "Apply to “{mask}” on Selected Photos" => {
                crate::i18n::tr_format!("Apply to “{mask}” on Selected Photos", mask = "{mask}")
            }
            "{n} preset{}" => crate::i18n::tr_format!("{n} preset{}", "{}", n = "{n}"),
            "Delete {n} effect preset{}? This can't be undone." => {
                crate::i18n::tr_format!("Delete {n} effect preset{}? This can't be undone.", "{}", n = "{n}")
            }
            " · kept, not applied: {}" => crate::i18n::tr_format!(" · kept, not applied: {}", "{}"),
            "Effect: {name}" => crate::i18n::tr_format!("Effect: {name}", name = "{name}"),
            _ => crate::i18n::tr(key).to_owned(),
        };
        (key, value)
    })));
    ctx.data_mut(|data| data.insert_temp(id, (language, text.clone())));
    text
}

fn capabilities(app: &LightcraftApp) -> runtime::Capabilities {
    runtime::Capabilities { can_import: app.services.pick_preset_files.is_some(), can_export: app.services.save_preset_file.is_some() }
}

/// Apply an effect to `mask` (and take the brush settings it carries).
pub fn apply(app: &mut LightcraftApp, ctx: &egui::Context, name: &str, params: Value) {
    let mut p = params;
    p["name"] = json!(name);
    match app.run("mask.applyEffect", p) {
        Ok(v) => take_brush(app, &v["brush"]),
        Err(e) => app.toast_error(ctx, e),
    }
}

/// Take the brush settings an applied effect carries (size, feather, flow, density, Auto Mask),
/// each clamped to its slider's range; settings it doesn't carry stay as they are.
fn take_brush(app: &mut LightcraftApp, b: &Value) {
    let Some(b) = b.as_object() else { return };
    let f = |k: &str| b.get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
    if let Some(v) = f("size") {
        app.ui.brush_size = (v as f32).clamp(0.002, 0.5);
    }
    if let Some(v) = f("feather") {
        app.ui.brush_feather = (v as f32).clamp(0.0, 100.0);
    }
    if let Some(v) = f("flow") {
        app.ui.brush_flow = (v as f32).clamp(1.0, 100.0);
    }
    if let Some(v) = f("density") {
        app.ui.brush_density = (v as f32).clamp(1.0, 100.0);
    }
    if let Some(v) = b.get("auto_mask").and_then(Value::as_bool) {
        app.ui.brush_auto_mask = v;
    }
}

/// Open the New Effect Preset dialog for the selected mask.
pub fn open_save(app: &mut LightcraftApp) {
    let fields = app.caches.mask_effects.read_save(app.runtime().session()).all_fields();
    let brush = app.ui.tool == "brush";
    app.ui.dialog = Some(Dialog::SaveEffect { name: String::new(), group: String::new(), fields, amount: false, brush });
}

/// Open the Manage Effect Presets window.
pub fn open_manage(app: &mut LightcraftApp) {
    app.ui.dialog =
        Some(Dialog::ManageEffects { search: String::new(), selected: Vec::new(), rename: None, confirm_delete: false, new_group: String::new() });
}

fn apply_hover_preview(app: &mut LightcraftApp, model: &api::EffectMenuModel, name: &str) {
    let Some(preview) = runtime::hover_preview(app.runtime().session(), model.photo, model.mask, name) else { return };
    app.hover_preview =
        Some(crate::HoverPreview { label: crate::i18n::tr_format!("Effect: {name}", name = preview.display_name), settings: preview.settings });
}

fn run_menu_action(app: &mut LightcraftApp, ctx: &egui::Context, model: &api::EffectMenuModel, action: EffectMenuAction) {
    if let EffectMenuAction::HoverPreview { name } = &action {
        apply_hover_preview(app, model, name);
        return;
    }
    let apply = matches!(action, EffectMenuAction::Apply { .. });
    match runtime::menu_commands(app.runtime().session(), model, &action) {
        Ok(commands) if commands.is_empty() => match action {
            EffectMenuAction::OpenSave => open_save(app),
            EffectMenuAction::OpenManage => open_manage(app),
            EffectMenuAction::RenamePrompt { name } => {
                crate::panels::dialogs::prompt(app, "Rename Effect Preset", "Preset name", &name, "mask.renameEffect", json!({"name": name}), "to");
            }
            EffectMenuAction::NewGroupPrompt { names } => {
                let params = json!({"names": names});
                crate::panels::dialogs::prompt(app, "New Effect Group", "Group name", "", "mask.setEffectGroup", params, "group");
            }
            EffectMenuAction::ConfirmDelete { names } => {
                app.ui.dialog = Some(Dialog::DeleteEffects { names });
            }
            _ => {}
        },
        Ok(commands) => {
            for (id, params) in commands {
                match app.run(id, params) {
                    Ok(value) => {
                        if id == "mask.applyEffect" {
                            take_brush(app, &value["brush"]);
                        }
                    }
                    Err(error) if apply => app.toast_error(ctx, error),
                    Err(_) => {}
                }
            }
        }
        Err(error) if apply => app.toast_error(ctx, error),
        Err(_) => {}
    }
}

/// The Effect menu above the mask's sliders.
pub fn effect_row(app: &mut LightcraftApp, ui: &mut egui::Ui, mask: &Mask) {
    let Some(active) = app.runtime().active_photo_id() else { return };
    let photo = photos::key(app.runtime().session(), active);
    let caps = capabilities(app);
    let Some(model) = app.caches.mask_effects.read_menu(app.runtime().session(), photo, mask.id, caps) else { return };
    let text = words(ui.ctx());
    let emitted = view::effect_row(ui, &model, &text);
    for action in emitted.actions {
        run_menu_action(app, ui.ctx(), &model, action);
    }
}

/// How wide the New Effect Preset dialog's body is.
pub const SAVE_BODY_WIDTH: f32 = view::SAVE_BODY_WIDTH;

/// The New Effect Preset dialog's body.
pub fn save_body(
    app: &LightcraftApp,
    ui: &mut egui::Ui,
    name: &mut String,
    group: &mut String,
    fields: &mut Vec<String>,
    amount: &mut bool,
    brush: &mut bool,
) -> bool {
    let model = app.caches.mask_effects.read_save(app.runtime().session());
    let text = words(ui.ctx());
    let out = view::save_body(ui, &model, view::SaveDraft { name, group, fields, amount, brush }, &text);
    #[cfg(test)]
    if let Some(probe) = out.popover.as_ref() {
        let ctx = ui.ctx();
        let family: Vec<_> = craft::ui::runtime::overlay::family(ctx, egui::Id::unique("lightcraft.save-effect"))
            .into_iter()
            .filter_map(|id| craft::ui::runtime::overlay::entry(ctx, id))
            .map(|entry| {
                json!({
                    "id": format!("{:?}", entry.id),
                    "rank": format!("{:?}", entry.rank),
                    "exiting": entry.exiting,
                })
            })
            .collect();
        let buttons: Vec<_> = probe
            .options
            .iter()
            .map(|(label, response)| {
                let point = response.rect.center();
                json!({
                    "label": label,
                    "id": format!("{:?}", response.id),
                    "enabledWhenDrawn": response.enabled(),
                    "senseWhenDrawn": format!("{:?}", response.sense),
                    "rect": [response.rect.min.x, response.rect.min.y, response.rect.max.x, response.rect.max.y],
                    "layerWhenDrawn": format!("{:?}", response.layer_id),
                    "cachedLayerAtInterior": format!("{:?}", ctx.layer_id_at(point)),
                    "lastPassShapesAtInterior": format!("{:?}", craft::ui::runtime::pointer::shapes_at(ctx, point)),
                })
            })
            .collect();
        let receipt = json!({
            "frameAtShow": ctx.cumulative_frame_nr(),
            "passAtShow": ctx.cumulative_pass_nr(),
            "phase": "immediately-after-Popover-show-within-draw",
            "popoverId": format!("{:?}", probe.output.response.id),
            "outputOpen": probe.output.open,
            "outputClosed": format!("{:?}", probe.output.closed),
            "bindingAfterShow": probe.binding_after_show,
            "bodyRan": probe.body_ran,
            "familyAtShow": family,
            "actualOptionResponses": buttons,
        });
        if probe.output.closed.is_some() {
            println!("SAVE_EFFECT_POPOVER_CLOSE_OUTPUT {receipt}");
        }
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique("save-effect-popup-frame-provenance"), receipt));
    }
    out.submitted
}

/// Save from the New Effect Preset dialog.
pub fn save_confirm(app: &mut LightcraftApp, name: &str, group: &str, fields: &[String], amount: bool, brush: bool) -> Result<Value, String> {
    let model = app.caches.mask_effects.read_save(app.runtime().session());
    let request = SaveEffectRequest {
        name: name.to_owned(),
        group: group.to_owned(),
        fields: fields.to_vec(),
        amount,
        brush: brush.then_some(api::EffectBrush {
            size: app.ui.brush_size,
            feather: app.ui.brush_feather,
            flow: app.ui.brush_flow,
            density: app.ui.brush_density,
            auto_mask: app.ui.brush_auto_mask,
        }),
    };
    match runtime::save_command(app.runtime().session(), &model, &request) {
        Ok((id, params)) => app.run(id, params),
        Err(error) => Err(crate::i18n::tr(error.message_key()).to_owned()),
    }
}

fn run_manage_action(
    app: &mut LightcraftApp,
    ctx: &egui::Context,
    model: &api::ManageEffectsModel,
    action: ManageEffectsAction,
    selected: &mut Vec<String>,
) {
    let apply = matches!(action, ManageEffectsAction::Apply { .. });
    let rename = matches!(action, ManageEffectsAction::Rename { .. });
    let commands = match runtime::manage_commands(app.runtime().session(), model, &action) {
        Ok(commands) => commands,
        Err(error) => {
            if (apply || rename) && error != "The editing target has changed" && error != "Photo no longer available" {
                app.toast_error(ctx, error);
            }
            return;
        }
    };
    if let ManageEffectsAction::Select { names } = &action {
        *selected = names.clone();
        return;
    }
    for (id, params) in commands {
        match app.run(id, params) {
            Ok(value) => {
                if id == "mask.applyEffect" {
                    take_brush(app, &value["brush"]);
                } else if id == "mask.duplicateEffect" {
                    if let Some(copy) = value["name"].as_str() {
                        *selected = vec![copy.to_owned()];
                    }
                } else if id == "mask.renameEffect"
                    && let ManageEffectsAction::Rename { to, .. } = &action
                {
                    *selected = vec![to.clone()];
                }
            }
            Err(error) if apply || rename => {
                if error != "The editing target has changed" && error != "Photo no longer available" {
                    app.toast_error(ctx, error);
                }
            }
            Err(_) => {}
        }
    }
    if let ManageEffectsAction::ConfirmDelete { .. } = action {
        selected.clear();
    }
}

/// The Manage Effect Presets window's body.
pub fn manage_body(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    search: &mut String,
    selected: &mut Vec<String>,
    rename: &mut Option<(String, String)>,
    confirm_delete: &mut bool,
    new_group: &mut String,
) {
    let model = app.caches.mask_effects.read_manage(app.runtime().session(), app.services.save_preset_file.is_some());
    let text = words(ui.ctx());
    let draft = view::ManageDraft { search, selected, rename, confirm_delete, new_group };
    let out = view::manage_body(ui, &model, draft, &text);
    if out.field_cancelled {
        crate::dialogs::field_escape_closes(ui);
    }
    for action in out.actions {
        run_manage_action(app, ui.ctx(), &model, action, selected);
    }
}

/// The distinct values, sorted.
fn distinct<'a>(values: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut v: Vec<&str> = values.collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// The toast after an import (`preset.import` / `mask.importEffects` result): how many effects,
/// in how many groups, and the settings they carry that LightCraft can't apply.
pub fn import_toast(v: &Value) -> String {
    let rows: Vec<&Value> = v["effects"].as_array().or_else(|| v["imported"].as_array()).into_iter().flatten().collect();
    let mut msg = imported_effects_message(rows.len());
    let groups = distinct(rows.iter().filter_map(|r| r["group"].as_str()).filter(|g| !g.is_empty()));
    if !groups.is_empty() {
        msg += &in_groups_message(groups.len());
    }
    let skipped = distinct(rows.iter().flat_map(|r| r["unmapped"].as_array().into_iter().flatten()).filter_map(Value::as_str));
    if !skipped.is_empty() {
        msg += &not_applied_message(&skipped);
    }
    msg
}

fn imported_effects_message(n: usize) -> String {
    crate::i18n::tr_format!("Imported {e} mask effect{} (Masking → Effect)", crate::i18n::plural_s(n), e = n)
}

fn in_groups_message(groups: usize) -> String {
    crate::i18n::tr_format!(" in {g} group{}", crate::i18n::plural_s(groups), g = groups)
}

fn not_applied_message(settings: &[&str]) -> String {
    crate::i18n::tr_format!(" — kept but not applied: {}", settings.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An effect preset saved with the brush carries its Density through the engine, and applying
    /// it restores it, as size, feather and flow (#4005).
    #[test]
    fn an_effect_carries_the_brush_density() {
        let services = crate::Services { png: None, ..Default::default() };
        let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), services);
        app.run("library.select", json!({"ids": [1]})).expect("a demo photo");
        app.run("mask.brushStroke", json!({"points": [[0.5, 0.5]]})).expect("a brush mask to save from");
        app.ui.brush_density = 35.0;
        save_confirm(&mut app, "Dense", "", &["exposure".to_string()], false, true).expect("saved");
        app.ui.brush_density = 100.0;
        let v = app.run("mask.applyEffect", json!({"name": "Dense"})).expect("applied");
        take_brush(&mut app, &v["brush"]);
        assert_eq!(app.ui.brush_density, 35.0);
        take_brush(&mut app, &json!({"density": 0.0}));
        assert_eq!(app.ui.brush_density, 1.0);
        take_brush(&mut app, &json!({"density": 150.0}));
        assert_eq!(app.ui.brush_density, 100.0);
    }
}

#[cfg(test)]
#[path = "save_effect_flow_tests.rs"]
mod save_effect_flow_tests;
