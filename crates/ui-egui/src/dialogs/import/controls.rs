//! Product-local conversion for the independent SDK form controls.
use lightcraft_workspace_ui::form;
pub(super) use lightcraft_workspace_ui::form::{ButtonHit, measuring, register};
pub(super) fn button(ui: &mut egui::Ui, id: &str, label: &str, on: bool) -> ButtonHit {
    form::button(ui, id, crate::i18n::tr(label), on)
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
