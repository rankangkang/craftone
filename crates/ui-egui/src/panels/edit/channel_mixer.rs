//! Thin adapter between the Edit panel session and the independent Channel Mixer view.
use std::sync::Arc;

use lightcraft_catalog::PhotoId;
use lightcraft_develop::Section;
use lightcraft_workspace_api::channel_mixer::Action;
use lightcraft_workspace_runtime::{channel_mixer as runtime, photos};
use lightcraft_workspace_ui::{basic, channel_mixer as view, labels::Labels};

use crate::LightcraftApp;

fn keys() -> impl Iterator<Item = &'static str> {
    view::KEYS
        .iter()
        .copied()
        .chain(basic::KEYS.iter().copied())
        .chain(lightcraft_develop::controls::in_section(Section::ChannelMixer).map(|spec| spec.label))
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    super::basic::words(ctx, "workspace-channel-mixer-words", keys())
}

pub(super) fn panel(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let photo = photos::key(app.runtime().session(), id);
    let state = runtime::State { picker: app.ui.tool == "mixerPicker" };
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.channel_mixer.read(runtime.session(), photo, state)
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
    if lightcraft_workspace_ui::form::measuring(ui) {
        return;
    }
    for action in shown.actions {
        match runtime::command(app.runtime().session(), &action) {
            Ok(None) => {
                if matches!(action, Action::TogglePicker { .. }) {
                    app.ui.tool.clear();
                }
            }
            Ok(Some((id, params))) => {
                if let Err(error) = app.run(id, params) {
                    app.toast_error(ui.ctx(), error);
                }
            }
            Err(error) => app.toast_error(ui.ctx(), error),
        }
    }
}
