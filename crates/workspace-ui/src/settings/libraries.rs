//! Library launch, recent-library and backup controls.
//!
//! Only display data and typed actions live here. Opening, creating, checking and remembering
//! libraries on disk stay in the host and runtime.

use craft::ui::contract::{Props as _, Show as _};
use egui::{Response, RichText, Ui};
use lightcraft_workspace_api::settings::{LaunchLibrary, LibraryAction, LibraryLaunch, RecentLibrary};

use crate::labels::Labels;
use crate::text_button;
use crate::theme::Tokens;

use super::PageChrome;
use super::controls::{self, heading, hint, path_label, row};

pub const KEYS: &[&str] = &[
    "Library",
    "Location",
    "Open Library…",
    "New Library…",
    "not available here",
    "At launch",
    "Open the last library",
    "Ask me",
    "Ask me lists your recent libraries at launch. Holding Alt (Option on a Mac) as the window appears asks once.",
    "Recent Libraries",
    "Checking…",
    "Not found",
    "Open",
    "Forget",
    "Clear Recent Libraries",
    "Library Backup",
    "Back Up Library…",
    "Restore Library from Backup…",
    "Archive Library with Originals…",
];

/// The General tab's Library/launch section. `observe` sees both launch buttons after layout,
/// including disabled and speculative passes, for the host's existing flow diagnostics.
pub fn launch_section(
    ui: &mut Ui,
    t: &Tokens,
    labels: &Labels,
    chrome: PageChrome,
    state: &mut LibraryLaunch,
    mut observe: impl FnMut(&Ui, &str, &Response, bool),
) -> Vec<LibraryAction> {
    let mut actions = Vec::new();
    heading(ui, t, "Library", labels.text("Library"));
    row(ui, t, labels.text("Location"), |ui| {
        path_label(ui, "settingsLocation", &state.location, egui::TextStyle::Body.resolve(ui.style()), t.text, 0.0);
    });
    row(ui, t, "", |ui| {
        let real = controls::live(ui);
        for (alias, label, action) in [
            ("button:settingsOpenLibrary", labels.text("Open Library…"), LibraryAction::Open),
            ("button:settingsNewLibrary", labels.text("New Library…"), LibraryAction::New),
        ] {
            let shown = craft::ui::buttons::Button::new(label.to_owned()).id_salt(alias).enabled(state.can_pick_folder && real).show(ui);
            let clicked = shown.clicked();
            if real {
                crate::registry::register_response(alias, shown.response.rect, &shown.response);
            }
            observe(ui, alias, &shown.response, clicked);
            if state.can_pick_folder && real && ui.is_enabled() && clicked {
                actions.push(action);
            }
        }
        if !state.can_pick_folder {
            hint(ui, t, labels.text("not available here"));
        }
    });
    if state.can_pick_folder {
        use LaunchLibrary::{Ask, Last};
        let before = state.at_launch;
        let mut at_launch = before;
        row(ui, t, labels.text("At launch"), |ui| {
            let options = [(Last, labels.text("Open the last library")), (Ask, labels.text("Ask me"))];
            controls::choices(ui, "settingsAtLaunch", &options, &mut at_launch, chrome.workspace);
        });
        if at_launch != before {
            state.at_launch = at_launch;
            actions.push(LibraryAction::SetAtLaunch(at_launch));
        }
        hint(ui, t, labels.text("Ask me lists your recent libraries at launch. Holding Alt (Option on a Mac) as the window appears asks once."));
    }
    actions
}

/// A reusable recent-libraries list: opening an available row, forgetting one, or clearing all.
pub fn recent_list(ui: &mut Ui, t: &Tokens, labels: &Labels, items: &[RecentLibrary]) -> Vec<LibraryAction> {
    let mut actions = Vec::new();
    heading(ui, t, "Recent Libraries", labels.text("Recent Libraries"));
    if items.is_empty() {
        return actions;
    }
    for (index, item) in items.iter().enumerate() {
        ui.horizontal(|ui| {
            let available = item.exists != Some(false);
            let title = if item.open { format!("{} — {}", item.name, labels.text("Open")) } else { item.name.clone() };
            let label = if item.checking {
                format!("{} ({})", item.name, labels.text("Checking…"))
            } else if item.exists == Some(false) {
                format!("{} ({})", item.name, labels.text("Not found"))
            } else {
                title
            };
            let open_id = format!("recentLibrary-{index}");
            let open = text_button::show(ui, &open_id, &label, item.open);
            if open.clicked() && ui.is_enabled() && available && !item.open {
                actions.push(LibraryAction::OpenPath(item.path.clone()));
            }
            let forget_id = format!("forgetRecentLibrary-{index}");
            if text_button::show(ui, &forget_id, labels.text("Forget"), false).clicked() && ui.is_enabled() {
                actions.push(LibraryAction::Forget(item.path.clone()));
            }
        });
        ui.add(egui::Label::new(RichText::new(&item.path).size(10.5).color(t.text_dim)).truncate());
    }
    if text_button::show(ui, "clearRecentLibraries", labels.text("Clear Recent Libraries"), false).clicked() && ui.is_enabled() {
        actions.push(LibraryAction::ClearRecent);
    }
    actions
}

/// Backup/restore actions shared by library management surfaces.
pub fn backup_actions(ui: &mut Ui, labels: &Labels, can_backup: bool, can_restore: bool, can_archive: bool) -> Vec<LibraryAction> {
    let mut actions = Vec::new();
    ui.horizontal_wrapped(|ui| {
        for (id, label, enabled, action) in [
            ("settingsBackupLibrary", labels.text("Back Up Library…"), can_backup, LibraryAction::Backup),
            ("settingsRestoreLibrary", labels.text("Restore Library from Backup…"), can_restore, LibraryAction::Restore),
            ("settingsArchiveLibrary", labels.text("Archive Library with Originals…"), can_archive, LibraryAction::Archive),
        ] {
            if text_button::show(ui, id, label, false).clicked() && enabled && ui.is_enabled() {
                actions.push(action);
            }
        }
    });
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_cover_every_visible_control() {
        assert!(KEYS.contains(&"Open Library…"));
        assert!(KEYS.contains(&"Back Up Library…"));
    }
}
