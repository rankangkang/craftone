//! Highlight recovery review: lower/feather sliders, coverage preview and confirmation.
use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _};
use egui::{Align, RichText, Ui};

use lightcraft_workspace_api::{
    edit::{Motion, Parameter},
    masking::{CreateAction, HighlightReview},
};

use crate::{
    form::measuring,
    labels::Labels,
    number, parameter,
    parameter::Readout,
    registry::register_response,
    theme::{self, Tokens},
};

/// Host-resolved highlight review state: current slider values, coverage and its texture.
pub struct HighlightView<'a> {
    pub model: &'a HighlightReview,
    pub lo: f64,
    pub feather: f64,
    pub coverage: f64,
    pub texture: (egui::TextureId, egui::Vec2),
    pub first_frame: bool,
}

#[derive(Default)]
pub struct HighlightOut {
    pub actions: Vec<CreateAction>,
    pub values: Option<(f64, f64)>,
}

fn classic_adjustment(ui: &mut Ui, id: &str, label: &str, value: f64, text: &Labels) -> Option<f64> {
    let mut next = value;
    let response = ui.add(egui::Slider::new(&mut next, 0.0..=1.0).fixed_decimals(3).text(text.text(label)));
    if !measuring(ui) {
        register_response(format!("slider:{id}"), response.rect, &response);
        register_response(format!("sliderValue:{id}"), response.rect, &response);
        register_response(format!("sliderField:{id}"), response.rect, &response);
        if ui.is_enabled() && response.changed() && next.is_finite() && (next - value).abs() > 1e-12 {
            return Some(next.clamp(0.0, 1.0));
        }
    }
    None
}

fn workspace_adjustment(ui: &mut Ui, id: &'static str, label: &'static str, current: f64, initial: f64, text: &Labels) -> Option<f64> {
    let t = Tokens::get(ui.ctx());
    let palette = theme::palette(ui, &t);
    let live = !measuring(ui);
    let enabled = ui.is_enabled();
    let caption = text.text(label);
    let reset_name = text.format("Reset {name}", &[("name", caption.to_owned())]);
    let reset_hint = text.format("{name} — double-click to reset it", &[("name", caption.to_owned())]);
    let value_name = text.format("{name} value", &[("name", caption.to_owned())]);
    let shown = format!("{:.3}", current.clamp(0.0, 1.0));
    let style = parameter::Style { palette: &palette, height: t.slider_row_h, plain: t.track, stops: None };
    let spec = Parameter { id, value: current, default: initial, min: 0.0, max: 1.0, step: 0.001, position: current.clamp(0.0, 1.0), enabled };
    let adjustment_id = ui.scope_id().with(("highlight-adjustment", id));
    let row = parameter::row(
        ui,
        &style,
        adjustment_id,
        spec,
        parameter::Labels {
            caption,
            spoken: caption,
            shown: &shown,
            reset: &reset_hint,
            reset_name: &reset_name,
            value_name: &value_name,
            value_hint: text.text("Click to type a value, drag to change it"),
        },
    );
    if !live {
        row.paint(ui, &style, caption, &shown, spec, Readout::Value);
        return None;
    }
    let parts = row.parts();
    for (prefix, rect, response) in
        [("sliderLabel", parts.label, &row.label), ("slider", parts.track, &row.track), ("sliderValue", parts.value, &row.value_response)]
    {
        register_response(format!("{prefix}:{id}"), rect, response);
    }
    let range_hint = text.format("Enter a number from {min} to {max}. Esc cancels.", &[("min", "0".to_owned()), ("max", "1".to_owned())]);
    let words = number::Text { value_name: &value_name, range_hint: &range_hint, control_id: id };
    let entry = number::edit(ui, &row, &shown, &words, crate::text_field::Options::default());
    let next = entry.input.motion.and_then(|motion| {
        let nudge = ((spec.max - spec.min) / 200.0 / spec.step).round().max(1.0) * spec.step;
        let raw = match motion {
            Motion::Reset => initial,
            Motion::Position(position) => position,
            Motion::Nudge(steps) => current + steps * nudge,
            Motion::Typed(value) => value,
        };
        let value = ((raw / spec.step).round() * spec.step).clamp(0.0, 1.0);
        ((value - current).abs() > 1e-12).then_some(value)
    });
    let readout = if entry.invalid {
        Readout::Invalid
    } else if entry.typing {
        Readout::Typing
    } else {
        Readout::Value
    };
    let next_shown = format!("{:.3}", next.unwrap_or(current).clamp(0.0, 1.0));
    row.paint(
        ui,
        &style,
        caption,
        &next_shown,
        Parameter { value: next.unwrap_or(current), position: next.unwrap_or(current).clamp(0.0, 1.0), ..spec },
        readout,
    );
    if entry.invalid {
        number::error(ui, &row, &shown, &words);
    }
    next
}

