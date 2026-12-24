//! Convert Negative panel surface: mode, film preset, pickers, choices, sliders and reset actions.
use egui::{Color32, Id, RichText, Sense, Ui, vec2};
use lightcraft_workspace_api::{
    edit::EditPhase,
    negative::{Action, BALANCES, Balance, Change, Edit, LOOKS, Model, Picker, TONES, WBS},
};

use crate::{
    checkbox, form,
    labels::Labels,
    panel,
    slider::{self, Context},
    text_button,
    theme::Tokens,
    value_menu,
};

/// Every string painted by the Convert Negative panel.
pub const KEYS: &[&str] = &[
    "Convert Negative",
    "Film negative",
    "Simple",
    "Advanced",
    "Switch on to render this scan of a film negative as a positive.",
    "Film",
    "Film Base",
    "Gray Point",
    "Measured",
    "From Preset",
    "None",
    "Clear",
    "Clear Film Base",
    "Clear Gray Point",
    "Film Base color",
    "Gray Point color",
    "Pick the film base from the unexposed border",
    "Pick something that should be gray",
    "Measure",
    "Neutral",
    "Scene Color",
    "Tone",
    "Color",
    "White Balance",
    "As Shot",
    "Warm",
    "Cool",
    "Tungsten Film",
    "Measure Again",
    "Measure Selection as a Roll",
    "Done",
    "Lab Standard",
    "Lab Soft",
    "Lab Hard",
    "Lab Highlight Soft",
    "Lab Highlight Hard",
    "Lab Shadow Soft",
    "Lab Shadow Hard",
    "Linear",
    "Linear Deep",
    "Linear Flat",
    "Cinematic",
    "Cinematic Flat",
    "Cinematic Rich",
    "Lab Warm",
    "Lab Cool",
    "Print",
    "Clean",
    "The film base and levels are measured inside the crop, {} % in from each edge. Crop to the frame and measure again if the holder or the border shows.",
];

/// Host-owned selector state for one pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Host {
    /// The armed Film Base or Gray Point selector, if any.
    pub armed: Option<Picker>,
}

/// Typed actions and focus roots emitted by the panel.
#[derive(Default)]
pub struct Output {
    pub actions: Vec<Action>,
    pub focus: Vec<Id>,
}

fn padded(ui: &mut Ui, context: Context, add: impl FnOnce(&mut Ui)) {
    panel::padded(ui, context.workspace, add);
}

struct Choice<'a> {
    key: &'a str,
    label: &'a str,
    current: &'a str,
    options: &'a [(&'static str, &'static str)],
    from_preset: Option<&'a str>,
    context: Context,
    text: &'a Labels,
}

