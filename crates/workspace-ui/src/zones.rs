//! Generic Exposure Zones disclosure, reusable by global Light zones and future mask zones.
use egui::Ui;
use lightcraft_workspace_api::zones::{Action, Zones};

use crate::{
    basic::{self, Placed, Scope},
    form::measuring,
    icons::Icon,
    labels::Labels,
    sections, text_button,
};

pub const KEYS: &[&str] = &["Exposure Zones", "Reset Zones", "Strong adjustments may be limited to preserve tonal order."];

pub struct Shown {
    pub actions: Vec<Action>,
    pub rows: Vec<Placed>,
}

/// Render one Exposure Zones group. `workspace_style` selects the Craftone or standard disclosure face.
pub fn show(ui: &mut Ui, model: &Zones, scope: Scope, workspace_style: bool, text: &Labels, options: crate::text_field::Options<'_>) -> Shown {
    let mut shown = Shown { actions: Vec::new(), rows: Vec::new() };
    let key = if model.mask.is_some() { "maskZones" } else { "lightZones" };
    let reset_id = if model.mask.is_some() { "resetMaskZones" } else { "resetLightZones" };
    ui.push_id(("exposure-zones", model.photo, model.mask), |ui| {
        let row = sections::flyout_row(ui, key, text.text("Exposure Zones"), Icon::Sliders, model.open, workspace_style);
        if row.clicked() && !measuring(ui) && ui.is_enabled() {
            shown.actions.push(Action::Toggle { photo: model.photo, mask: model.mask });
        }
        if !model.open {
            return;
        }
        for (index, scalar) in model.rows.iter().enumerate() {
            shown.rows.push(basic::scalar(ui, scalar, index, scope, text, options));
        }
        if model.warning {
            ui.label(text.text("Strong adjustments may be limited to preserve tonal order."));
        }
        let reset =
            text_button::show_owned(ui, reset_id, text.text("Reset Zones"), false, egui::Id::unique(("reset-zones", model.photo, model.mask)));
        if reset.clicked() && !measuring(ui) && ui.is_enabled() {
            shown.actions.push(Action::Reset { photo: model.photo, mask: model.mask });
        }
    });
    if measuring(ui) {
        shown.actions.clear();
    }
    shown
}
