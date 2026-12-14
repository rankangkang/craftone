use super::Mode;
use crate::{LightcraftApp, i18n, state::ViewMode, theme::Tokens, widgets};
use egui::{Id, Rect, Sense, Ui, pos2};
use serde_json::{Value, json};

fn opener() -> Id {
    Id::unique("workspace-film-opener")
}

pub(super) fn remember_opener(ui: &Ui, id: Id) {
    ui.data_mut(|d| d.insert_temp(opener(), id));
}

pub(crate) fn toggle(app: &mut LightcraftApp) -> Result<Value, String> {
    let Some(w) = app.ui.workflow.as_mut().filter(|w| w.mode == Mode::Develop) else {
        return Err(i18n::tr("Open Develop to show the filmstrip").into());
    };
    w.bars.bottom_hidden = false;
    if app.ui.filmstrip {
        app.ui.filmstrip = false;
        w.manual_strip = false;
    } else {
        w.manual_strip = !w.manual_strip;
    }
    w.peek = w.manual_strip;
    w.focus_strip = w.manual_strip;
    Ok(json!({"open":w.manual_strip}))
}

pub(crate) fn escape(app: &mut LightcraftApp, ctx: &egui::Context) -> bool {
    if app.ui.workflow.is_none()
        || app.ui.dialog.is_some()
        || egui::Popup::is_any_open(ctx)
        || craft::ui::runtime::overlay::any_open(ctx, craft::ui::runtime::overlay::OpenFilter::Keys)
    {
        return false;
    }
    let restoring = app.ui.no_panel_shown() || app.ui.workflow.as_ref().is_some_and(|w| w.manual_strip);
    if !ctx.input(|i| i.key_pressed(egui::Key::Escape))
        && !(restoring && craft::ui::runtime::keys::with_window_intents(ctx, false, |w| w.take(craft::ui::runtime::keys::Intent::Cancel)))
    {
        return false;
    }
    // Escape clears egui focus before shortcuts run. The prior keyboard owner
    // can be a photo or a disclosure button, not necessarily a text editor.
    if !app.ui.fullscreen && app.ui.workflow.is_some() && app.ui.no_panel_shown() && !crate::text_field::was_editing(ctx, "field:search") {
        if let Err(err) = app.run("view.allPanels", json!({"hide":false})) {
            app.toast_error(ctx, err);
        }
        widgets::take_escape(ctx);
        return true;
    }
    let Some(w) = app.ui.workflow.as_mut().filter(|w| w.peek && !app.ui.filmstrip && (!app.text_focus || w.strip_had_focus)) else { return false };
    w.manual_strip = false;
    w.leave_edge = true;
    w.peek = false;
    if let Some(opener) = ctx.data(|d| d.get_temp::<Id>(opener())) {
        ctx.memory_mut(|m| m.request_focus(opener));
    }
    widgets::take_escape(ctx);
    true
}

/// Temporary access at the bottom of the photo. The regular strip reserves
/// space when pinned. This one is painted after the photo and keeps its fit.
pub(crate) fn overlay(app: &mut LightcraftApp, ui: &mut Ui) {
    let Some(workflow) = app.ui.workflow.as_mut() else { return };
    if workflow.bars.bottom_hidden
        || workflow.mode != Mode::Develop
        || !matches!(app.ui.view, ViewMode::Detail | ViewMode::Reference)
        || app.ui.filmstrip
        || app.ui.fullscreen
    {
        workflow.peek = false;
        workflow.manual_strip = false;
        workflow.strip_had_focus = false;
        return;
    }
    let canvas = ui.max_rect();
    let height = Tokens::get(ui.ctx()).film_h.min(canvas.height());
    let strip = Rect::from_min_max(pos2(canvas.left(), canvas.bottom() - height), canvas.max);
    let trigger = Rect::from_min_max(pos2(canvas.left(), canvas.bottom() - 8.0), canvas.max);
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let at_edge = pointer.is_some_and(|p| trigger.contains(p));
    workflow.leave_edge &= at_edge;
    let focused = ui.memory(|m| m.focused());
    let retained_focus = focused.is_some() && focused == ui.data(|d| d.get_temp(Id::unique("workspace-film-focus")));
    workflow.strip_had_focus = retained_focus || workflow.focus_strip;
    let held = ui.input(|i| i.pointer.primary_down() || i.modifiers.shift || i.modifiers.command);
    workflow.peek = workflow.manual_strip
        || at_edge && !workflow.leave_edge
        || workflow.peek && (pointer.is_some_and(|p| strip.contains(p)) || retained_focus || held || app.ui.dragging_photos.is_some());
    if workflow.peek {
        let _shield = ui.interact(strip, ui.scope_id().with("film-background"), Sense::CLICK);
        crate::panels::detail::filmstrip(app, ui, strip);
    }
}

pub(crate) fn pinned(app: &mut LightcraftApp, ui: &mut Ui, visible: bool) -> Rect {
    let visible = visible && !super::edges::bottom_hidden(&app.ui);
    let full = ui.max_rect();
    // At high interface scales a full-size strip can take half the photo area.
    // Reserve room for thumbnail names and marks, then give space back to the photo.
    let max_height = if app.ui.workflow.is_some() { (full.height() * 0.30).max(92.).min(full.height()) } else { full.height() };
    let height = if visible { Tokens::get(ui.ctx()).film_h.min(max_height) } else { 0.0 };
    let canvas = Rect::from_min_max(full.min, pos2(full.right(), full.bottom() - height));
    app.canvas_rect = Some(canvas);
    if visible {
        crate::panels::detail::filmstrip(app, ui, Rect::from_min_max(pos2(full.left(), canvas.bottom()), full.max));
    }
    canvas
}

/// The active thumbnail may enter the scrolled viewport a pass after the strip opens.
/// Keep the request until the corresponding focusable response actually exists.
pub(crate) fn film_focus(app: &mut LightcraftApp, response: &egui::Response, active: bool, visible: bool) {
    let Some(w) = app.ui.workflow.as_mut() else { return };
    if active && visible && w.focus_strip {
        response.request_focus();
        w.focus_strip = false;
    }
    if response.has_focus() {
        // Photo navigation already moves the selection and requests its new
        // cell. Do not let directional focus move one extra widget at frame end.
        response.ctx.memory_mut(|m| {
            m.set_focus_lock_filter(response.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() })
        });
        w.strip_had_focus = true;
        response.ctx.data_mut(|d| d.insert_temp(Id::unique("workspace-film-focus"), response.id));
    }
}
