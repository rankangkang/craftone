//! Product translation for the independent dense SDK button.
pub use lightcraft_workspace_ui::text_button::TextButtonOutput;
pub(super) enum Face {
    Filled,
    Outlined,
    Quiet,
}
pub(super) fn show(ui: &mut egui::Ui, id: &str, label: &str, active: bool, face: Face) -> TextButtonOutput {
    let label = if id.starts_with("labelSet-") { label } else { crate::i18n::tr(label) };
    let face = match face {
        Face::Filled => lightcraft_workspace_ui::text_button::Face::Filled,
        Face::Outlined => lightcraft_workspace_ui::text_button::Face::Outlined,
        Face::Quiet => lightcraft_workspace_ui::text_button::Face::Quiet,
    };
    lightcraft_workspace_ui::text_button::show_face(ui, id, label, active, face)
}

#[cfg(test)]
#[path = "tests_text_button.rs"]
mod tests;
