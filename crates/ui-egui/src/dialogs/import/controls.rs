//! Product-local conversion for the independent SDK form controls.
use lightcraft_workspace_ui::form;
pub(super) use lightcraft_workspace_ui::form::{ButtonHit, measuring, register};
pub(super) fn choice(ui: &mut egui::Ui, id: &str, label: &str, on: bool) -> ButtonHit {
    form::choice(ui, id, crate::i18n::tr(label), on)
}
pub(super) fn button(ui: &mut egui::Ui, id: &str, label: &str, on: bool) -> ButtonHit {
    form::button(ui, id, crate::i18n::tr(label), on)
}
pub(super) fn check(ui: &mut egui::Ui, id: &str, label: &str, value: &mut bool) {
    form::check(ui, id, crate::i18n::tr(label), value)
}
pub(super) fn text(ui: &mut egui::Ui, id: &str, label: &str, value: &mut String, hint: &str, width: f32) {
    form::text(ui, id, crate::i18n::tr(label), value, crate::i18n::tr(hint), width)
}
pub(super) fn select(ui: &mut egui::Ui, id: &str, label: &str, value: &str, options: &[(&str, &str)], localize: bool) -> Option<String> {
    let translated: Vec<_> = options.iter().map(|(id, label)| (*id, if localize { crate::i18n::tr(label) } else { label })).collect();
    form::select(ui, id, crate::i18n::tr(label), value, &translated)
}

pub(super) fn number(ui: &mut egui::Ui, spec: &lightcraft_develop::controls::ControlSpec, value: f64) -> Option<f64> {
    form::number(
        ui,
        &lightcraft_workspace_api::files::Number {
            id: spec.id,
            label: crate::i18n::tr(spec.label),
            min: spec.min,
            max: spec.max,
            default: spec.default,
            step: spec.step,
            decimals: spec.decimals,
        },
        value,
    )
}
