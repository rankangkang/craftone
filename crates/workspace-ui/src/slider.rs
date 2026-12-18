//! Shared numeric rows for the retouch panels: the legacy Craft `SliderField` and the compact
//! workspace parameter row, with the same automation ids and edit summary.
use craft::behavior::{EditEvent, EditEvents, Mixed, NumberCodec, Proposal, Reader};
use craft::ui::contract::{Bind, Props as _, Show as _, Sizing};
use craft::ui::form::SliderField;
use craft::ui::runtime::env::{WheelScope, with_env};
use craft::ui::runtime::keys::{ScalarKeyPolicy, ScalarKeyTrigger};
use craft::ui::value_drag::{DragModifier, DragModifiers, Slider as SdkSlider};
use egui::{Id, Rect, Ui, vec2};
use lightcraft_workspace_api::edit::{Motion, Parameter, Slider};

use crate::{
    form,
    labels::Labels,
    number, parameter,
    registry::{self, WidgetHit},
    text_field::{self, Options},
    theme::{self, Tokens},
};

/// Which presentation the host uses and the workspace owner epoch that scopes its rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context {
    pub workspace: bool,
    pub epoch: u64,
}

/// One row's interaction summary, in the units the model stores.
#[derive(Default, Debug, Clone, Copy)]
pub struct SliderOut {
    pub value: Option<f64>,
    pub begin: bool,
    pub end: bool,
    pub cancel: bool,
    /// The real egui focus root when a slider owns the keyboard, for the host shortcut gate.
    pub focus: Option<Id>,
}

fn snap(spec: Parameter, value: f64) -> f64 {
    if !value.is_finite() {
        return spec.default;
    }
    let step = spec.step.max(1e-9);
    ((value / step).round() * step).clamp(spec.min, spec.max)
}

/// Parse a typed number on a control's steps and range.
pub fn typed(spec: Parameter, text: &str) -> Option<f64> {
    number::numeric_input(text).map(|value| snap(spec, value))
}

fn nudge_unit(spec: Parameter) -> f64 {
    let step = spec.step.max(1e-9);
    ((spec.max - spec.min) / 200.0 / step).round().max(1.0) * step
}

fn resolve_display(spec: Parameter, current: f64, motion: Motion) -> f64 {
    let raw = match motion {
        Motion::Reset => return spec.default,
        Motion::Position(position) => spec.min + position.clamp(0.0, 1.0) * (spec.max - spec.min),
        Motion::Nudge(steps) => current + steps * nudge_unit(spec),
        Motion::Typed(value) => value,
    };
    snap(spec, raw)
}

fn shown(slider: &Slider, value: f64) -> String {
    let text = format!("{:.*}", usize::from(slider.decimals), value);
    if value.is_finite() && !text.bytes().any(|b| matches!(b, b'1'..=b'9')) {
        return text.trim_start_matches('-').to_string();
    }
    if value > 0.0 && slider.parameter.min < 0.0 { format!("+{text}") } else { text }
}

fn summarize(events: &EditEvents<f64>, current: f64) -> SliderOut {
    let mut out = SliderOut::default();
    let mut shown = current;
    let mut land = |out: &mut SliderOut, value: f64| {
        if value.is_finite() && (value - shown).abs() > 1e-12 {
            out.value = Some(value);
            shown = value;
        }
    };
    for event in events {
        match event {
            EditEvent::Begin { .. } => out.begin = true,
            EditEvent::Update { value, .. } => land(&mut out, *value),
            EditEvent::Commit { after, .. } => {
                land(&mut out, *after);
                out.end = true;
            }
            EditEvent::Set { after, .. } => {
                land(&mut out, *after);
                out.begin = true;
                out.end = true;
            }
            EditEvent::Cancel { before, .. } => {
                if let Some(Mixed::Same(before)) = before {
                    land(&mut out, *before);
                }
                out.cancel = true;
            }
            _ => {}
        }
    }
    out
}

fn key_went_down(ctx: &egui::Context, code: &str, key: Id) -> bool {
    let down = craft::ui::runtime::keys::held(ctx).iter().any(|held| held.code_name() == code);
    let was = ctx.data_mut(|data| {
        let was = data.get_temp::<bool>(key).unwrap_or(false);
        data.insert_temp(key, down);
        was
    });
    down && !was
}

