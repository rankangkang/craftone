//! A contact sheet of actual candidate mattes, not portraits or cached face IDs.
use super::{LightcraftApp, json, register, vec2};
use crate::i18n::tr;
use lightcraft_engine::segment::People;

#[derive(Clone)]
struct Choices {
    batch: String,
    selected: Vec<bool>,
    previews: Vec<egui::TextureHandle>,
    separate: bool,
    part: Option<&'static str>,
}

impl Choices {
    fn new(ui: &egui::Ui, people: &People) -> Self {
        let previews = people
            .candidates
            .iter()
            .map(|c| {
                let n = c.seg.side as usize;
                let v = c.seg.logits().unwrap_or_default();
                let gray: Vec<u8> = (0..64 * 64)
                    .map(|i| {
                        let x = ((i % 64) * 2 + 1) * n / 128;
                        let y = ((i / 64) * 2 + 1) * n / 128;
                        let l = v.get(y * n + x).copied().unwrap_or(-16.);
                        (255. / (1. + (-l).exp())) as u8
                    })
                    .collect();
                ui.ctx().load_texture("person-selection", egui::ColorImage::from_gray([64, 64], &gray), egui::TextureOptions::LINEAR)
            })
            .collect();
        Self { batch: people.batch.clone(), selected: vec![false; people.candidates.len()], previews, part: None, separate: true }
    }
}

pub(super) fn start(app: &mut LightcraftApp, ui: &egui::Ui) {
    if let Err(e) = app.run_typed("mask.findPeople", json!({})) {
        app.ai_error(ui.ctx(), e, Some(("findPeople", "new")));
    }
}

pub(super) fn picker(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let state = ui.make_persistent_id("person-selection");
    let Some(list) = app.session.people_candidates() else {
        ui.data_mut(|d| d.remove::<Choices>(state));
        if app.ui.workflow.is_some() && crate::button::Button::new("Find People").small().widget("button:findPeople").show(ui).clicked() {
            start(app, ui);
        }
        return;
    };
    if list.pending {
        if ui.button(tr("Cancel")).clicked() {
            let _ = app.run("mask.dismissPeople", json!({}));
        }
        return;
    }
    let mut choices = ui.data(|d| d.get_temp::<Choices>(state)).filter(|s| s.batch == list.batch).unwrap_or_else(|| Choices::new(ui, list));
    ui.label(tr("Choose people"));
    egui::ScrollArea::vertical().id_salt("detected-people").max_height(156.).show(ui, |ui| {
        for (i, (texture, selected)) in choices.previews.iter().zip(&mut choices.selected).enumerate() {
            ui.horizontal(|ui| {
                let picture = ui.image((texture.id(), vec2(44., 44.)));
                picture.on_hover_ui(|ui| {
                    ui.image((texture.id(), vec2(148., 148.)));
                });
                let r = ui.checkbox(selected, format!("{} {}", tr("Person"), i + 1));
                register(ui, format!("maskPerson:{}", i + 1), r.rect);
            });
        }
    });
    let chosen: Vec<_> = choices.selected.iter().enumerate().filter_map(|(i, &yes)| yes.then_some(i + 1)).collect();
    let mut parts = vec![(None, "Whole person", "whole")];
    parts.extend(lightcraft_engine::cmd::PERSON_PARTS.iter().map(|&(key, label, _)| (Some(key), label, key)));
    if let Some(selection) = crate::widgets::labeled_dropdown(ui, "personPart", "Part", "", &parts, choices.part) {
        choices.part = selection;
    }
    ui.checkbox(&mut choices.separate, tr("Separate masks"));
    let cancel = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(!chosen.is_empty() && !app.session.segmenter.busy(), egui::Button::new(tr("Create"))).clicked()
            && let Err(e) =
                app.run("mask.createPeople", json!({"batch":choices.batch,"people":chosen,"separate":choices.separate,"part":choices.part}))
        {
            app.toast_error(ui.ctx(), e);
        }
        if ui.button(tr("Cancel")).clicked() || cancel {
            let _ = app.run("mask.dismissPeople", json!({}));
        }
    });
    ui.data_mut(|d| d.insert_temp(state, choices));
}
