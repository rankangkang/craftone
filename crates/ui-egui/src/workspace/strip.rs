use super::Mode;
use crate::{LightcraftApp, i18n, state::ViewMode, theme::Tokens, widgets};
use egui::{Rect, Ui, pos2};
use serde_json::{Value, json};

pub(super) use lightcraft_workspace_ui::film::remember_opener;
pub(crate) fn toggle(app: &mut LightcraftApp) -> Result<Value, String> {
    let Some(w) = app.ui.workflow.as_mut().filter(|w| w.mode == Mode::Develop) else {
        return Err(i18n::tr("Open Develop to show the filmstrip").into());
    };
    w.bars.bottom_hidden = false;
    let open = w.navigation.strip.toggle(&mut app.ui.filmstrip);
    Ok(json!({"open":open}))
}
pub(crate) fn escape(app: &mut LightcraftApp, ctx: &egui::Context) -> bool {
    if !app.ui.presentation().workspace_controls
        || app.ui.dialog.is_some()
        || egui::Popup::is_any_open(ctx)
        || craft::ui::runtime::overlay::any_open(ctx, craft::ui::runtime::overlay::OpenFilter::Keys)
    {
        return false;
    }
    // The live editor gets first refusal, even if a strip or a folded panel
    // would normally respond to Escape. Never dismiss both with one key.
    let live_control = app.caches.parameter_drag.as_ref().map(|g| g.control.clone());
    if let Some(control) = live_control
        && (ctx.input(|i| i.key_pressed(egui::Key::Escape))
            || craft::ui::runtime::keys::with_window_intents(ctx, false, |w| w.take(craft::ui::runtime::keys::Intent::Cancel)))
    {
        super::editing::close(app, &control, true);
        ctx.stop_dragging();
        widgets::take_escape(ctx);
        return true;
    }
    let restoring = app.ui.no_panel_shown() || app.ui.workflow.as_ref().is_some_and(|w| w.navigation.strip.manual_strip);
    if !ctx.input(|i| i.key_pressed(egui::Key::Escape))
        && !(restoring && craft::ui::runtime::keys::with_window_intents(ctx, false, |w| w.take(craft::ui::runtime::keys::Intent::Cancel)))
    {
        return false;
    }
    // Escape clears egui focus before shortcuts run. The prior keyboard owner
    // can be a photo or a disclosure button, not necessarily a text editor.
    if !app.ui.fullscreen
        && app.ui.presentation().workspace_controls
        && app.ui.no_panel_shown()
        && !crate::text_field::was_editing(ctx, "field:search")
    {
        if let Err(err) = app.run("view.allPanels", json!({"hide":false})) {
            app.toast_error(ctx, err);
        }
        widgets::take_escape(ctx);
        return true;
    }
    let Some(w) =
        app.ui.workflow.as_mut().filter(|w| w.navigation.strip.peek && !app.ui.filmstrip && (!app.text_focus || w.navigation.strip.strip_had_focus))
    else {
        return false;
    };
    w.navigation.strip.dismiss(ctx);
    widgets::take_escape(ctx);
    true
}

/// Temporary access at the bottom of the photo. The regular strip reserves
/// space when pinned. This one is painted after the photo and keeps its fit.
pub(crate) fn overlay(app: &mut LightcraftApp, ui: &mut Ui) {
    let Some(workflow) = app.ui.workflow.as_mut() else { return };
    let enabled = !workflow.bars.bottom_hidden
        && workflow.mode == Mode::Develop
        && matches!(app.ui.view, ViewMode::Detail | ViewMode::Reference)
        && !app.ui.filmstrip
        && !app.ui.fullscreen;
    if let Some(strip) = workflow.navigation.strip.overlay(ui, enabled, Tokens::get(ui.ctx()).film_h, app.ui.dragging_photos.is_some()) {
        crate::panels::detail::filmstrip(app, ui, strip);
    }
}

pub(crate) fn pinned(app: &mut LightcraftApp, ui: &mut Ui, visible: bool) -> Rect {
    let visible = visible && !super::edges::bottom_hidden(&app.ui);
    let full = ui.max_rect();
    let canvas = lightcraft_workspace_ui::film::pinned(full, visible, Tokens::get(ui.ctx()).film_h, super::mode(&app.ui).is_some());
    app.canvas_rect = Some(canvas);
    if visible {
        crate::panels::detail::filmstrip(app, ui, Rect::from_min_max(pos2(full.left(), canvas.bottom()), full.max));
    }
    canvas
}