fn hint(ui: &Ui, owner: Id, area: Rect, text: Option<&str>) {
    let pass = ui.ctx().cumulative_pass_nr();
    let shown = owner.with("lc-reset-hint-pass");
    if ui.ctx().data(|data| data.get_temp::<u64>(shown)) == Some(pass) {
        return;
    }
    ui.ctx().data_mut(|data| data.insert_temp(shown, pass));
    let at = ui.ctx().pointer_hover_pos().filter(|at| area.is_finite() && area.contains(*at));
    let pressed = ui.input(|input| input.pointer.any_down());
    let tip = text.map(|text| craft::ui::contract::Tooltip::from(text.to_owned()));
    craft::ui::contract::tooltip::at_pointer(ui, owner, tip.as_ref(), at, pressed);
}

fn widget_hit(ctx: &egui::Context, id: Id, rect: Rect, enabled: bool, layer: Option<egui::LayerId>, clip: Rect) -> Option<WidgetHit> {
    if let Some(response) = ctx.read_response(id) {
        return Some(WidgetHit { id: response.id, layer_id: response.layer_id, interact_rect: response.interact_rect, enabled: response.enabled() });
    }
    let layer_id = layer?;
    Some(WidgetHit { id, layer_id, interact_rect: rect.intersect(clip), enabled })
}

struct Legacy<'a> {
    slider: &'a Slider,
    row_id: Id,
    name: &'a str,
    enabled: bool,
    layer: Option<egui::LayerId>,
}

fn publish(ui: &Ui, row: &Legacy<'_>, events: &EditEvents<f64>, record: &craft::ui::runtime::inspect::Recorded, text: &Labels) -> Option<Id> {
    let spec = row.slider.parameter;
    let ctx = ui.ctx();
    let focused = craft::ui::runtime::focus::focused_rec(ctx);
    let reset_hint = text.format("{name} — double-click to reset it", &[("name", row.name.to_owned())]);
    let value_name = text.format("{name} value", &[("name", row.name.to_owned())]);
    let mut number_focus = None;
    let mut slider_focus = None;
    let ended = events.iter().any(|event| matches!(event, EditEvent::Set { .. } | EditEvent::Commit { .. } | EditEvent::Cancel { .. }));
    let keyed = key_went_down(ctx, "Enter", Id::unique(("lc-slider-enter-down", spec.id)).with(row.row_id))
        | key_went_down(ctx, "Escape", Id::unique(("lc-slider-escape-down", spec.id)).with(row.row_id));
    let pending_key = Id::unique(("lc-slider-blur-pending", spec.id)).with(row.row_id);
    let pending = ctx.data_mut(|data| data.remove_temp::<bool>(pending_key)).unwrap_or(false);
    let giving_back = ended || keyed || pending;
    for (index, element) in record.elements.iter().enumerate() {
        let Some(facts) = &element.facts else { continue };
        if element.component == "MenuItem" {
            let paste = craft::ui::runtime::commands::resolve(ctx, craft::ui::runtime::commands::EditCommands::Paste);
            if element.part.is_none()
                && facts.name.as_deref() == Some(paste.label.as_ref())
                && let Some(response) = ctx.read_response(element.id)
            {
                registry::register_response(format!("sliderField:{}:paste", spec.id), element.rect, &response);
            }
            continue;
        }
        let prefix = match facts.role.as_str() {
            "Slider" => "slider",
            "SpinButton" => "sliderValue",
            "Label" => "sliderLabel",
            _ => continue,
        };
        let rect = record.stop_rect(index).unwrap_or(element.rect);
        let Some(mut hit) = widget_hit(ctx, element.id, rect, row.enabled && ui.is_enabled(), row.layer, ui.clip_rect()) else { continue };
        let focus = focused.as_ref().filter(|focused| focused.stop.id == element.id);
        let mut target = rect;
        match prefix {
            "slider" => {
                ctx.accesskit_node_builder(element.id, |node| node.set_label(row.name.to_owned()));
                if let Some(thumb) =
                    record.hits.iter().find(|hit| hit.owner == element.id && hit.part.is_some_and(|part| part.key == SdkSlider::THUMB))
                {
                    target = rect.shrink2(vec2((thumb.bounds.width() * 0.5).min(rect.width() * 0.5), 0.0));
                    ctx.data_mut(|data| data.insert_temp(row.row_id.with("span"), target.width()));
                    registry::register_hit(ctx, format!("sliderThumb:{}", spec.id), thumb.bounds, hit);
                    hint(ui, element.id, thumb.bounds, row.enabled.then_some(reset_hint.as_str()));
                }
                if let Some(focus) = focus
                    && !focus.stop.text
                {
                    slider_focus = Some(focus.stop.root);
                }
            }
            "sliderValue" => {
                if let Some(focus) = focus {
                    number_focus = Some(focus.stop.root);
                }
                ctx.accesskit_node_builder(element.id, |node| {
                    node.set_label(value_name.clone());
                    node.set_description(text.text("Click to type a value, drag to change it").to_owned());
                });
            }
            _ => {
                hint(ui, element.id, rect, row.enabled.then_some(reset_hint.as_str()));
            }
        }
        if prefix == "sliderValue" {
            hit.enabled = row.enabled && ui.is_enabled();
        }
        registry::register_hit(ctx, format!("{prefix}:{}", spec.id), target, hit);
        if prefix == "sliderValue" && focus.is_some_and(|focus| focus.stop.text) && !giving_back {
            registry::register_hit(ctx, format!("sliderField:{}", spec.id), target, hit);
        }
    }
    if let Some(root) = number_focus
        && giving_back
    {
        text_field::blur_id(ctx, root);
    } else if keyed && number_focus.is_none() && ui.input(|input| input.pointer.any_released()) {
        ctx.data_mut(|data| data.insert_temp(pending_key, true));
    }
    slider_focus
}

