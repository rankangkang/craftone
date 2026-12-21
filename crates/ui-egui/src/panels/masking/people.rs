//! Host textures for the People candidate picker.
use lightcraft_engine::segment::People;
use lightcraft_workspace_api::masking::CreateAction;
use lightcraft_workspace_ui::labels::Labels;

use crate::LightcraftApp;

#[derive(Clone)]
struct Previews {
    batch: String,
    textures: Vec<egui::TextureHandle>,
}

fn previews_id() -> egui::Id {
    egui::Id::unique("mask-people-candidate-textures")
}

fn build_textures(ui: &egui::Ui, people: &People) -> Vec<egui::TextureHandle> {
    people
        .candidates
        .iter()
        .map(|candidate| {
            let n = candidate.seg.side as usize;
            let values = candidate.seg.logits().unwrap_or_default();
            let gray: Vec<u8> = (0..64 * 64)
                .map(|i| {
                    let x = ((i % 64) * 2 + 1) * n / 128;
                    let y = ((i / 64) * 2 + 1) * n / 128;
                    let l = values.get(y * n + x).copied().unwrap_or(-16.0);
                    (255.0 / (1.0 + (-l).exp())) as u8
                })
                .collect();
            ui.ctx().load_texture("person-selection", egui::ColorImage::from_gray([64, 64], &gray), egui::TextureOptions::LINEAR)
        })
        .collect()
}

fn textures(app: &LightcraftApp, ui: &egui::Ui, pending: bool) -> Vec<egui::TextureId> {
    if pending {
        return Vec::new();
    }
    let Some(list) = app.runtime().session().people_candidates() else {
        ui.ctx().data_mut(|data| data.remove::<Previews>(previews_id()));
        return Vec::new();
    };
    let cached = ui
        .ctx()
        .data(|data| data.get_temp::<Previews>(previews_id()))
        .filter(|cached| cached.batch == list.batch && cached.textures.len() == list.candidates.len());
    let shown = cached.unwrap_or_else(|| Previews { batch: list.batch.clone(), textures: build_textures(ui, list) });
    let ids = shown.textures.iter().map(egui::TextureHandle::id).collect();
    ui.ctx().data_mut(|data| data.insert_temp(previews_id(), shown));
    ids
}

/// Draw the contact sheet with the host's candidate textures and return its actions.
pub(super) fn picker(app: &mut LightcraftApp, ui: &mut egui::Ui, text: &Labels) -> Vec<CreateAction> {
    let Some(model) = super::adapter::people(app) else {
        ui.ctx().data_mut(|data| data.remove::<Previews>(previews_id()));
        return Vec::new();
    };
    let textures = textures(app, ui, model.pending);
    lightcraft_workspace_ui::masking::people_picker(ui, &model, &textures, text).actions
}

/// Candidate textures for the workspace browser's picker block.
pub(super) fn texture_ids(app: &LightcraftApp, ui: &egui::Ui) -> Vec<egui::TextureId> {
    let pending = app.runtime().session().people_candidates().is_some_and(|list| list.pending);
    textures(app, ui, pending)
}
