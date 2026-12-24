//! Thin adapter between the Edit panel session and the independent Exposure Zones view.
use std::sync::Arc;

use lightcraft_catalog::PhotoId;
use lightcraft_develop::Section;
use lightcraft_workspace_api::zones::Action;
use lightcraft_workspace_runtime::{photos, zones as runtime};
use lightcraft_workspace_ui::{basic, labels::Labels, zones as view};

use crate::LightcraftApp;

fn keys() -> impl Iterator<Item = &'static str> {
    view::KEYS
        .iter()
        .copied()
        .chain(basic::KEYS.iter().copied())
        .chain(lightcraft_develop::controls::in_section(Section::Light).map(|spec| spec.label))
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    super::basic::words(ctx, "workspace-zones-words", keys())
}

/// The global Light Exposure Zones, as distinct from a mask's own zones.
pub(super) fn global(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let photo = photos::key(app.runtime().session(), id);
    let state = runtime::State { mask: None, open: app.ui.flyout_open("lightZones") };
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.zones.read(runtime.session(), photo, state)
    };
    let Some(model) = model else { return };
    let ctx = ui.ctx().clone();
    let text = words(&ctx);
    let scope = crate::workspace::parameter_scope(ui, egui::Id::unique(photo));
    let workspace_style = app.ui.presentation().workspace_controls;
    let shown = view::show(ui, &model, scope, workspace_style, &text, crate::widgets::text_field::options(&ctx));
    for placed in shown.rows {
        let Some(scalar) = model.rows.get(placed.index) else { continue };
        super::basic::apply_placed(app, ui, model.photo, scalar, placed, &text);
    }
    if lightcraft_workspace_ui::form::measuring(ui) {
        return;
    }
    for action in shown.actions {
        match runtime::command(app.runtime().session(), &action) {
            Ok(None) => {
                if matches!(action, Action::Toggle { .. }) {
                    app.ui.toggle_flyout("lightZones");
                }
            }
            Ok(Some((id, params))) => {
                if let Err(error) = app.run(id, params) {
                    app.toast_error(ui.ctx(), error);
                }
            }
            Err(error) => app.ui.status = error,
        }
    }
}
