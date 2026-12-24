//! Brush preferences and the compact workbench mode selector.
use craft::behavior::{EditEvent, NumberCodec, Reader};
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Props as _, Show as _};
use craft::ui::text::NumberField;
use craft::ui::value_drag::Slider;
use egui::{Align2, Rect, RichText, Sense, Ui, pos2, vec2};

use lightcraft_workspace_api::masking::{Brush, BrushAction, BrushField, BrushOwner};

use super::{Emitted, real, typed_value, words};
use crate::{
    form::measuring,
    hit_area::HitArea,
    labels::Labels,
    mask_hit::Hit,
    material::{self, Join},
    registry::register_response,
    text_button,
    theme::Tokens,
};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Visit {
    owner: BrushOwner,
    revision: u64,
    epoch: u64,
    pass: u64,
    enabled: bool,
    number_start: Option<f64>,
}

impl Visit {
    fn fresh(owner: BrushOwner, revision: u64, pass: u64, enabled: bool) -> Self {
        Self { owner, revision, epoch: 0, pass, enabled, number_start: None }
    }
}

pub(crate) fn owner_id(owner: BrushOwner) -> egui::Id {
    egui::Id::unique(("mask-brush-owner", owner.photo, owner.mask))
}

struct Check<'a> {
    name: &'a str,
    label: &'a str,
    hint: &'a str,
    value: bool,
}

fn check(ui: &mut Ui, owner: BrushOwner, spec: Check<'_>, text: &Labels, emitted: &mut Emitted<BrushAction>) {
    let live = real(ui);
    let checkbox = || {
        Checkbox::new(Bind::given(spec.value))
            .id_salt(("mask-brush", owner, spec.name))
            .label(text.text(spec.label).to_owned())
            .tooltip(text.text(spec.hint).to_owned())
            .enabled(live && ui.is_enabled())
    };
    if measuring(ui) {
        let size = checkbox().measure_in(ui, craft::behavior::Proposal::Ideal);
        ui.allocate_space(size);
        return;
    }
    let out = checkbox().show(ui);
    register_response(format!("check:{}", spec.name), out.response.rect, &out.response);
    if live
        && ui.is_enabled()
        && let Some(next) = out.events.committed().copied()
        && next != spec.value
    {
        emitted.actions.push(if spec.name == "brushAutoMask" {
            BrushAction::SetAutoMask { owner, on: next }
        } else {
            BrushAction::SetPressure { owner, on: next }
        });
    }
}

fn scalar(
    ui: &mut Ui,
    owner: BrushOwner,
    revision: u64,
    field: BrushField,
    current: f64,
    text: &Labels,
    emitted: &mut Emitted<BrushAction>,
) -> Option<egui::Id> {
    let live = real(ui);
    let enabled = live && ui.is_enabled();
    let t = Tokens::get(ui.ctx());
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(width, t.slider_row_h), Sense::hover());
    if !live {
        return None;
    }
    let spec = field.spec();
    let key = ui.scope_id().with(("mask-brush-visit", spec.id));
    let pass = ui.ctx().cumulative_pass_nr();
    let mut visit = ui.data(|d| d.get_temp::<Visit>(key)).unwrap_or_else(|| Visit::fresh(owner, revision, pass, enabled));
    let adjacent = visit.pass == pass || visit.pass.checked_add(1) == Some(pass);
    if visit.owner != owner || visit.revision != revision || visit.enabled != enabled || !adjacent {
        visit = Visit { epoch: visit.epoch.wrapping_add(1), ..Visit::fresh(owner, revision, pass, enabled) };
    }
    visit.pass = pass;
    let label_rect = Rect::from_min_size(pos2(row.left() + 24.0, row.top() + 4.0), vec2(width - 46.0, 18.0));
    let track_rect = Rect::from_min_max(pos2(row.left() + 24.0, row.top() + 22.0), pos2(row.right() - 22.0, row.top() + 40.0));
    let value_rect = Rect::from_min_max(pos2(label_rect.right() - 64.0, label_rect.top()), label_rect.max);
    let label_hit = Rect::from_min_max(label_rect.min, pos2(value_rect.left(), label_rect.bottom()));
    let id = ui.scope_id().with(("mask-brush", owner, spec.id, visit.epoch));
    let caption = text.text(spec.label);
    let words = words(text, spec.label);
    let label =
        Hit::new(&format!("maskBrushLabel:{}", spec.id), words.reset_name.clone()).id(id.with("label")).enabled(enabled).show_at(ui, label_hit);
    let label = label.on_hover_text(words.reset.clone());
    ui.painter().text(label_rect.left_center(), Align2::LEFT_CENTER, caption, t.font(12.5), if enabled { t.text_label } else { t.text_disabled });
    let mut value = current;
    let track = Slider::new(Bind::bound(&mut value).reset(spec.default), spec.min..=spec.max)
        .id(id)
        .label(caption.to_owned())
        .step(spec.step)
        .enabled(enabled)
        .show_at(ui, track_rect);
    let focused = craft::ui::runtime::focus::focused_rec(ui.ctx());
    if let Some(focus) = focused.as_ref().filter(|focus| focus.stop.id == track.response.id && !focus.stop.text) {
        emitted.focus.push(focus.stop.root);
    }
    let number_spec = spec;
    let number_field = NumberField::new(words.value_name, Bind::given(Some(current)).reset(Some(spec.default)))
        .id(id.with("value"))
        .range(spec.min..=spec.max)
        .step(spec.step)
        .codec(NumberCodec::new(Reader::new(), usize::from(spec.decimals)).parse_with(move |text| typed_value(&number_spec, text)))
        .snap_typed(true)
        .fixed_decimals(usize::from(spec.decimals))
        .commit_decimals(usize::from(spec.decimals))
        .enabled(enabled)
        .show_at(ui, value_rect);
    for (prefix, response) in
        [("slider", &track.response), ("sliderValue", &number_field.response), ("sliderField", &number_field.response), ("sliderLabel", &label)]
    {
        register_response(format!("{prefix}:{}", spec.id), response.rect, response);
    }
    if enabled {
        let live_number =
            ui.input(|input| input.pointer.primary_down() || input.events.iter().any(|event| matches!(event, egui::Event::MouseWheel { .. })));
        for event in &number_field.events {
            match event {
                EditEvent::Begin { .. } => visit.number_start = live_number.then_some(current),
                EditEvent::Update { value: Some(next), .. } if visit.number_start.is_some() => value = *next,
                EditEvent::Commit { after, .. } | EditEvent::Set { after, .. } => {
                    if let Some(next) = after {
                        value = *next;
                    } else if let Some(before) = visit.number_start {
                        value = before;
                    }
                    visit.number_start = None;
                }
                EditEvent::Cancel { .. } => {
                    if let Some(before) = visit.number_start.take() {
                        value = before;
                    }
                }
                _ => {}
            }
        }
        if label.double_clicked() {
            value = spec.default;
            visit.number_start = None;
        }
    } else {
        visit.number_start = None;
    }
    ui.data_mut(|data| data.insert_temp(key, visit));
    if enabled && value.is_finite() && (value - current).abs() > 1e-12 {
        emitted.actions.push(BrushAction::SetField { owner, field, value: value.clamp(spec.min, spec.max) });
    }
    if enabled { Some(track.response.id) } else { None }
}

