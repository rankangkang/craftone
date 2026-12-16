//! Compatibility adapter for the independent SDK icon face.
pub use lightcraft_workspace_ui::icon_button::IconButtonOutput;
pub(super) fn show(
    ui: &mut egui::Ui,
    id: &str,
    icon: crate::icons::Icon,
    size: egui::Vec2,
    active: bool,
    enabled: bool,
    tooltip: &str,
) -> IconButtonOutput {
    lightcraft_workspace_ui::icon_button::show(ui, id, icon, size, active, enabled, crate::i18n::tr(tooltip))
}
#[cfg(test)]
#[path = "icon_button_tests.rs"]
mod tests;
