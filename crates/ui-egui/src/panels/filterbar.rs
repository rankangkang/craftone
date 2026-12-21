//! Host adapter for the library filter bar.
//!
//! Snapshots, layout policy and command mapping live in the workspace crates. This module keeps
//! the desktop cache handoff, translated labels, command execution and existing automation IDs.

#[cfg(test)]
#[path = "filterbar_actions_external155_tests.rs"]
mod actions_external155_tests;
#[cfg(test)]
mod sdk_tests;
#[cfg(test)]
mod tests;

use lightcraft_workspace_api::filterbar::{Intent, Page, Presentation};
use serde_json::json;

use super::workspace_text::HostText;
use crate::LightcraftApp;

pub const HEIGHT: f32 = lightcraft_workspace_api::filterbar::HEIGHT;
/// Colour-label swatches (UI colours, our own choice).
pub use crate::theme::label_color;

#[cfg(test)]
fn filter_action(ui: &mut egui::Ui, widget: &str, label: &str, enabled: bool) -> bool {
    lightcraft_workspace_ui::filterbar::filter_action(ui, widget, label, enabled, &HostText)
}

fn label_names(catalog: &lightcraft_catalog::Catalog) -> Vec<String> {
    lightcraft_catalog::ColorLabel::ALL.into_iter().map(|label| crate::i18n::color_label(catalog, label)).collect()
}

fn apply(app: &mut LightcraftApp, snapshot: &lightcraft_workspace_api::filterbar::Snapshot, intent: Intent) {
    if matches!(intent, Intent::SavePreset) {
        crate::panels::dialogs::prompt(app, "Save Filter Preset", "Preset name", "", "filter.savePreset", json!({}), "name");
        return;
    }
    let clears_text = match &intent {
        Intent::Filter(patch) => patch.clears_text(),
        Intent::Clear => true,
        _ => false,
    };
    if let Ok((command, params)) = lightcraft_workspace_runtime::filterbar::command(app.runtime().session(), snapshot, &intent) {
        if clears_text {
            app.ui.search.clear();
        }
        let _ = app.run(command, params);
    }
}

fn show_with(app: &mut LightcraftApp, ui: &mut egui::Ui, presentation: Presentation) {
    let (values, state) = {
        let (runtime, caches) = app.split_runtime_caches();
        let catalog = &runtime.session().catalog;
        let values = caches.filter_values(catalog);
        let state = lightcraft_workspace_runtime::filterbar::State { presentation: Some(presentation), label_names: label_names(catalog) };
        (values, state)
    };
    let snapshot = lightcraft_workspace_runtime::filterbar::snapshot(app.runtime().session(), state, &values);
    if let Some(intent) = lightcraft_workspace_ui::filterbar::show(ui, &snapshot, &HostText) {
        apply(app, &snapshot, intent);
    }
}

pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    show_with(app, ui, Presentation::Classic);
}

pub(crate) fn workspace_show(app: &mut LightcraftApp, ui: &mut egui::Ui, page: Option<crate::workspace::FilterPage>) {
    let presentation = Presentation::Workspace(match page {
        Some(crate::workspace::FilterPage::Properties) => Some(Page::Properties),
        Some(crate::workspace::FilterPage::Metadata) => Some(Page::Metadata),
        _ => None,
    });
    show_with(app, ui, presentation);
}
