//! Host adapter for the classic top bar.
//!
//! Pure layout, snapshots and actions live in the workspace crates. This module keeps the
//! desktop window/title-bar hooks, native menu slot, theme/system state and command dispatch.

use egui::{Rect, pos2};
use lightcraft_workspace_api::topbar::{Action, AppearanceMode as ApiAppearanceMode, LayoutState, Snapshot};
use lightcraft_workspace_runtime::topbar as topbar_runtime;
use lightcraft_workspace_ui::{theme::Tokens, topbar as topbar_view};
use serde_json::json;

use super::workspace_text::HostText;
use crate::LightcraftApp;
use crate::icons::Icon;
use crate::widgets::{announce, register};

/// The id the top bar's whole rectangle is registered under (`LightcraftApp::widgets`); the desktop
/// host reads it to size the macOS window buttons to the bar.
pub use lightcraft_workspace_api::topbar::TITLEBAR_REGION;

fn api_rect(rect: Rect) -> lightcraft_workspace_api::geometry::Rect {
    lightcraft_workspace_api::geometry::Rect::new(rect.min.x, rect.min.y, rect.max.x, rect.max.y)
}

fn egui_rect(rect: lightcraft_workspace_api::geometry::Rect) -> Rect {
    Rect::from_min_max(pos2(rect.min_x, rect.min_y), pos2(rect.max_x, rect.max_y))
}

/// The bar doubles as the window's title bar: dragging its empty space moves the window and a
/// double-click acts as the system setting says. Made before the bar's widgets so they win the click.
fn window_handle(ui: &mut egui::Ui, bar: Rect) {
    register(ui, TITLEBAR_REGION, bar);
    let resp = craft_window::title_bar::empty_area(ui, bar);
    // A floating dock panel lying over the bar takes the press there, so the window may not move from under it (the
    // empty area asks egui's layers, which do not hold the framework's floating windows).
    if ui.ctx().pointer_hover_pos().is_some_and(|p| bar.contains(p) && crate::docking::floating_window_at(ui.ctx(), p)) {
        let pass = ui.ctx().cumulative_pass_nr();
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("title_bar_window_movable"), (pass, false)));
    }
    announce(&resp, crate::i18n::tr("Title bar"));
}

fn api_appearance(mode: crate::state::AppearanceMode) -> ApiAppearanceMode {
    match mode {
        crate::state::AppearanceMode::Auto => ApiAppearanceMode::Auto,
        crate::state::AppearanceMode::Light => ApiAppearanceMode::Light,
        crate::state::AppearanceMode::Dark => ApiAppearanceMode::Dark,
    }
}

fn layout_state(app: &LightcraftApp) -> LayoutState {
    LayoutState {
        integrated_titlebar: app.integrated_titlebar,
        fullscreen: app.window_is_fullscreen,
        workspace_controls: app.ui.presentation().workspace_controls,
        native_menu: app.native_menu,
        unsaved: app.runtime().session().unsaved().is_some(),
        menu_width: 0.0,
    }
}

fn runtime_state(app: &LightcraftApp, ui: &egui::Ui, focus_search: bool, menu_width: f32) -> topbar_runtime::State {
    let carrying = app.ui.dragging_photos.is_some() && ui.input(|input| input.pointer.primary_down());
    let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
    let import_shortcut =
        crate::shortcuts::shortcut_of(&app.ui.settings.keymap, "file.addPhotos").map(|shortcut| crate::menubar::shortcut_text(shortcut, mac));
    topbar_runtime::State {
        search: app.ui.search.clone(),
        focus_search,
        carrying,
        filter_bar: app.ui.filter_bar,
        integrated_titlebar: app.integrated_titlebar,
        fullscreen: app.window_is_fullscreen,
        workspace_controls: app.ui.presentation().workspace_controls,
        native_menu: app.native_menu,
        menu_width,
        left_panel: app.ui.left_panel,
        appearance: api_appearance(app.ui.settings.appearance_mode),
        favorite_themes: app.ui.settings.favorite_themes.clone(),
        selected_theme: app.ui.settings.theme(app.system_theme(ui.ctx())).id().to_owned(),
        import_shortcut,
    }
}

fn toasts_on_error(action: &Action) -> bool {
    matches!(action, Action::ToggleLeftPanel | Action::Discord | Action::KeyboardShortcuts | Action::Export | Action::ImportPhotos | Action::Activity)
}

fn apply_actions(app: &mut LightcraftApp, ctx: &egui::Context, snapshot: &Snapshot, actions: Vec<Action>) {
    for action in actions {
        if let Action::Search { text, .. } = &action {
            app.ui.search.clone_from(text);
        }
        let toast = toasts_on_error(&action);
        match topbar_runtime::command(app.runtime().session(), snapshot, &action) {
            Ok((id, params)) => {
                if let Err(error) = app.run(id, params)
                    && toast
                {
                    app.toast_error(ctx, error);
                }
            }
            Err(error) if toast => app.toast_error(ctx, error),
            Err(_) => {}
        }
    }
}

