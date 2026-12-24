//! Shared dialog rows, radios, dropdowns, numeric controls, and registration helpers.

use craft::behavior::{NavShape, Proposal};
use craft::ui::buttons::Button;
use craft::ui::choice::{Checkbox, Radio, RadioGroup};
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::{Shade, Text};
use craft::ui::text::{NumberField, TextField};
use craft::ui::value_drag::Slider;
use egui::{Align, Layout, Response, Sense, Ui, vec2};
use lightcraft_workspace_api::dialogs::export::{LABEL_W, NumberSpec};

use crate::form::measuring;
use crate::labels::Labels;
use crate::registry;

pub fn register(ui: &Ui, id: impl Into<String>, response: &Response) {
    if !measuring(ui) {
        registry::register_response(id, response.rect, response);
    }
}

pub fn field<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(LABEL_W, 24.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(LABEL_W);
            Text::new(label.to_owned()).shade(Shade::Muted).show(ui);
        });
        add(ui)
    })
    .inner
}

pub fn trailing_button_row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let height = ui.spacing().interact_size.y.max(24.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), height), Layout::right_to_left(Align::Center), add);
}

pub fn check(ui: &mut Ui, id: &str, label: &str, value: &mut bool) -> Response {
    check_as(ui, id, id, label, value)
}

pub fn check_as(ui: &mut Ui, salt: &str, id: &str, label: &str, value: &mut bool) -> Response {
    let before = *value;
    let shown = Checkbox::new(Bind::given(before)).id_salt(salt).label(label.to_owned()).show(ui);
    let mut response = shown.response;
    if !measuring(ui)
        && ui.is_enabled()
        && let Some(&on) = shown.events.committed()
        && on != before
    {
        *value = on;
        response.mark_changed();
    }
    register(ui, id, &response);
    response
}

pub fn button(ui: &mut Ui, id: &str, label: &str, enabled: bool) -> bool {
    let shown = Button::new(label.to_owned()).id_salt(id).enabled(enabled).show(ui);
    register(ui, format!("button:{id}"), &shown.response);
    !measuring(ui) && enabled && ui.is_enabled() && shown.clicked()
}

/// Export-style radio group: short groups stay on one line, long groups wrap in the row room.
pub fn choices<V: PartialEq + Copy + Send + Sync + 'static>(
    ui: &mut Ui,
    labels: &Labels,
    label: &str,
    id: &str,
    options: &[(V, &str)],
    value: &mut V,
) {
    let measuring_now = measuring(ui);
    let shown_label = labels.text(label);
    let body = |ui: &mut Ui, _: &mut craft::ui::contract::BodyCx<'_>| {
        let columns = if id == "exportWmAnchor" { 3 } else { options.len().max(1) };
        ui.vertical(|ui| {
            for (row, options) in options.chunks(columns).enumerate() {
                ui.horizontal_wrapped(|ui| {
                    for (col, (value, label)) in options.iter().enumerate() {
                        let index = row * columns + col;
                        let response = Radio::new(*value).id_salt((id, index)).label(labels.text(label).to_owned()).show(ui);
                        register(ui, format!("button:{id}-{index}"), &response);
                    }
                });
            }
        });
    };
    field(ui, shown_label, |ui| {
        let measure = |ui: &mut Ui, width: f32| {
            let mut measuring_value = *value;
            let child = ui.new_child(
                egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(ui.cursor().min, vec2(width, f32::INFINITY))).sizing_pass().invisible(),
            );
            RadioGroup::new(shown_label.to_owned(), Bind::bound(&mut measuring_value)).id_salt(id).measure_in(&child, Proposal::Ideal, body)
        };
        let one_line = measure(&mut *ui, 10_000.0).x.ceil();
        let width = if one_line <= 560.0 { ui.available_width().max(one_line) } else { ui.available_width() }.max(1.0);
        let size = measure(&mut *ui, width);
        let (rect, _) = ui.allocate_exact_size(vec2(width, size.y.max(24.0)), Sense::hover());
        if measuring_now {
            return;
        }
        let nav = if id == "exportWmAnchor" { NavShape::bounded_grid(3) } else { NavShape::Flat };
        let mut shown_value = *value;
        RadioGroup::new(shown_label.to_owned(), Bind::bound(&mut shown_value)).id_salt(id).nav(nav).show_at(ui, rect, body);
        if !measuring(ui) {
            *value = shown_value;
        }
    });
}

