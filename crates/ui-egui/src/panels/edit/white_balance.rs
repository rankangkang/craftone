//! Thin adapter between the Edit panel session and the independent White Balance view.
use std::sync::Arc;

use lightcraft_catalog::PhotoId;
use lightcraft_develop::Section;
use lightcraft_workspace_api::{
    edit::Object,
    white_balance::{Action, WbMode},
};
use lightcraft_workspace_runtime::{photos, white_balance as runtime};
use lightcraft_workspace_ui::{basic, labels::Labels, white_balance as view};

use crate::LightcraftApp;

fn keys() -> impl Iterator<Item = &'static str> {
    view::KEYS
        .iter()
        .copied()
        .chain(basic::KEYS.iter().copied())
        .chain(WbMode::ALL.into_iter().map(WbMode::label))
        .chain(lightcraft_develop::controls::in_section(Section::Color).map(|spec| spec.label))
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    super::basic::words(ctx, "workspace-white-balance-words", keys())
}

pub(super) fn panel(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let photo = photos::key(app.runtime().session(), id);
    let state = runtime::State { scale: runtime::api_scale(app.ui.settings.temp_scale), picker: app.ui.tool == "wbPicker" };
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.white_balance.read(runtime.session(), photo, state)
    };
    let Some(model) = model else { return };
    let ctx = ui.ctx().clone();
    let text = words(&ctx);
    let scope = crate::workspace::parameter_scope(ui, egui::Id::unique(photo));
    let shown = view::show(ui, &model, scope, &text, crate::widgets::text_field::options(&ctx));
    let kelvin = runtime::engine_scale(model.scale);
    for placed in shown.rows {
        let Some(scalar) = model.scalars.get(placed.index) else { continue };
        super::basic::apply_placed_with(app, ui, model.photo, scalar, placed, &text, super::basic::Route { object: Object::Global, kelvin });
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
