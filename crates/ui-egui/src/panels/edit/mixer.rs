//! Thin adapter between the Edit panel session and the independent Color Mixer view.
use std::sync::Arc;

use lightcraft_catalog::PhotoId;
use lightcraft_workspace_api::mixer::{Action, Adjust, Band, Group, SPOKEN, Tab, Tool};
use lightcraft_workspace_runtime::{mixer as runtime, photos};
use lightcraft_workspace_ui::{basic, labels::Labels, mixer as view};

use crate::LightcraftApp;

#[cfg(test)]
use crate::widgets::BAND_COLORS;
#[cfg(test)]
use egui::{Color32, vec2};
#[cfg(test)]
use lightcraft_develop::DevelopSettings;
#[cfg(test)]
use lightcraft_workspace_api::PhotoRef;
#[cfg(test)]
use serde_json::json;

// ------------------------------------------------------------------------------ colour mixer

/// The Color Mixer's tabs (Mixer | Point Color), the Mixer's Adjust choice (HSL | Color) and the
/// HSL groups (Hue | Saturation | Luminance | All), as (label, key).
pub(crate) const MIXER_TABS: [(&str, &str); 2] = [("Mixer", "mixer"), ("Point Color", "point")];
pub(crate) const MIXER_ADJUST: [(&str, &str); 2] = [("HSL", "hsl"), ("Color", "color")];
pub(crate) const MIXER_GROUPS: [(&str, &str); 4] = [("Hue", "hue"), ("Saturation", "sat"), ("Luminance", "lum"), ("All", "all")];

fn keys() -> impl Iterator<Item = &'static str> {
    view::KEYS
        .iter()
        .copied()
        .chain(SPOKEN.iter().flatten().copied())
        .chain(basic::KEYS.iter().copied())
        .chain(lightcraft_develop::controls::in_section(lightcraft_develop::Section::Mixer).map(|spec| spec.label))
        .chain(lightcraft_develop::controls::in_section(lightcraft_develop::Section::BwMix).map(|spec| spec.label))
        .chain(
            lightcraft_develop::controls::INDEXED
                .iter()
                .filter(|spec| spec.section == lightcraft_develop::Section::PointColor)
                .map(|spec| spec.label),
        )
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    crate::panels::edit::words(ctx, "workspace-mixer-words", keys())
}

/// A Color Mixer targeted adjustment or Point Color picker whose control the current layout no
/// longer shows is put down, so a click on the photo cannot edit a hidden control.
pub(crate) fn drop_hidden_mixer_tool(app: &mut LightcraftApp) {
    let Some(tool) = Tool::from_name(&app.ui.tool) else { return };
    let bw = app.runtime().active_photo_id().and_then(|id| app.runtime().session().develop_of(id)).is_some_and(|d| runtime::is_bw(&d));
    let shown = runtime::tool_visible(
        bw,
        Tab::from_key(&app.ui.mixer_tab).unwrap_or(Tab::Mixer),
        Adjust::from_key(&app.ui.mixer_adjust).unwrap_or(Adjust::Hsl),
        Group::from_key(&app.ui.mixer_group).unwrap_or(Group::Hue),
        tool,
    );
    if !shown {
        app.ui.tool.clear();
    }
}

fn state(app: &LightcraftApp) -> runtime::State {
    runtime::State {
        tab: Tab::from_key(&app.ui.mixer_tab).unwrap_or(Tab::Mixer),
        adjust: Adjust::from_key(&app.ui.mixer_adjust).unwrap_or(Adjust::Hsl),
        group: Group::from_key(&app.ui.mixer_group).unwrap_or(Group::Hue),
        band: Band::from_key(&app.ui.mixer_mode).unwrap_or(Band::Red),
        point_color: app.ui.point_color,
        tool: Tool::from_name(&app.ui.tool),
        visualize_range: app.ui.point_color_visualize,
    }
}

fn clamp_point_color(app: &mut LightcraftApp, id: PhotoId) {
    if let Some(d) = app.runtime().session().develop_of(id)
        && !d.point_colors.is_empty()
    {
        app.ui.point_color = app.ui.point_color.min(d.point_colors.len() - 1);
    }
}

