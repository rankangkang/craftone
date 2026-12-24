//! The People candidate picker: selection checkboxes, hover zoom, part and separate-mask options.
use craft::behavior::Proposal;
use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Props as _, Show as _};
use egui::{RichText, Ui, vec2};

use lightcraft_workspace_api::masking::{CreateAction, PeoplePicker};

use super::Emitted;
use crate::{form::measuring, labels::Labels, registry::register_response, theme::Tokens, value_menu};

#[derive(Clone)]
struct Choices {
    batch: String,
    selected: Vec<bool>,
    separate: bool,
    part: Option<&'static str>,
}

impl Choices {
    fn fresh(model: &PeoplePicker) -> Self {
        Self { batch: model.batch.clone(), selected: vec![false; model.candidates], separate: true, part: None }
    }
}

fn person_picture(ui: &mut Ui, texture: egui::TextureId) {
    let picture = ui.image((texture, vec2(44.0, 44.0)));
    picture.on_hover_ui(|ui| {
        ui.image((texture, vec2(148.0, 148.0)));
    });
}

/// Draw the candidate contact sheet. Candidate selection, part and separate masks live in view
/// state keyed by the batch; the host supplies candidate textures and runs the emitted action.
pub fn people_picker(ui: &mut Ui, model: &PeoplePicker, textures: &[egui::TextureId], text: &Labels) -> Emitted<CreateAction> {
    let mut emitted = Emitted::default();
    let t = Tokens::get(ui.ctx());
    let live = !measuring(ui);
    if model.pending {
        if live && ui.is_enabled() && ui.button(text.text("Cancel")).clicked() {
            emitted.actions.push(CreateAction::DismissPeople { photo: model.photo });
        }
        return emitted;
    }
    let state = egui::Id::unique("mask-people-selection");
    let mut choices = ui
        .data(|data| data.get_temp::<Choices>(state))
        .filter(|choices| choices.batch == model.batch && choices.selected.len() == model.candidates)
        .unwrap_or_else(|| Choices::fresh(model));
    ui.label(RichText::new(text.text("Choose people")).color(t.text_label));
    egui::ScrollArea::vertical().id_salt("detected-people").max_height(156.0).show(ui, |ui| {
        for index in 0..model.candidates {
            ui.horizontal(|ui| {
                if let Some(texture) = textures.get(index).copied() {
                    person_picture(ui, texture);
                }
                let label = format!("{} {}", text.text("Person"), index + 1);
                let mut checkbox = Checkbox::new(Bind::given(choices.selected[index]))
                    .id_salt(("mask-person", model.batch.clone(), index))
                    .label(label)
                    .enabled(live && ui.is_enabled());
                if measuring(ui) {
                    let size = checkbox.measure_in(ui, Proposal::Ideal);
                    ui.allocate_space(size);
                } else {
                    let shown = checkbox.show(ui);
                    register_response(format!("maskPerson:{}", index + 1), shown.response.rect, &shown.response);
                    if live
                        && ui.is_enabled()
                        && let Some(next) = shown.events.committed().copied()
                        && choices.selected.get(index).is_some_and(|selected| *selected != next)
                        && let Some(slot) = choices.selected.get_mut(index)
                    {
                        *slot = next;
                    }
                }
            });
        }
    });
    let chosen: Vec<u32> = choices.selected.iter().enumerate().filter_map(|(index, selected)| selected.then_some(index as u32 + 1)).collect();
    let mut items: Vec<(Option<&'static str>, &str, &'static str)> = Vec::with_capacity(model.parts.len() + 1);
    items.push((None, text.text("Whole person"), "whole"));
    for part in &model.parts {
        items.push((Some(part.key), text.text(part.label), part.key));
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(text.text("Part")).color(t.text_dim));
        if let Some(selected) = value_menu::value_menu(ui, "personPart", text.text("Part"), "", &items, choices.part, None)
            && live
            && ui.is_enabled()
        {
            choices.part = selected;
        }
    });
    let mut checkbox = Checkbox::new(Bind::given(choices.separate))
        .id_salt(("mask-person-separate", model.batch.clone()))
        .label(text.text("Separate masks").to_owned())
        .enabled(live && ui.is_enabled());
    if measuring(ui) {
        let size = checkbox.measure_in(ui, Proposal::Ideal);
        ui.allocate_space(size);
    } else {
        let shown = checkbox.show(ui);
        register_response("maskPerson:separate", shown.response.rect, &shown.response);
        if live
            && ui.is_enabled()
            && let Some(next) = shown.events.committed().copied()
            && next != choices.separate
        {
            choices.separate = next;
        }
    }
    let cancel = live && super::take_overlay_escape(ui.ctx());
    let mut create = false;
    let mut dismiss = cancel;
    ui.horizontal_wrapped(|ui| {
        let enabled = !chosen.is_empty() && !model.busy && ui.is_enabled();
        let create_button =
            Button::new(text.text("Create").to_owned()).id_salt(("mask-people-create", model.batch.clone())).enabled(enabled).show(ui);
        if !measuring(ui) {
            register_response("button:createPeople", create_button.response.rect, &create_button.response);
            if live && ui.is_enabled() && create_button.clicked() {
                create = true;
            }
        }
        let cancel_button = Button::new(text.text("Cancel").to_owned()).id_salt("mask-people-cancel").show(ui);
        if !measuring(ui) {
            register_response("button:cancelPeople", cancel_button.response.rect, &cancel_button.response);
            if live && ui.is_enabled() && cancel_button.clicked() {
                dismiss = true;
            }
        }
    });
    if live {
        if create {
            emitted.actions.push(CreateAction::CreatePeople {
                photo: model.photo,
                batch: model.batch.clone(),
                people: chosen,
                separate: choices.separate,
                part: choices.part.map(str::to_owned),
            });
        } else if dismiss {
            emitted.actions.push(CreateAction::DismissPeople { photo: model.photo });
        }
        ui.data_mut(|data| data.insert_temp(state, choices));
    }
    emitted
}