/// Draw the top bar: the titlebar drag area, the in-window menus when there is no native menu
/// bar, sidebar and back/forward buttons, the centred search field, the filter button with its
/// active count, and the right-side action icons.
pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    if crate::workspace::edges::top_hidden(&app.ui) {
        // Keep the traffic lights and a draggable region clear of the first shelf row.
        let native = app.integrated_titlebar && !app.window_is_fullscreen;
        let height = if native { 28. } else { crate::workspace::edges::RAIL };
        egui::Panel::top("workspace-top-edge").exact_size(height).frame(egui::Frame::NONE.fill(t.inset)).show(ui, |ui| {
            if app.integrated_titlebar {
                window_handle(ui, ui.max_rect());
            }
            crate::workspace::edges::top(app, ui, ui.max_rect());
        });
        return;
    }
    let base = layout_state(app);
    let (left, right) = base.margins();
    let sheet = app.integrated_titlebar && !app.window_is_fullscreen && app.ui.dialog.is_some();
    let slot = sheet.then(|| ui.ctx().layer_painter(ui.layer_id()).add(egui::Shape::Noop));
    let fill = if sheet { egui::Color32::TRANSPARENT } else { t.chrome };
    let panel = egui::Panel::top("top_bar")
        .exact_size(t.top_bar_h)
        .frame(egui::Frame::NONE.fill(fill).inner_margin(egui::Margin { left: left.round() as i8, right: right.round() as i8, top: 0, bottom: 0 }))
        .show(ui, |ui| {
            topbar_view::announce(ui, &HostText);
            let full = ui.max_rect();
            let menu_width = if app.native_menu { 0.0 } else { crate::menubar::bar_width(ui) };
            let layout = lightcraft_workspace_api::topbar::layout(api_rect(full), LayoutState { menu_width, ..base });
            if app.integrated_titlebar {
                window_handle(ui, egui_rect(layout.bar));
            }
            if let Some(mode) = crate::workspace::mode(&app.ui) {
                let bar = egui_rect(layout.bar);
                crate::workspace::material::rail(ui, bar, &t);
                crate::workspace::title(app, ui, mode);
                crate::workspace::edges::top(app, ui, bar);
                return;
            }
            let real = !lightcraft_workspace_ui::form::measuring(ui);
            let focus = real && std::mem::take(&mut app.ui.focus_search);
            let state = runtime_state(app, ui, focus, menu_width);
            let snapshot = topbar_runtime::snapshot(app.runtime().session(), state);
            let actions = topbar_view::show(ui, &snapshot, &layout, &HostText, &mut |ui, room| {
                crate::menubar::show_in_window(app, ui, room);
            });
            apply_actions(app, ui.ctx(), &snapshot, actions);
        });
    if let Some(slot) = slot {
        ui.ctx().layer_painter(ui.layer_id()).set(slot, egui::Shape::rect_filled(panel.response.rect, 0.0, t.chrome));
    }
}

/// The centred search field with its placeholder and focus ring.
pub(crate) fn search_field(app: &mut LightcraftApp, ui: &mut egui::Ui, _t: &Tokens, sr: Rect) {
    let real = !lightcraft_workspace_ui::form::measuring(ui);
    let focus = real && std::mem::take(&mut app.ui.focus_search);
    let carrying = app.ui.dragging_photos.is_some() && ui.input(|input| input.pointer.primary_down());
    let model = topbar_runtime::search_model(app.runtime().session(), &app.ui.search, focus, carrying);
    let Some(text) = topbar_view::search_field(ui, &model, sr, &HostText) else { return };
    app.ui.search.clone_from(&text);
    if let Ok((command, params)) = topbar_runtime::search_command(app.runtime().session(), model.library, &text) {
        let _ = app.run(command, params);
    }
}

/// The filter icon beside the search field, with the active-filter badge.
pub(crate) fn filter_button(app: &mut LightcraftApp, ui: &mut egui::Ui, _t: &Tokens, sr: Rect) {
    let model = topbar_runtime::filter_model(app.runtime().session(), app.ui.filter_bar);
    if topbar_view::filter_button(ui, &model, sr, &HostText) {
        let _ = app.run("view.filterBar", json!({}));
    }
}

/// The appearance icon at `x`, with its theme-favourites menu.
#[cfg(test)]
fn appearance_button(app: &mut LightcraftApp, ui: &mut egui::Ui, _t: &Tokens, full: Rect, x: f32) {
    let state = runtime_state(app, ui, false, 0.0);
    let snapshot = topbar_runtime::snapshot(&app.session, state);
    let actions = topbar_view::appearance_button(ui, &snapshot, full, x, &HostText);
    apply_actions(app, ui.ctx(), &snapshot, actions);
}

/// The appearance button's icon and the mode's name for its tooltip.
pub fn appearance_icon(mode: crate::state::AppearanceMode) -> (Icon, &'static str) {
    topbar_view::appearance_icon(api_appearance(mode))
}

#[cfg(test)]
#[path = "appearance_settings_menu_port_tests.rs"]
mod appearance_settings_menu_port_tests;