fn run_action(app: &mut LightcraftApp, ctx: &egui::Context, action: Action) {
    let command = match runtime::command(app.runtime().session(), &action) {
        Ok(command) => command,
        Err(e) => {
            app.ui.status = e;
            return;
        }
    };
    if let Some((id, params)) = command
        && let Err(e) = app.run(id, params)
    {
        app.ui.status = e;
        return;
    }
    match action {
        Action::SetTab { tab, .. } => app.ui.mixer_tab = tab.key().to_owned(),
        Action::SetAdjust { adjust, .. } => app.ui.mixer_adjust = adjust.key().to_owned(),
        Action::SetGroup { group, .. } => app.ui.mixer_group = group.key().to_owned(),
        Action::SetBand { band, .. } => app.ui.mixer_mode = band.key().to_owned(),
        Action::SelectPointColor { index, .. } => app.ui.point_color = index,
        Action::ToggleTargeted { targeted, .. } => {
            let name = Tool::Targeted(targeted).name();
            let active = app.ui.tool == name;
            super::curve::set_tat(app, ctx, name, active);
        }
        Action::TogglePointColorPicker { .. } => {
            app.ui.tool = if app.ui.tool == Tool::PointColor.name() { String::new() } else { Tool::PointColor.name().to_owned() };
        }
        Action::SetVisualizeRange { on, .. } => app.ui.point_color_visualize = on,
        Action::AutoBwMix { .. } | Action::DeletePointColor { .. } => {}
    }
    drop_hidden_mixer_tool(app);
}

fn show_actions(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    model: &lightcraft_workspace_api::mixer::Mixer,
    rows: Vec<basic::Placed>,
    actions: Vec<Action>,
    text: &Labels,
    realize: bool,
) {
    for placed in rows {
        let Some(s) = model.scalars.get(placed.index) else { continue };
        super::basic::apply_placed(app, ui, model.photo, s, placed, text);
    }
    if realize {
        let ctx = ui.ctx().clone();
        for action in actions {
            run_action(app, &ctx, action);
        }
    }
}

/// Complete Color Mixer / Point Color section in the panel's original order and margins.
pub(super) fn mixer(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let realize = !lightcraft_workspace_ui::form::measuring(ui);
    if realize {
        drop_hidden_mixer_tool(app);
        clamp_point_color(app, id);
    }
    let photo = photos::key(app.runtime().session(), id);
    let state = state(app);
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.mixer.read(runtime.session(), photo, state)
    };
    let Some(model) = model else { return };
    let ctx = ui.ctx().clone();
    let text = words(&ctx);
    let scope = crate::workspace::parameter_scope(ui, egui::Id::unique(photo));
    let instrument = crate::workspace::in_workspace(ui.ctx());
    let shown = view::show(ui, &model, scope, instrument, &text, crate::widgets::text_field::options(&ctx));
    show_actions(app, ui, &model, shown.rows, shown.actions, &text, realize);
    if realize {
        clamp_point_color(app, id);
    }
}

// ------------------------------------------------------------------------------ point color

/// Display colour of an OkLCh sample, matching the runtime's sRGB conversion.
#[cfg(test)]
fn oklch_color(l: f64, c: f64, h_deg: f64) -> Color32 {
    let [r, g, b] = runtime::oklch_color(l, c, h_deg);
    Color32::from_rgb(r, g, b)
}

/// Preserve the already quantized display colour: SDK Srgba is encoded, not linear.
#[cfg(test)]
fn point_color_srgb(color: Color32) -> craft::theme::Srgba {
    craft::theme::Srgba::rgb(color.r() as f32 / 255.0, color.g() as f32 / 255.0, color.b() as f32 / 255.0)
}

#[cfg(test)]
fn point_color_swatches(ui: &mut egui::Ui, colors: &[Color32], selected: usize) -> Option<usize> {
    let rgb: Vec<[u8; 3]> = colors.iter().map(|color| [color.r(), color.g(), color.b()]).collect();
    let text = words(ui.ctx());
    view::swatches(ui, PhotoRef { library: 0, id: 0 }, &rgb, selected, &text)
}

#[cfg(test)]
fn point_color_visualize(ui: &mut egui::Ui, value: &mut bool) {
    let text = words(ui.ctx());
    if let Some(on) = view::visualize(ui, PhotoRef { library: 0, id: 0 }, *value, &text) {
        *value = on;
    }
}

/// Legacy Point Color-only entry for the existing control tests.
#[cfg(test)]
fn point_color(app: &mut LightcraftApp, ui: &mut egui::Ui, _d: &DevelopSettings) {
    let Some(id) = app.session.active() else { return };
    let realize = !lightcraft_workspace_ui::form::measuring(ui);
    if realize {
        clamp_point_color(app, id);
    }
    let photo = photos::key(&app.session, id);
    let mut state = state(app);
    state.tab = Tab::Point;
    let Some(model) = app.caches.mixer.read(&app.session, photo, state) else { return };
    let ctx = ui.ctx().clone();
    let text = words(&ctx);
    let scope = crate::workspace::parameter_scope(ui, egui::Id::unique(photo));
    let shown = view::show_point_color(ui, &model, scope, &text, crate::widgets::text_field::options(&ctx));
    show_actions(app, ui, &model, shown.rows, shown.actions, &text, realize);
    if realize {
        clamp_point_color(app, id);
    }
}

#[cfg(test)]
#[path = "point_color_controls_tests.rs"]
mod point_color_controls_tests;

#[cfg(test)]
#[path = "mixer_band_flow_tests.rs"]
mod mixer_band_flow_tests;
