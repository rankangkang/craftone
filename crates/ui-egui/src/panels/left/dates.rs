//! Host adapter for the migrated By Date tree.
use lightcraft_workspace_runtime::sidebar as runtime;
use lightcraft_workspace_ui::sidebar::dates::date_tree;

use super::LightcraftApp;
use super::rows::words;

#[cfg(test)]
pub(crate) use super::rows::set_tree_open_with;
#[cfg(test)]
use super::{LibrarySource, json};
#[cfg(test)]
use lightcraft_workspace_ui::sidebar::dates::date_open_id;

/// By Date and Keywords count every photo in the library, so choosing a row shows those photos
/// from All Photos, not from whatever album or folder happened to be open, where they could be
/// missing (issue #341). Only when choosing (`on`), not when clearing the row again.
pub(crate) fn browse_all_photos(app: &mut LightcraftApp, on: bool) {
    if let Some((command, params)) = runtime::browse_all_command(app.runtime().session(), on) {
        let _ = app.run(command, params);
    }
}

/// The By Date tree, on the framework's collection lifecycle.
pub(super) fn date_rows(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let groups = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.date_groups(&runtime.session().catalog)
    };
    let snapshot = runtime::dates(app.runtime().session(), runtime::date_groups(&groups));
    let labels = words(ui.ctx());
    let out = date_tree(ui, &snapshot, app.ui.show_counts, &labels, |key| crate::i18n::date_group_label(key, true));
    let Some(key) = out.activate else { return };
    let Ok(commands) = runtime::date_commands(app.runtime().session(), &snapshot, &key) else { return };
    for (command, params) in commands {
        let _ = app.run(command, params);
    }
}

#[cfg(test)]
#[path = "date_filter_flow_tests.rs"]
mod date_filter_port_tests;
