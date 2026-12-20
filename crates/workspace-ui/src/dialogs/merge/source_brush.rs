//! Source brush controls and painted stroke overlay for stack merges.
//!
//! Local choices stay out of saved defaults. Commit a stroke on release so dragging does not
//! repeatedly decode the source photos.

use egui::{Rect, Response, Ui, vec2};
use lightcraft_workspace_api::dialogs::merge::{self as api, BrushAction, SourcePhoto, Stroke, ViewState};

use crate::form::{measuring, register as register_surface};
use crate::text::{FormatArg, Text};
use crate::theme::Tokens;

use super::{num, source_name};

pub const KEYS: &[&str] = &[
    "Source brush",
    "Brush source",
    "Keep",
    "Exclude",
    "Radius (%)",
    "Horizontal (%)",
    "Vertical (%)",
    "Drag on the preview or place a dab by position.",
    "Place dab",
    "Undo last stroke",
];

pub(super) fn controls(ui: &mut Ui, view: &mut ViewState, sources: &[SourcePhoto], text: &dyn Text) {
    let mut enabled = view.brush.enabled;
    let on = ui.checkbox(&mut enabled, text.label("Source brush"));
    register_surface(ui, "merge.sourceBrush", on.rect);
    if !measuring(ui) {
        view.brush.enabled = enabled;
    }
    if !view.brush.enabled {
        if !measuring(ui) {
            view.brush.points.clear();
        }
    } else {
        let source = view.brush.source;
        let dark_frame = view.options.dark_frame;
        let mut picked = None;
        crate::menus::dropdown_menu(ui, "combo:brushSource", text.label("Brush source"), &source_name(sources, source, text), Some(190.0), |ui| {
            for i in 1..=sources.len() {
                let enabled = Some(i) != dark_frame && !view.options.disabled.contains(&i);
                if crate::menus::menu_row(ui, i, None, &source_name(sources, i, text), None, source == i, enabled) {
                    picked = Some(i);
                }
            }
        });
        if let Some(i) = picked
            && !measuring(ui)
        {
            view.brush.source = i;
        }
        let mut action = view.brush.action;
        ui.horizontal(|ui| {
            ui.radio_value(&mut action, BrushAction::Keep, text.label("Keep"));
            ui.radio_value(&mut action, BrushAction::Exclude, text.label("Exclude"));
        });
        if !measuring(ui) {
            view.brush.action = action;
        }
        num(ui, &api::BRUSH_RADIUS, &mut view.brush.radius, text);
        ui.label(text.label("Drag on the preview or place a dab by position."));
        num(ui, &api::BRUSH_X, &mut view.brush.x, text);
        num(ui, &api::BRUSH_Y, &mut view.brush.y, text);
        if !measuring(ui) && ui.button(text.label("Place dab")).clicked() {
            let source = view.brush.source;
            let action = view.brush.action;
            let radius = view.brush.radius as f32;
            let x = view.brush.x;
            let y = view.brush.y;
            view.apply(&api::Intent::PlaceDab { source, action, radius, x, y });
            view.brush.points.clear();
        }
    }
    if !view.options.strokes.is_empty() {
        ui.label(text.format("{} brush strokes", &[("", FormatArg::Count(view.options.strokes.len()))]));
        if !measuring(ui) && ui.button(text.label("Undo last stroke")).clicked() {
            view.apply(&api::Intent::UndoStroke);
        }
    }
}

pub(super) fn paint(ui: &Ui, view: &mut ViewState, resp: &Response, img: Rect) {
    if measuring(ui) {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let painter = ui.painter_at(resp.rect.intersect(img));
    let radius = img.width().min(img.height()) * view.brush.radius as f32 / 100.0;
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    if let Some(q) = resp.interact_pointer_pos().or_else(|| resp.hover_pos())
        && img.contains(q)
        && resp.rect.contains(q)
    {
        painter.circle_stroke(q, radius, egui::Stroke::new(2.0, t.canvas));
        painter.circle_stroke(q, radius, egui::Stroke::new(1.0, t.text));
        if resp.dragged() || resp.clicked() {
            let pt = [(q.x - img.left()) / img.width(), (q.y - img.top()) / img.height()];
            if view.brush.points.last() != Some(&pt) {
                view.brush.points.push(pt);
            }
        }
    }
    for &[x, y] in &view.brush.points {
        painter.circle_filled(img.min + vec2(x * img.width(), y * img.height()), radius, t.accent.gamma_multiply(0.4));
    }
    if (resp.drag_stopped() || resp.clicked()) && !view.brush.points.is_empty() {
        view.options.strokes.push(Stroke {
            source: view.brush.source,
            action: view.brush.action,
            radius: view.brush.radius as f32 / 100.0,
            points: std::mem::take(&mut view.brush.points),
        });
    }
}
