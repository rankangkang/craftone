//! Thin adapter between the Edit panel session and the independent Light/HDR/SDR view.
use std::sync::Arc;

use lightcraft_catalog::PhotoId;
use lightcraft_develop::Section;
use lightcraft_workspace_api::light::{Action, HDR_MAX_ROW};
use lightcraft_workspace_runtime::{light as runtime, photos};
use lightcraft_workspace_ui::{basic, labels::Labels, light as view};

use crate::LightcraftApp;

fn keys() -> impl Iterator<Item = &'static str> {
    view::KEYS
        .iter()
        .copied()
        .chain(basic::KEYS.iter().copied())
        .chain(lightcraft_develop::controls::in_section(Section::Light).map(|spec| spec.label))
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    super::basic::words(ctx, "workspace-light-words", keys())
}

pub(super) fn panel(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let photo = photos::key(app.runtime().session(), id);
    let state = runtime::State { hdr_visualize: app.ui.hdr_visualize, sdr_open: app.ui.flyout_open("sdrRendition") };
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.light.read(runtime.session(), photo, state)
    };
    let Some(model) = model else { return };
    let ctx = ui.ctx().clone();
    let text = words(&ctx);
    let scope = crate::workspace::parameter_scope(ui, egui::Id::unique(photo));
    let shown = view::show(ui, &model, scope, &text, crate::widgets::text_field::options(&ctx));
    for placed in shown.rows {
        let Some(scalar) = model.rows.get(placed.index) else { continue };
        if placed.index == HDR_MAX_ROW
            && let Some(clip) = shown.hdr_clip
        {
            // The HDR row was laid out in the animated drawer; paint it under that drawer's clip.
            let mut row_ui = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).layout(*ui.layout()));
            row_ui.set_clip_rect(clip);
            super::basic::apply_placed(app, &mut row_ui, model.photo, scalar, placed, &text);
        } else {
            super::basic::apply_placed(app, ui, model.photo, scalar, placed, &text);
        }
    }
    if lightcraft_workspace_ui::form::measuring(ui) {
        return;
    }
    for action in shown.actions {
        match runtime::command(app.runtime().session(), &action) {
            Ok(_) => match action {
                Action::SetHdrVisualize { on, .. } => app.ui.hdr_visualize = on,
                Action::ToggleSdr { .. } => app.ui.toggle_flyout("sdrRendition"),
            },
            Err(error) => app.ui.status = error,
        }
    }
}
