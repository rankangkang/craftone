//! Thin adapter between the Edit panel session and the independent top-level Color view.
use std::sync::Arc;

use lightcraft_catalog::PhotoId;
use lightcraft_develop::Section;
use lightcraft_workspace_runtime::photos;
use lightcraft_workspace_ui::{basic, color as view, labels::Labels};

use crate::LightcraftApp;

fn keys() -> impl Iterator<Item = &'static str> {
    basic::KEYS.iter().copied().chain(lightcraft_develop::controls::in_section(Section::Color).map(|spec| spec.label))
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    super::basic::words(ctx, "workspace-color-words", keys())
}

pub(super) fn panel(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let photo = photos::key(app.runtime().session(), id);
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.color.read(runtime.session(), photo)
    };
    let Some(model) = model else { return };
    let ctx = ui.ctx().clone();
    let text = words(&ctx);
    let scope = crate::workspace::parameter_scope(ui, egui::Id::unique(photo));
    let shown = view::show(ui, &model, scope, &text, crate::widgets::text_field::options(&ctx));
    for placed in shown.rows {
        let Some(scalar) = model.scalars.get(placed.index) else { continue };
        super::basic::apply_placed(app, ui, model.photo, scalar, placed, &text);
    }
}
