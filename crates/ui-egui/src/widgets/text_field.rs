//! Compatibility path for the shared field. Product ink and translation
//! are supplied as values, while the SDK owns input and accessibility.
use lightcraft_workspace_ui::text_field as field;
pub use lightcraft_workspace_ui::text_field::{
    Ending, TextFieldResponse, blur, blur_id, focus, focus_id, focused, has_focus_id, id, text_id, typing, was_editing,
};
pub struct TextField<'a>(field::TextField<'a>);
pub(crate) fn options(ctx: &egui::Context) -> field::Options<'_> {
    let edges = crate::workspace::in_workspace(ctx).then(|| {
        let t = crate::theme::Tokens::get(ctx);
        field::Edges { accent: t.accent, dim: t.text_dim, border: t.button_border, divider: t.divider }
    });
    field::Options { menu: ["Cut", "Copy", "Paste", "Select All"].map(crate::i18n::tr), edges }
}
impl<'a> TextField<'a> {
    pub fn singleline(widget: &'a str, text: &'a mut String) -> Self {
        Self(field::TextField::singleline(widget, text))
    }
    pub fn multiline(widget: &'a str, text: &'a mut String) -> Self {
        Self(field::TextField::multiline(widget, text))
    }
    pub fn hint(self, hint: impl Into<String>) -> Self {
        Self(self.0.hint(hint))
    }
    pub fn label(self, label: impl Into<String>) -> Self {
        Self(self.0.label(label))
    }
    pub fn width(self, width: f32) -> Self {
        Self(self.0.width(width))
    }
    pub fn rows(self, rows: usize) -> Self {
        Self(self.0.rows(rows))
    }
    pub fn select_on_focus(self, on: bool) -> Self {
        Self(self.0.select_on_focus(on))
    }
    #[cfg(test)]
    pub(crate) fn begin_edit(self, on: bool) -> Self {
        Self(self.0.begin_edit(on))
    }
    pub fn show(self, ui: &mut egui::Ui) -> TextFieldResponse {
        let ctx = ui.ctx().clone();
        let opts = options(&ctx);
        self.0.show(ui, opts)
    }
}
#[cfg(test)]
mod live_filter_tests;
#[cfg(test)]
mod tests;
