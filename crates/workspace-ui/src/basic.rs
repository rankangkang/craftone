//! Complete basic develop groups, including numeric drafts, enablement display and style choices.
use crate::{labels::Labels, number, parameter, theme::Tokens};
use craft::ui::contract::{Bind, Props as _, Show as _};
use egui::{Align2, Sense, pos2, vec2};
use lightcraft_workspace_api::edit::{Basic, BasicSection, Scalar};
#[derive(Clone, Copy)]
pub struct Scope {
    pub epoch: u64,
    pub salt: egui::Id,
}
pub struct Placed {
    stops: Option<Vec<egui::Color32>>,
    pub index: usize,
    pub row: parameter::Row,
    pub entry: number::Editing,
}
pub struct Shown {
    pub rows: Vec<Placed>,
    pub vignette: Option<usize>,
}
pub fn subtitle(ui: &mut egui::Ui, title: &str) {
    let t = Tokens::get(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
    ui.painter().text(pos2(r.left() + 24., r.center().y + 4.), Align2::LEFT_CENTER, title, t.semibold(13.), t.text_label);
}
pub fn group(ui: &mut egui::Ui, model: &Basic, kind: BasicSection, scope: Scope, text: &Labels, options: crate::text_field::Options<'_>) -> Shown {
    let mut shown = Shown { rows: Vec::new(), vignette: None };
    let rows = match kind {
        BasicSection::Effects => &model.effects,
        BasicSection::Calibration => &model.calibration,
    };
    for (i, s) in rows.iter().enumerate() {
        if kind == BasicSection::Effects && i == 3 {
            subtitle(ui, text.text("Vignette"));
            shown.vignette = vignette_style(ui, model.photo, model.vignette, text);
        }
        if kind == BasicSection::Effects && i == 8 {
            subtitle(ui, text.text("Grain"));
        }
        if kind == BasicSection::Calibration
            && let Some(title) = match i {
                0 => Some("Shadows"),
                1 => Some("Red Primary"),
                3 => Some("Green Primary"),
                5 => Some("Blue Primary"),
                _ => None,
            }
        {
            subtitle(ui, text.text(title));
        }
        shown.rows.push(scalar(ui, s, i, scope, text, options));
    }
    ui.add_space(8.);
    shown
}
pub fn scalar(ui: &mut egui::Ui, s: &Scalar, i: usize, scope: Scope, text: &Labels, options: crate::text_field::Options<'_>) -> Placed {
    let t = Tokens::get(ui.ctx());
    let palette = crate::theme::palette(ui, &t);
    let stops = number::track_stops(&s.ramp);
    let style = parameter::Style { palette: &palette, height: t.slider_row_h, plain: t.track, stops: stops.as_deref() };
    let control_id = s.id.as_deref().unwrap_or(s.parameter.id);
    let caption = text.text(s.label);
    let spoken = s.spoken.map_or(caption, |name| text.text(name));
    let value_name = text.format("{name} value", &[("name", spoken.into())]);
    let reset = text.format("{name} — double-click to reset it", &[("name", spoken.into())]);
    let reset_name = text.format("Reset {name}", &[("name", spoken.into())]);
    let r = parameter::row(
        ui,
        &style,
        ui.scope_id().with((control_id, scope.epoch, scope.salt)),
        s.parameter,
        parameter::Labels {
            caption,
            spoken,
            shown: &s.shown,
            reset: &reset,
            reset_name: &reset_name,
            value_name: &value_name,
            value_hint: text.text("Click to type a value, drag to change it"),
        },
    );
    if !crate::form::measuring(ui) {
        let p = r.parts();
        for (prefix, rect, resp) in [("sliderLabel", p.label, &r.label), ("slider", p.track, &r.track), ("sliderValue", p.value, &r.value_response)] {
            crate::registry::register_response(format!("{prefix}:{control_id}"), rect, resp);
        }
    }
    let range_hint = text
        .format("Enter a number from {min} to {max}. Esc cancels.", &[("min", s.parameter.min.to_string()), ("max", s.parameter.max.to_string())]);
    let words = number::Text { value_name: &value_name, range_hint: &range_hint, control_id };
    let entry = number::edit(ui, &r, &s.shown, &words, options);
    if entry.invalid {
        number::error(ui, &r, &s.shown, &words);
    }
    Placed { index: i, row: r, entry, stops }
}
pub fn paint(ui: &egui::Ui, p: &Placed, s: &Scalar, parameter: lightcraft_workspace_api::edit::Parameter, shown: &str, text: &Labels) {
    let t = Tokens::get(ui.ctx());
    let palette = crate::theme::palette(ui, &t);
    let style = crate::parameter::Style { palette: &palette, height: t.slider_row_h, plain: t.track, stops: p.stops.as_deref() };
    p.row.paint(
        ui,
        &style,
        text.text(s.label),
        shown,
        parameter,
        if p.entry.invalid {
            crate::parameter::Readout::Invalid
        } else if p.entry.typing {
            crate::parameter::Readout::Typing
        } else {
            crate::parameter::Readout::Value
        },
    );
}
pub const KEYS: &[&str] = &[
    "Vignette",
    "Grain",
    "Shadows",
    "Red Primary",
    "Green Primary",
    "Blue Primary",
    "Highlight",
    "Color",
    "Paint",
    "Click to type a value, drag to change it",
    "{name} value",
    "{name} — double-click to reset it",
    "Reset {name}",
    "Enter a number from {min} to {max}. Esc cancels.",
];
fn vignette_style(ui: &mut egui::Ui, owner: lightcraft_workspace_api::PhotoRef, current: usize, text: &Labels) -> Option<usize> {
    use craft::behavior::{NavShape, Proposal};
    use craft::ui::choice::{Radio, RadioGroup};
    use craft::ui::contract::ShowContainer as _;

    let styles = [(0, "Highlight", "highlightPriority"), (1, "Color", "colorPriority"), (2, "Paint", "paintOverlay")];
    let active = styles.iter().position(|(style, _, _)| *style == current);
    let real = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
    let interactive = real && ui.is_enabled();
    let picked = egui::Frame::NONE
        .inner_margin(egui::Margin { left: 24, right: 22, top: 2, bottom: 4 })
        .show(ui, |ui| {
            if !interactive {
                ui.disable();
            }
            let width = ui.available_width().min((ui.clip_rect().right() - ui.cursor().left()).max(1.0)).max(1.0);
            let cell_width = ((width - 8.0) / 3.0).max(1.0);
            let mut activated = None;
            let mut body = |ui: &mut egui::Ui, _: &mut craft::ui::contract::BodyCx<'_>| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (index, (_, label, key)) in styles.iter().enumerate() {
                        ui.allocate_ui_with_layout(egui::vec2(cell_width, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_min_width(cell_width);
                            ui.set_max_width(cell_width);
                            let response =
                                Radio::new(index as u8).id_salt(("vignette-style-choice", owner, key)).label(text.text(label).to_owned()).show(ui);
                            if !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx()) {
                                // rect is the mark; the actual SDK interaction rectangle includes its whole label.
                                crate::registry::register_response(format!("button:vignetteStyle-{key}"), response.interact_rect, &response);
                                // The original action also runs when its current style is genuinely reactivated.
                                // Read that real response, never infer activation from a changed binding or focus.
                                if interactive && response.enabled() && response.clicked() {
                                    activated = Some(index);
                                }
                            }
                        });
                    }
                });
            };
            let selected = active.unwrap_or_default() as u8;
            let child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(ui.cursor().min, egui::vec2(width, f32::INFINITY)))
                    .sizing_pass()
                    .invisible(),
            );
            let size = RadioGroup::new(text.text("Vignette").to_owned(), Bind::given(selected))
                .id_salt(("vignette-style", owner))
                .nav(NavShape::Flat)
                .enabled(interactive)
                .measure_in(&child, Proposal::Ideal, &mut body);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(width, size.y.max(24.0)), egui::Sense::hover());
            if !real {
                // External SDK measurement can use a non-sizing egui Ui. Allocate, but never mount members.
                return None;
            }
            let shown = RadioGroup::new(text.text("Vignette").to_owned(), Bind::given(selected))
                .id_salt(("vignette-style", owner))
                .nav(NavShape::Flat)
                .enabled(interactive)
                .show_at(ui, rect, &mut body);
            shown.output.events.committed().copied().map(usize::from).or(activated)
        })
        .inner;
    if interactive { picked.and_then(|index| styles.get(index).map(|(style, _, _)| *style)) } else { None }
}
