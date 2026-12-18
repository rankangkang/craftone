//! Standalone Channel Mixer section: picker, red/blue swap, output headings and nine rows.
use egui::{Ui, vec2};
use lightcraft_workspace_api::channel_mixer::{Action, ChannelMixer, Output};

use crate::{
    basic::{self, Placed, Scope},
    form::measuring,
    icon_button,
    icons::Icon,
    labels::Labels,
    text_button,
};

pub const KEYS: &[&str] = &[
    "Click a spot that should be neutral (for infrared: foliage)",
    "Swap Red and Blue",
    "Red",
    "Green",
    "Blue",
    "Red Output",
    "Green Output",
    "Blue Output",
];

pub struct Shown {
    pub actions: Vec<Action>,
    pub rows: Vec<Placed>,
}

pub fn show(ui: &mut Ui, model: &ChannelMixer, scope: Scope, text: &Labels, options: crate::text_field::Options<'_>) -> Shown {
    let mut shown = Shown { actions: Vec::new(), rows: Vec::new() };
    ui.push_id(("channel-mixer", model.photo), |ui| {
        let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
        let margin = egui::Margin { left: 24, right: 22, top: gap.row as i8, bottom: gap.row as i8 };
        egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let picker = icon_button::show(
                    ui,
                    "mixerPicker",
                    Icon::Picker,
                    vec2(28.0, 28.0),
                    model.picker,
                    ui.is_enabled(),
                    text.text("Click a spot that should be neutral (for infrared: foliage)"),
                );
                if picker.clicked() && !measuring(ui) && ui.is_enabled() {
                    shown.actions.push(Action::TogglePicker { photo: model.photo, active: model.picker });
                }
                let swap = text_button::show_owned(
                    ui,
                    "mixerSwapRB",
                    text.text("Swap Red and Blue"),
                    false,
                    egui::Id::unique(("channel-mixer", model.photo)),
                );
                if swap.clicked() && !measuring(ui) && ui.is_enabled() {
                    shown.actions.push(Action::SwapRedBlue { photo: model.photo });
                }
            });
        });
        let mut index = 0usize;
        for output in Output::ALL {
            basic::subtitle(ui, text.text(output.heading()));
            for _ in Output::ALL {
                if let Some(scalar) = model.scalars.get(index) {
                    shown.rows.push(basic::scalar(ui, scalar, index, scope, text, options));
                }
                index += 1;
            }
        }
        ui.add_space(gap.section);
    });
    if measuring(ui) {
        shown.actions.clear();
    }
    shown
}