fn modes(ui: &mut Ui, model: &Brush, text: &Labels, emitted: &mut Emitted<BrushAction>) {
    let t = Tokens::get(ui.ctx());
    if model.workspace {
        let width = (ui.available_width() / 2.0).floor().min(88.0);
        ui.add_space((ui.available_width() - 2.0 * width).max(0.0));
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, (id, label)) in [("brushAdd", "Add"), ("brushErase", "Erase")].into_iter().enumerate() {
            let (_, rect) = ui.allocate_space(vec2(width, 25.0));
            if measuring(ui) {
                continue;
            }
            let active = model.erase == (i == 1);
            let response = HitArea::new(text.text(label).to_owned(), ui.scope_id().with(("mask-brush-mode", model.owner, id)))
                .widget(format!("button:{id}"))
                .selected(active)
                .enabled(ui.is_enabled())
                .show_at(ui, rect);
            material::segment(ui, &crate::theme::palette(ui, &t), &response.response, text.text(label), active, Join::at(i, 2));
            if real(ui) && ui.is_enabled() && response.clicked() && model.erase != (i == 1) {
                emitted.actions.push(BrushAction::SetMode { owner: model.owner, erase: i == 1 });
            }
        }
        return;
    }
    let owner = owner_id(model.owner);
    let add = text_button::show_owned(ui, "brushAdd", text.text("Add"), !model.erase, owner);
    if real(ui) && ui.is_enabled() && add.clicked() && model.erase {
        emitted.actions.push(BrushAction::SetMode { owner: model.owner, erase: false });
    }
    let erase = text_button::show_owned(ui, "brushErase", text.text("Erase"), model.erase, owner);
    if real(ui) && ui.is_enabled() && erase.clicked() && !model.erase {
        emitted.actions.push(BrushAction::SetMode { owner: model.owner, erase: true });
    }
}

/// Complete Brush settings: Add/Erase, Auto Mask, Pen Pressure and the four preference rows.
pub fn settings(ui: &mut Ui, model: &Brush, text: &Labels) -> Emitted<BrushAction> {
    let mut emitted = Emitted::default();
    let t = Tokens::get(ui.ctx());
    let margin = if model.workspace { egui::Margin::symmetric(9, 6) } else { egui::Margin { left: 24, right: 22, top: 6, bottom: 0 } };
    egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(text.text("Brush")).font(t.semibold(13.0)));
            modes(ui, model, text, &mut emitted);
        });
        if model.workspace {
            ui.add_space(5.0);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            check(
                ui,
                model.owner,
                Check { name: "brushAutoMask", label: "Auto Mask", hint: "Paint only areas like the one under the brush", value: model.auto_mask },
                text,
                &mut emitted,
            );
            check(
                ui,
                model.owner,
                Check {
                    name: "brushPressure",
                    label: "Pen Pressure",
                    hint: "A pen's pressure sets the size and flow of the brush",
                    value: model.pressure,
                },
                text,
                &mut emitted,
            );
        });
        for field in BrushField::ALL {
            let _ = scalar(ui, model.owner, model.revision, field, field.value(model), text, &mut emitted);
        }
    });
    if measuring(ui) {
        emitted.actions.clear();
        emitted.focus.clear();
    }
    emitted
}

/// Standalone Add/Erase selector for callers that draw the heading separately.
pub fn brush_modes(ui: &mut Ui, model: &Brush, text: &Labels) -> Emitted<BrushAction> {
    let mut emitted = Emitted::default();
    modes(ui, model, text, &mut emitted);
    if measuring(ui) {
        emitted.actions.clear();
    }
    emitted
}