fn adjustment(ui: &mut Ui, workspace: bool, id: &'static str, label: &'static str, value: f64, initial: f64, text: &Labels) -> Option<f64> {
    if workspace { workspace_adjustment(ui, id, label, value, initial, text) } else { classic_adjustment(ui, id, label, value, text) }
}

/// Draw the highlight selection review. Slider changes come back in [`HighlightOut::values`] so the
/// host can regenerate its coverage texture; Apply/Cancel/Escape emit typed creation actions.
pub fn highlight_review(ui: &mut Ui, view: HighlightView<'_>, text: &Labels) -> HighlightOut {
    let mut out = HighlightOut::default();
    let t = Tokens::get(ui.ctx());
    let live = !measuring(ui);
    let heading = ui.label(RichText::new(text.text("Preview Highlights")).font(t.semibold(13.0)).color(t.text));
    if view.first_frame && view.model.workflow_open {
        heading.scroll_to_me(Some(Align::TOP));
    }
    let mut lo = view.lo;
    let mut feather = view.feather;
    let lower = adjustment(ui, view.model.workspace, "highlightLimit", "Lower limit", lo, view.model.initial_lo, text);
    let soft = adjustment(ui, view.model.workspace, "highlightFeather", "Feather", feather, view.model.initial_feather, text);
    if let Some(value) = lower {
        lo = value;
    }
    if let Some(value) = soft {
        feather = value;
    }
    if lower.is_some() || soft.is_some() {
        out.values = Some((lo, feather));
    }
    let texture_size = view.texture.1;
    let size = texture_size * (ui.available_width() / texture_size.x.max(1.0)).min(128.0 / texture_size.y.max(1.0));
    let image = ui.add(egui::Image::new((view.texture.0, size)).alt_text(text.text("Highlight coverage in this crop")));
    if live {
        register_response("mask:highlightCoverage", image.rect, &image);
    }
    let coverage = text.format("Estimated coverage {percent}%", &[("percent", format!("{:.1}", view.coverage * 100.0))]);
    let status = ui.label(RichText::new(coverage).color(t.text));
    ui.ctx().accesskit_node_builder(status.id, |node| node.set_live(egui::accesskit::Live::Polite));
    ui.add_space(6.0);
    let mut apply = false;
    let mut cancel = false;
    ui.horizontal_wrapped(|ui| {
        let apply_button = Button::new(text.text("Apply").to_owned())
            .id(egui::Id::unique("button:applyHighlights"))
            .variant(craft::theme::Variant::PRIMARY)
            .enabled(view.coverage > 0.0 && ui.is_enabled())
            .show(ui);
        if live {
            register_response("button:applyHighlights", apply_button.response.rect, &apply_button.response);
            if ui.is_enabled() && apply_button.clicked() {
                apply = true;
            }
        }
        let cancel_button = Button::new(text.text("Cancel").to_owned()).id(egui::Id::unique("button:cancelHighlights")).show(ui);
        if live {
            register_response("button:cancelHighlights", cancel_button.response.rect, &cancel_button.response);
            if ui.is_enabled() && cancel_button.clicked() {
                cancel = true;
            }
            if view.first_frame && view.model.workflow_open {
                cancel_button.response.request_focus();
            }
        }
    });
    let escape = live && super::take_overlay_escape(ui.ctx());
    if live && apply {
        out.actions.push(CreateAction::ApplyHighlights { photo: view.model.photo, target: view.model.target, lo, feather });
    } else if live && (cancel || escape) {
        out.actions.push(CreateAction::CancelHighlights { photo: view.model.photo });
    }
    if live && (apply || cancel || escape) && view.model.workflow_open {
        ui.ctx().data_mut(|data| data.insert_temp(egui::Id::unique("mask-highlight-return-to-picker"), true));
    }
    out
}
