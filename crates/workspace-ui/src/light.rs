//! Standalone Light section: HDR drawer, six Light rows and SDR Rendition rows.
use craft::behavior::Proposal;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Props as _, Show as _, Sizing};
use egui::{Rect, Sense, Ui, pos2, vec2};
use lightcraft_workspace_api::light::{Action, HDR_MAX_ROW, LIGHT_FIRST_ROW, Light, SDR_FIRST_ROW};

use crate::{
    basic::{self, Placed, Scope},
    form::measuring,
    icons::Icon,
    labels::Labels,
    registry::register_response,
    sections,
};

pub const FLOW_SECS: f32 = 0.45;
pub const HELP: &str = "Grey below SDR white; yellow, orange, red, magenta up to 1, 2, 3 and over 3 stops above it";

pub const KEYS: &[&str] = &["SDR Rendition", "Visualize HDR", HELP];

pub struct Shown {
    pub actions: Vec<Action>,
    pub rows: Vec<Placed>,
    /// Clip rect of the animated HDR drawer while its deferred rows are painted.
    pub hdr_clip: Option<Rect>,
}

/// Slide `body` open or shut over [`FLOW_SECS`], clipping its content and preserving its measured height.
pub fn drawer(ui: &mut Ui, id: egui::Id, open: bool, body: impl FnOnce(&mut Ui)) {
    let t = egui::emath::easing::cubic_in_out(ui.ctx().animate_bool_with_time(id, open, FLOW_SECS));
    if t <= 0.0 {
        return;
    }
    let full = ui.ctx().data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
    let avail = ui.available_rect_before_wrap();
    let top = avail.top();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(avail.translate(vec2(0.0, -full * (1.0 - t)))).layout(*ui.layout()));
    if t < 1.0 {
        child.shrink_clip_rect(Rect::from_min_max(pos2(avail.left(), top), pos2(avail.right(), top + full * t)));
    }
    body(&mut child);
    let measured = child.min_rect().height();
    ui.ctx().data_mut(|d| d.insert_temp(id, measured));
    ui.advance_cursor_after_rect(Rect::from_min_size(pos2(avail.left(), top), vec2(child.min_rect().width(), measured * t)));
    ui.add_space(-ui.spacing().item_spacing.y * (1.0 - t));
}

fn panel_margin(top: f32, bottom: f32) -> egui::Margin {
    egui::Margin { left: 24, right: 22, top: top as i8, bottom: bottom as i8 }
}

fn panel_row(ui: &Ui) -> egui::Margin {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    panel_margin(gap.row, gap.row)
}

/// The complete Light section, including HDR settings and the SDR Rendition flyout.
pub fn show(ui: &mut Ui, model: &Light, scope: Scope, text: &Labels, options: crate::text_field::Options<'_>) -> Shown {
    let mut shown = Shown { actions: Vec::new(), rows: Vec::new(), hdr_clip: None };
    ui.push_id(("light", model.photo), |ui| {
        let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
        drawer(ui, egui::Id::unique(("hdrSettings", model.photo)), model.hdr, |ui| {
            hdr_settings(ui, model, scope, text, options, &mut shown);
        });
        for (index, scalar) in model.light().iter().enumerate() {
            shown.rows.push(basic::scalar(ui, scalar, LIGHT_FIRST_ROW + index, scope, text, options));
        }
        ui.add_space(gap.stack);
        if model.hdr {
            let row = sections::flyout_row(ui, "sdrRendition", text.text("SDR Rendition"), Icon::Sliders, model.sdr_open, true);
            if row.clicked() && !measuring(ui) && ui.is_enabled() {
                shown.actions.push(Action::ToggleSdr { photo: model.photo });
            }
            if model.sdr_open {
                for (index, scalar) in model.sdr().iter().enumerate() {
                    shown.rows.push(basic::scalar(ui, scalar, SDR_FIRST_ROW + index, scope, text, options));
                }
                ui.add_space(gap.stack);
            }
        }
    });
    if measuring(ui) {
        shown.actions.clear();
    }
    shown
}

fn hdr_settings(ui: &mut Ui, model: &Light, scope: Scope, text: &Labels, options: crate::text_field::Options<'_>, shown: &mut Shown) {
    shown.hdr_clip = Some(ui.clip_rect());
    egui::Frame::NONE.inner_margin(panel_row(ui)).show(ui, |ui| {
        let current = model.hdr_visualize;
        let label = text.text("Visualize HDR");
        let help = text.text(HELP);
        let checkbox = || {
            Checkbox::new(Bind::given(current))
                .id_salt(("hdr-visualize", model.photo))
                .label(label.to_owned())
                .tooltip(help.to_owned())
                .sizing(Sizing::FillWidth)
        };
        if measuring(ui) {
            let child = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).sizing_pass().invisible());
            let size = checkbox().measure_in(&child, Proposal::Ideal);
            ui.allocate_exact_size(size, Sense::hover());
        } else {
            let out = checkbox().show(ui);
            register_response("check:hdrVisualize", out.response.interact_rect, &out.response);
            if let Some(on) = out.events.committed().copied().filter(|on| ui.is_enabled() && *on != current) {
                shown.actions.push(Action::SetHdrVisualize { photo: model.photo, on });
            }
        }
    });
    if let Some(row) = model.hdr_max() {
        shown.rows.push(basic::scalar(ui, row, HDR_MAX_ROW, scope, text, options));
    }
}
