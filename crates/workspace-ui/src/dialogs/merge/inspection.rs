//! Linked 100% source/result inspection for Photo Merge.
//!
//! The host renders and uploads the comparison slice; this module owns the compare controls,
//! drag/keyboard panning, focus ring, and accessibility.

use egui::{Rect, Response, TextureId, Ui};
use lightcraft_workspace_api::dialogs::merge::{self as api, SourcePhoto, ViewState};

use crate::form::{measuring, register as register_surface};
use crate::text::{FormatArg, Text};
use crate::theme::Tokens;

use super::source_name;

pub const KEYS: &[&str] = &[
    "Compare at 100%",
    "Comparison source",
    "Source on the left, result on the right. Drag either pane or use the arrow keys to pan.",
    "Pan linked source and result at 100%",
    "The selected source does not cover this point.",
];

pub const FORMAT_KEYS: &[&str] = &["Source · Result at 100% · position {:.1}%, {:.1}%"];

/// One rendered comparison slice supplied by the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub texture: TextureId,
    pub size: [usize; 2],
    pub source_covers: bool,
}

/// Host bridge for the 100% comparison. `refresh` is called only when the pane size or center
/// changes on a live pass; it returns the newly uploaded frame.
pub struct Host<'a> {
    pub master_size: [usize; 2],
    pub frame: Option<Frame>,
    pub refresh: &'a mut dyn FnMut(&egui::Context, [f64; 2], [usize; 2]) -> Option<Frame>,
}

pub(super) fn controls(ui: &mut Ui, view: &mut ViewState, sources: &[SourcePhoto], text: &dyn Text) {
    let mut compare = view.options.inspect_source.is_some();
    let toggle = ui.checkbox(&mut compare, text.label("Compare at 100%"));
    register_surface(ui, "merge.compare", toggle.rect);
    if toggle.changed() && !measuring(ui) {
        view.apply(&api::Intent::ToggleInspection { enabled: compare, source_count: sources.len() });
    }
    if let Some(current) = view.options.inspect_source {
        let name = |i: usize| source_name(sources, i, text);
        let dark_frame = view.options.dark_frame;
        let disabled = view.options.disabled.clone();
        let mut picked = None;
        crate::menus::dropdown_menu(ui, "combo:inspect-source", text.label("Comparison source"), &name(current), Some(190.0), |ui| {
            for i in 1..=sources.len() {
                let enabled = Some(i) != dark_frame && !disabled.contains(&i);
                if crate::menus::menu_row(ui, i, None, &name(i), None, current == i, enabled) {
                    picked = Some(i);
                }
            }
        });
        if let Some(i) = picked
            && !measuring(ui)
        {
            view.options.inspect_source = Some(i);
        }
        ui.label(text.label("Source on the left, result on the right. Drag either pane or use the arrow keys to pan."));
    }
}

pub(super) fn draw(ui: &mut Ui, resp: &Response, rect: Rect, view: &mut ViewState, host: &mut Host<'_>, text: &dyn Text) {
    let live = !measuring(ui);
    let ppp = ui.ctx().pixels_per_point();
    let pane = [(0.5 * rect.width() * ppp).round() as usize, (rect.height() * ppp).round() as usize];
    let mut center = view.inspection.center.unwrap_or([0.5, 0.5]);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text.label("Pan linked source and result at 100%").to_owned()));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
    }
    if resp.clicked() || resp.drag_started() {
        resp.request_focus();
    }
    let mut motion = if resp.dragged() { -resp.drag_delta() * ppp } else { egui::Vec2::ZERO };
    if resp.has_focus() {
        use egui::Key;
        for (key, d) in [(Key::ArrowLeft, [-1.0, 0.0]), (Key::ArrowRight, [1.0, 0.0]), (Key::ArrowUp, [0.0, -1.0]), (Key::ArrowDown, [0.0, 1.0])] {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                motion += egui::vec2(d[0], d[1]) * 32.0;
            }
        }
    }
    let master_w = host.master_size[0].max(1) as f64;
    let master_h = host.master_size[1].max(1) as f64;
    center[0] = (center[0] + f64::from(motion.x) / master_w).clamp(0.0, 1.0);
    center[1] = (center[1] + f64::from(motion.y) / master_h).clamp(0.0, 1.0);
    let mut frame = host.frame;
    if live
        && (view.inspection.pane != pane || view.inspection.center != Some(center) || frame.is_none())
        && let Some(next) = (host.refresh)(ui.ctx(), center, pane)
    {
        frame = Some(next);
        view.inspection.pane = pane;
        view.inspection.center = Some(center);
    }
    let Some(frame) = frame else { return };
    let t = Tokens::get(ui.ctx());
    let size = egui::vec2(frame.size[0] as f32, frame.size[1] as f32) / ppp;
    let area = Rect::from_center_size(rect.center(), size);
    ui.painter_at(rect).image(frame.texture, area, Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    ui.painter().vline(rect.center().x, rect.y_range(), egui::Stroke::new(1.0, t.text_dim));
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
    }
    if !frame.source_covers {
        ui.label(text.label("The selected source does not cover this point."));
    }
    ui.label(text.format(
        "Source · Result at 100% · position {:.1}%, {:.1}%",
        &[("", FormatArg::Number(center[0] * 100.0)), ("", FormatArg::Number(center[1] * 100.0))],
    ));
}