/// Slideshow-style radio group: measured at the row's full available width.
pub fn choices_fill<V: PartialEq + Copy + Send + Sync + 'static>(
    ui: &mut Ui,
    labels: &Labels,
    label: &str,
    id: &str,
    options: &[(V, &str)],
    value: &mut V,
) {
    let measuring_now = measuring(ui);
    let shown_label = labels.text(label);
    let body = |ui: &mut Ui, _: &mut craft::ui::contract::BodyCx<'_>| {
        ui.horizontal_wrapped(|ui| {
            for (index, (value, label)) in options.iter().enumerate() {
                let shown = Radio::new(*value).id_salt((id, index)).label(labels.text(label).to_owned()).show(ui);
                register(ui, format!("button:{id}-{index}"), &shown);
            }
        });
    };
    field(ui, shown_label, |ui| {
        let width = ui.available_width().max(1.0);
        let mut measuring_value = *value;
        let child = ui.new_child(
            egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(ui.cursor().min, vec2(width, f32::INFINITY))).sizing_pass().invisible(),
        );
        let size = RadioGroup::new(shown_label.to_owned(), Bind::bound(&mut measuring_value)).id_salt(id).measure_in(&child, Proposal::Ideal, body);
        let (rect, _) = ui.allocate_exact_size(vec2(width, size.y.max(24.0)), Sense::hover());
        if measuring_now {
            return;
        }
        let mut shown_value = *value;
        RadioGroup::new(shown_label.to_owned(), Bind::bound(&mut shown_value)).id_salt(id).show_at(ui, rect, body);
        if !measuring(ui) {
            *value = shown_value;
        }
    });
}

pub fn choice_menu<V: PartialEq + Copy>(ui: &mut Ui, labels: &Labels, label: &str, id: &str, options: &[(V, &str, &str)], value: &mut V) {
    let chosen = field(ui, labels.text(label), |ui| {
        let translated = options.iter().map(|(value, label, key)| (*value, labels.text(label), *key)).collect::<Vec<_>>();
        crate::value_menu::value_menu(ui, id, labels.text(label), "", &translated, *value, None)
    });
    if let Some(chosen) = chosen {
        *value = chosen;
    }
}

pub fn choice_combo<V: PartialEq + Copy>(ui: &mut Ui, labels: &Labels, label: &str, id: &str, options: &[(V, &str, &str)], value: &mut V) {
    let chosen = field(ui, labels.text(label), |ui| {
        let translated = options.iter().map(|(value, label, key)| (*value, labels.text(label), *key)).collect::<Vec<_>>();
        crate::value_menu::value_menu(ui, id, labels.text(label), "", &translated, *value, Some(150.0))
    });
    if let Some(chosen) = chosen {
        *value = chosen;
    }
}

/// A full-width slider row with the caption and exact entry on the first line and the track below.
pub fn num(ui: &mut Ui, labels: &Labels, spec: &NumberSpec, value: &mut f64) -> bool {
    const INDENT: f32 = 24.0;
    const END: f32 = 22.0;
    const VALUE_W: f32 = 72.0;
    let before = *value;
    let mut current = *value;
    let room = ui.available_width();
    let width = if room.is_finite() { room } else { 400.0 }.max(INDENT + END + VALUE_W + 40.0);
    let (row, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    let line = egui::Rect::from_min_size(row.min, vec2(width, 22.0));
    let number_rect = egui::Rect::from_min_size(egui::pos2(line.right() - END - VALUE_W, line.top()), vec2(VALUE_W, 22.0));
    let caption = egui::Rect::from_min_max(egui::pos2(line.left() + INDENT, line.top()), egui::pos2(number_rect.left() - 8.0, line.bottom()));
    let label = labels.text(spec.label);
    Text::new(label.to_owned()).shade(Shade::Muted).show_at(ui, caption);
    let mut typed = Some(current);
    let field = NumberField::new(label.to_owned(), Bind::bound(&mut typed))
        .id_salt(("export-number", spec.id))
        .range(spec.min..=spec.max)
        .step(spec.step)
        .snap_typed(true)
        .commit_decimals(spec.decimals as usize)
        .fixed_decimals(spec.decimals as usize)
        .show_at(ui, number_rect);
    register(ui, format!("sliderValue:{}", spec.id), &field.response);
    register(ui, format!("sliderField:{}", spec.id), &field.response);
    if let Some(number) = typed.filter(|number| number.is_finite()) {
        current = number;
    }
    let track = egui::Rect::from_min_max(egui::pos2(row.left(), line.bottom()), row.max);
    let slider_rect = egui::Rect::from_min_max(egui::pos2(track.left() + INDENT, track.top()), egui::pos2(track.right() - END, track.bottom()));
    let slider = Slider::new(Bind::bound(&mut current), spec.min..=spec.max)
        .id_salt(("export-slider", spec.id))
        .label(label.to_owned())
        .step(spec.step)
        .show_at(ui, slider_rect);
    register(ui, format!("slider:{}", spec.id), &slider.response);
    let real = !measuring(ui);
    if real {
        *value = current;
    }
    real && current != before
}

pub fn text(ui: &mut Ui, id: &str, label: &str, value: &mut String, hint: &str) -> Response {
    let mut shown_value = value.clone();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(1.0), 24.0), Sense::hover());
    let shown = TextField::new(label.to_owned(), Bind::bound(&mut shown_value))
        .id_salt(id)
        .placeholder(hint.to_owned())
        .limit(None)
        .submits()
        .show_at(ui, rect);
    register(ui, id, &shown.response);
    if !measuring(ui) {
        *value = shown_value;
    }
    shown.response
}
