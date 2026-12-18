//! Standalone top-level Color section: Vibrance and Saturation.
use egui::Ui;
use lightcraft_workspace_api::color::Color;

use crate::{
    basic::{self, Placed, Scope},
    labels::Labels,
};

pub struct Shown {
    pub rows: Vec<Placed>,
}

pub fn show(ui: &mut Ui, model: &Color, scope: Scope, text: &Labels, options: crate::text_field::Options<'_>) -> Shown {
    let mut shown = Shown { rows: Vec::new() };
    ui.push_id(("color", model.photo), |ui| {
        for (index, scalar) in model.scalars.iter().enumerate() {
            shown.rows.push(basic::scalar(ui, scalar, index, scope, text, options));
        }
    });
    shown
}