fn choice(ui: &mut Ui, choice: Choice<'_>) -> Option<&'static str> {
    let Choice { key, label, current, options, from_preset, context, text } = choice;
    let t = Tokens::get(ui.ctx());
    let from = from_preset.map(|preset| format!("{} ({})", text.text("From Preset"), text.text(preset)));
    let mut items: Vec<(usize, &str, &str)> = Vec::with_capacity(options.len() + 1);
    if let Some(from) = from.as_deref() {
        items.push((options.len(), from, "preset"));
    }
    items.extend(options.iter().enumerate().map(|(index, (value, name))| (index, text.text(name), *value)));
    let current = options.iter().position(|(value, _)| *value == current).unwrap_or(options.len());
    let id = format!("negative-{key}");
    let mut picked = None;
    padded(ui, context, |ui| {
        picked = ui
            .horizontal(|ui| {
                ui.label(RichText::new(text.text(label)).font(t.font(13.0)).color(t.text_dim));
                value_menu::value_menu(ui, &id, text.text(label), "", &items, current, None)
            })
            .inner;
    });
    picked.and_then(|index| options.get(index).map(|(value, _)| *value).or(Some("")))
}

fn picker_row(ui: &mut Ui, model: &Model, picker: Picker, armed: Option<Picker>, context: Context, text: &Labels, out: &mut Output) {
    let t = Tokens::get(ui.ctx());
    let interactive = !form::measuring(ui) && ui.is_enabled();
    let tool = picker.tool();
    let rgb = match picker {
        Picker::Base => model.base_rgb,
        Picker::Gray => model.gray_rgb,
    };
    let fallback = match picker {
        Picker::Base => model.base_fallback,
        Picker::Gray => model.gray_fallback,
    };
    padded(ui, context, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(text.text(picker.label())).font(t.font(13.0)).color(t.text_dim));
            let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
            let value = match rgb {
                Some([r, g, b]) => format!("RGB {r} {g} {b}"),
                None => text.text(fallback).to_string(),
            };
            ui.ctx().accesskit_node_builder(resp.id, |node| {
                node.set_role(egui::accesskit::Role::Image);
                node.set_label(text.text(picker.swatch_name()));
                node.set_value(value.clone());
            });
            match rgb {
                Some([red, green, blue]) => {
                    ui.painter().rect_filled(rect, 4.0, Color32::from_rgb(red, green, blue));
                    ui.painter().rect_stroke(rect, 4.0, egui::Stroke::new(1.0, t.text_dim), egui::StrokeKind::Inside);
                    resp.on_hover_text(value);
                }
                None => {
                    ui.painter().rect_stroke(rect, 4.0, egui::Stroke::new(1.0, t.text_dim), egui::StrokeKind::Inside);
                    ui.label(RichText::new(text.text(fallback)).font(t.font(12.0)).color(t.text_dim));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let active = armed == Some(picker);
                let tip = format!("{} ({})", text.text(picker.label()), text.text(picker.hint()));
                if crate::icon_button::show(ui, tool, crate::icons::Icon::Picker, vec2(28.0, 28.0), active, true, &tip).clicked() && interactive {
                    if active {
                        out.actions.push(Action::ClearTool);
                    } else {
                        out.actions.push(Action::ArmSelector { photo: model.photo, picker });
                    }
                }
                if rgb.is_some() {
                    let button = text_button::show_face(ui, picker.clear_id(), text.text("Clear"), false, text_button::Face::Quiet);
                    ui.ctx().accesskit_node_builder(button.response.id, |node| node.set_label(text.text(picker.clear_name()).to_owned()));
                    if button.clicked() && interactive {
                        let change = match picker {
                            Picker::Base => Change::ClearBase,
                            Picker::Gray => Change::ClearGray,
                        };
                        out.actions.push(Action::Set { photo: model.photo, change });
                    }
                }
            });
        });
    });
}

fn slider_action(model: &Model, control: &'static str, phase: EditPhase, value: f64) -> Action {
    Action::Edit(Edit { photo: model.photo, control, phase, value, interaction: None })
}

fn slider_rows(ui: &mut Ui, model: &Model, rows: &[lightcraft_workspace_api::edit::Slider], context: Context, text: &Labels, out: &mut Output) {
    let real = !form::measuring(ui);
    let enabled = ui.is_enabled();
    for spec in rows {
        let salt = Id::unique(("negative-field", model.photo.library, model.photo.id, spec.parameter.id));
        let result = slider::row(ui, spec, enabled, salt, None, context, text);
        if let Some(focus) = result.focus {
            out.focus.push(focus);
        }
        if !real || !enabled {
            continue;
        }
        let control = spec.parameter.id;
        let current = spec.parameter.value;
        if result.cancel {
            out.actions.push(slider_action(model, control, EditPhase::Cancel, current));
            continue;
        }
        if result.begin && result.end {
            if let Some(value) = result.value {
                out.actions.push(slider_action(model, control, EditPhase::Set, value));
            } else {
                out.actions.push(slider_action(model, control, EditPhase::Begin, current));
                out.actions.push(slider_action(model, control, EditPhase::End, current));
            }
        } else {
            if result.begin {
                out.actions.push(slider_action(model, control, EditPhase::Begin, current));
            }
            if let Some(value) = result.value {
                let phase = if result.end { EditPhase::Commit } else { EditPhase::Live };
                out.actions.push(slider_action(model, control, phase, value));
            } else if result.end {
                out.actions.push(slider_action(model, control, EditPhase::End, current));
            }
        }
    }
}