fn legacy(ui: &mut Ui, slider: &Slider, enabled: bool, salt: Id, record_key: Option<Id>, text: &Labels) -> SliderOut {
    let spec = slider.parameter;
    let name = text.text(slider.label).to_owned();
    let row_id = ui.scope_id().with(("lc-slider", spec.id, salt));
    let span = ui.data(|data| data.get_temp::<f32>(row_id.with("span"))).unwrap_or(ui.available_width() - 46.0 - 14.0).max(1.0);
    let scrub_rate = f64::from((spec.max - spec.min).max(1e-12) as f32) / f64::from(span);
    let nudge = nudge_unit(spec);
    let policy = ScalarKeyPolicy::new(nudge).model_step(spec.step).shift_factor(5.0).trigger(ScalarKeyTrigger::HoveredOrFocused);
    let number_spec = spec;
    let bind = Bind::given(spec.value).reset(spec.default);
    let value_hint = text.text("Click to type a value, drag to change it").to_owned();
    let record_id = record_key.unwrap_or_else(|| row_id.with("record"));
    let ((events, layer), record) = craft::ui::runtime::inspect::record(ui, record_id, |ui| {
        with_env(
            ui,
            |set| {
                set.wheel = Some(WheelScope::Directional);
                set.size = Some(craft::theme::ControlSize::Sm);
            },
            |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin { left: 24, right: 22, top: 0, bottom: 0 })
                    .show(ui, |ui| {
                        let width = ui.available_width().max(1.0);
                        let mut field = SliderField::new(name.clone(), bind, spec.min..=spec.max)
                            .id(row_id)
                            .step(spec.step)
                            .wheel_step(nudge)
                            .key_policy(policy)
                            .pointer_model_step(spec.step)
                            .scrub_step(scrub_rate)
                            .pointer_modifiers(DragModifiers::new(Some(DragModifier::Shift), None))
                            .number_codec(
                                NumberCodec::new(Reader::new(), usize::from(slider.decimals)).parse_with(move |text| typed(number_spec, text)),
                            )
                            .fill(false)
                            .tooltip(value_hint)
                            .enabled(enabled)
                            .sizing(Sizing::FillWidth);
                        let size = field.measure_in(ui, Proposal::Width(width));
                        let (_, room) = ui.allocate_space(vec2(width, size.y));
                        let out = field.show_at(ui, room);
                        let layer = out.response.layer_id;
                        (out.edit.events, layer)
                    })
                    .inner
            },
        )
    });
    ui.ctx().data_mut(|data| data.insert_temp(row_id.with("layer"), layer));
    if form::measuring(ui) {
        return SliderOut::default();
    }
    let mut out = summarize(&events, spec.value);
    if let Some(record) = record {
        let row = Legacy { slider, row_id, name: &name, enabled, layer: Some(layer) };
        out.focus = publish(ui, &row, &events, &record, text);
    }
    out
}

