//! Compatibility entry point for the legacy picker tests; the view lives in `workspace-ui`.

/// The Lens Profile row under the legacy fixed owner id. Returns the lens picked this frame.
#[cfg(test)]
pub(super) fn show(ui: &mut egui::Ui, key: u64, chosen: Option<&str>, names: impl FnOnce() -> Vec<String>) -> Option<String> {
    let text = crate::panels::optics::labels();
    let owner = ui.make_persistent_id("lensProfile");
    lightcraft_workspace_ui::optics::lens_profile_picker_keyed(ui, owner, key, chosen, names, &text)
}

#[cfg(test)]
#[path = "lens_profile_picker_tests.rs"]
mod tests;