/// Draw the Convert Negative panel for `model` and return its typed actions.
pub fn panel_view(ui: &mut Ui, model: &Model, host: Host, context: Context, text: &Labels) -> Output {
    let t = Tokens::get(ui.ctx());
    let real = !form::measuring(ui);
    let mut output = Output::default();
    let interactive = real && ui.is_enabled();

    panel::header(ui, text.text("Convert Negative"));
    padded(ui, context, |ui| {
        let mut on = model.shown;
        if checkbox::labelled(ui, "check:negativeOn", text.text("Film negative"), &mut on) && interactive {
            output.actions.push(Action::Set { photo: model.photo, change: Change::Enabled(on) });
        }
        ui.add_space(6.0);
        ui.add_enabled_ui(!model.hidden, |ui| {
            ui.horizontal(|ui| {
                for (label, advanced) in [("Simple", false), ("Advanced", true)] {
                    let key = if advanced { "negativeMode-advanced" } else { "negativeMode-simple" };
                    if text_button::show(ui, key, text.text(label), model.advanced == advanced).clicked()
                        && interactive
                        && ui.is_enabled()
                        && model.advanced != advanced
                    {
                        output.actions.push(Action::Set { photo: model.photo, change: Change::Advanced(advanced) });
                    }
                }
            });
        });
    });
    if !model.shown {
        padded(ui, context, |ui| {
            ui.label(RichText::new(text.text("Switch on to render this scan of a film negative as a positive.")).color(t.text_dim));
            ui.add_space(6.0);
            if text_button::show(ui, "negative-done", text.text("Done"), false).clicked() && interactive {
                output.actions.push(Action::Done);
            }
        });
        return output;
    }
    padded(ui, context, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(text.text("Film")).font(t.font(13.0)).color(t.text_dim));
            let items: Vec<(&str, &str, &str)> = model.presets.iter().map(|name| (*name, *name, *name)).collect();
            if let Some(name) = value_menu::value_menu(ui, "negative-preset", text.text("Film"), "", &items, model.preset.as_str(), None)
                && interactive
            {
                output.actions.push(Action::Set { photo: model.photo, change: Change::Preset(name.to_owned()) });
            }
        });
    });
    if model.advanced {
        picker_row(ui, model, Picker::Base, host.armed, context, text, &mut output);
        picker_row(ui, model, Picker::Gray, host.armed, context, text, &mut output);
        let balance = if model.measure_neutral { "neutral" } else { "scene" };
        if let Some(picked) =
            choice(ui, Choice { key: "balance", label: "Measure", current: balance, options: &BALANCES, from_preset: None, context, text })
            && interactive
        {
            let balance = if picked == "neutral" { Balance::Neutral } else { Balance::Scene };
            output.actions.push(Action::Set { photo: model.photo, change: Change::Balance(balance) });
        }
    }
    slider_rows(ui, model, &model.simple, context, text, &mut output);
    if model.advanced {
        panel::divider(ui);
        if let Some(picked) = choice(
            ui,
            Choice { key: "tone", label: "Tone", current: &model.tone, options: &TONES, from_preset: Some(model.tone_default), context, text },
        ) && interactive
        {
            let tone = (!picked.is_empty()).then(|| picked.to_owned());
            output.actions.push(Action::Set { photo: model.photo, change: Change::Tone(tone) });
        }
        if let Some(picked) = choice(
            ui,
            Choice { key: "look", label: "Color", current: &model.look, options: &LOOKS, from_preset: Some(model.look_default), context, text },
        ) && interactive
        {
            let look = (!picked.is_empty()).then(|| picked.to_owned());
            output.actions.push(Action::Set { photo: model.photo, change: Change::Look(look) });
        }
        let wb = if model.wb.is_empty() { "as_is" } else { model.wb.as_str() };
        if let Some(picked) = choice(ui, Choice { key: "wb", label: "White Balance", current: wb, options: &WBS, from_preset: None, context, text })
            && interactive
        {
            output.actions.push(Action::Set { photo: model.photo, change: Change::Wb(picked.to_owned()) });
        }
        slider_rows(ui, model, &model.advanced_rows, context, text, &mut output);
    }
    panel::divider(ui);
    padded(ui, context, |ui| {
        ui.horizontal(|ui| {
            if text_button::show(ui, "negative-measure", text.text("Measure Again"), false).clicked() && interactive {
                output.actions.push(Action::Set { photo: model.photo, change: Change::Measure });
            }
            if text_button::show(ui, "negative-done", text.text("Done"), false).clicked() && interactive {
                output.actions.push(Action::Done);
            }
        });
        if model.selection_count > 1
            && text_button::show(ui, "negative-roll", text.text("Measure Selection as a Roll"), false).clicked()
            && interactive
        {
            output.actions.push(Action::Set { photo: model.photo, change: Change::MeasureRoll });
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(text.format(
                "The film base and levels are measured inside the crop, {} % in from each edge. Crop to the frame and measure again if the holder or the border shows.",
                &[("", format!("{}", model.border_percent))],
            ))
            .font(t.font(12.0))
            .color(t.text_dim),
        );
    });
    output
}