fn compact(ui: &mut Ui, slider: &Slider, enabled: bool, salt: Id, record: Option<Id>, context: Context, text: &Labels) -> SliderOut {
    let t = Tokens::get(ui.ctx());
    let palette = theme::palette(ui, &t);
    let name = text.text(slider.label);
    let mut model = slider.parameter;
    model.enabled = enabled && model.enabled;
    let stops = crate::number::track_stops(&slider.ramp);
    let style = parameter::Style { palette: &palette, height: t.slider_row_h, plain: t.track, stops: stops.as_deref() };
    let reset = text.format("{name} — double-click to reset it", &[("name", name.to_owned())]);
    let value_hint = text.text("Click to type a value, drag to change it");
    let reset_name = text.format("Reset {name}", &[("name", name.to_owned())]);
    let value_name = text.format("{name} value", &[("name", name.to_owned())]);
    let labels = parameter::Labels {
        caption: name,
        spoken: name,
        shown: &slider.shown,
        reset: &reset,
        value_hint,
        reset_name: &reset_name,
        value_name: &value_name,
    };
    let id = ui.scope_id().with((slider.parameter.id, context.epoch, salt));
    let row = parameter::row(ui, &style, id, model, labels);
    if form::measuring(ui) {
        row.paint(ui, &style, name, &slider.shown, model, parameter::Readout::Value);
        return SliderOut::default();
    }
    let parts = row.parts();
    if let Some(key) = record {
        ui.data_mut(|data| data.insert_temp(key, parts));
    }
    registry::register_response(format!("sliderLabel:{}", slider.parameter.id), parts.label, &row.label);
    registry::register_response(format!("slider:{}", slider.parameter.id), parts.track, &row.track);
    registry::register_response(format!("sliderValue:{}", slider.parameter.id), parts.value, &row.value_response);
    let range = text.format("Enter a number from {min} to {max}. Esc cancels.", &[("min", model.min.to_string()), ("max", model.max.to_string())]);
    let input_text = number::Text { value_name: &value_name, range_hint: &range, control_id: slider.parameter.id };
    let edited = number::edit(ui, &row, &slider.shown, &input_text, menu_options(text));
    let mut out = SliderOut { begin: edited.input.begin, end: edited.input.end, cancel: edited.input.cancel, ..Default::default() };
    if edited.focused {
        out.focus = Some(id);
    }
    if let Some(motion) = edited.input.motion {
        let next = resolve_display(model, model.value, motion);
        if (next - model.value).abs() > 1e-12 || matches!(motion, Motion::Reset) {
            out.value = Some(next);
        } else if edited.input.begin && edited.input.end {
            out = SliderOut { focus: out.focus, ..Default::default() };
        }
    }
    let next = out.value.unwrap_or(model.value);
    let next_shown = out.value.map(|value| shown(slider, value));
    let next_shown = next_shown.as_deref().unwrap_or(&slider.shown);
    model.value = next;
    let span = (model.max - model.min).max(1e-12);
    model.position = ((model.value - model.min) / span).clamp(0.0, 1.0);
    let state = if edited.invalid {
        parameter::Readout::Invalid
    } else if edited.typing {
        parameter::Readout::Typing
    } else {
        parameter::Readout::Value
    };
    row.paint(ui, &style, name, next_shown, model, state);
    if edited.invalid {
        number::error(ui, &row, &slider.shown, &input_text);
    }
    out
}

/// Text-edit menu strings for the numeric editor.
pub fn menu_options(text: &Labels) -> Options<'_> {
    Options { menu: [text.text("Cut"), text.text("Copy"), text.text("Paste"), text.text("Select All")], edges: None }
}

/// Draw one numeric row and return its edit summary.
pub fn row(ui: &mut Ui, slider: &Slider, enabled: bool, salt: Id, record: Option<Id>, context: Context, text: &Labels) -> SliderOut {
    if context.workspace { compact(ui, slider, enabled, salt, record, context, text) } else { legacy(ui, slider, enabled, salt, record, text) }
}

/// Read-only display of a slider's current value, for speculative passes and captions.
pub fn display(slider: &Slider, value: f64) -> String {
    shown(slider, value)
}

/// User-facing keys used by the shared row.
pub const KEYS: &[&str] = &[
    "Click to type a value, drag to change it",
    "{name} value",
    "{name} — double-click to reset it",
    "Reset {name}",
    "Enter a number from {min} to {max}. Esc cancels.",
    "Cut",
    "Copy",
    "Paste",
    "Select All",
];
