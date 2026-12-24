//! Standalone White Balance view: mode menu, picker and raw/relative scalar rows.
use craft::ui::contract::{
    Props as _, Show as _, ShowContainer as _,
    overlay::{Trigger, opened_from},
};
use craft::ui::menu::{Menu, MenuItem};
use egui::{Align, Layout, RichText, Ui, vec2};
use lightcraft_workspace_api::white_balance::{Action, WbMode, WhiteBalance};

use crate::{
    basic::{self, Placed, Scope},
    form::measuring,
    icon_button,
    icons::Icon,
    labels::Labels,
    registry::register_response,
    theme::Tokens,
    value_menu,
};

pub const KEYS: &[&str] = &["Mode", "Temp", "Tint", "White Balance", "White Balance Selector (W)"];

pub struct Shown {
    pub actions: Vec<Action>,
    pub rows: Vec<Placed>,
}

pub fn show(ui: &mut Ui, model: &WhiteBalance, scope: Scope, text: &Labels, options: crate::text_field::Options<'_>) -> Shown {
    let mut shown = Shown { actions: Vec::new(), rows: Vec::new() };
    ui.push_id(("white-balance", model.photo), |ui| {
        let t = Tokens::get(ui.ctx());
        egui::Frame::NONE.inner_margin(egui::Margin { left: 14, right: 12, top: 2, bottom: 2 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(text.text("Mode")).font(t.font(12.5)).color(t.text_label));
                ui.add_space((ui.available_width() * 0.25 - 37.0).max(0.0));
                let opener = value_menu::dropdown(ui, "wbMode", text.text(model.mode.label()), t.font(12.5), t.text_label);
                if !measuring(ui) {
                    let mut rows = Vec::new();
                    let mut picked = None;
                    Menu::new(text.text("White Balance").to_owned())
                        .id_salt(("wbMode", model.photo))
                        .values()
                        .opened_by(&opener, Trigger::Click)
                        .show(ui, |ui, _| {
                            for mode in WbMode::SELECTABLE {
                                let mut row = MenuItem::new(text.text(mode.label()).to_owned())
                                    .id_salt((model.photo, mode.key()))
                                    .entry_checked(model.mode == mode);
                                if model.mode == mode {
                                    row = row.default_stop();
                                }
                                let out = row.show(ui);
                                rows.push((format!("wbMode:{}", mode.key()), out.response.clone()));
                                if out.ran {
                                    picked = Some(mode);
                                }
                            }
                        });
                    if opened_from(ui.ctx(), opener.id) {
                        for (id, response) in &rows {
                            register_response(id.clone(), response.rect, response);
                        }
                    }
                    if let Some(mode) = picked.filter(|_| ui.is_enabled()) {
                        shown.actions.push(Action::SetMode { photo: model.photo, mode });
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let picker = icon_button::show(
                        ui,
                        "wbPicker",
                        Icon::Picker,
                        vec2(28.0, 28.0),
                        model.picker,
                        ui.is_enabled(),
                        text.text("White Balance Selector (W)"),
                    );
                    if picker.clicked() && !measuring(ui) && ui.is_enabled() {
                        shown.actions.push(Action::TogglePicker { photo: model.photo, active: model.picker });
                    }
                });
            });
        });
        for (index, scalar) in model.scalars.iter().enumerate() {
            shown.rows.push(basic::scalar(ui, scalar, index, scope, text, options));
        }
    });
    if measuring(ui) {
        shown.actions.clear();
    }
    shown
}
