//! Shared Tool Overlay menu used by Remove and Masking.
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::controls::disclosure::DisclosureGlyph;
use craft::ui::menu::{Menu, MenuItem};
use egui::{RichText, Ui};
use lightcraft_workspace_api::tool_overlay::{Action, Mode, Options};

use crate::{form::measuring, labels::Labels, registry::register_response, theme::Tokens};

/// The strings painted by the shared Tool Overlay menu.
pub const KEYS: &[&str] = &["Tool Overlay", "Tool Overlay", "When pins show on the photo (Shift+H cycles)", "Auto", "Always", "Selected", "Never"];

/// Draw the Tool Overlay menu and return the explicit mode pick, if one happened on a real pass.
///
/// `owner` is the numeric photo id used by the existing controls for ID scoping.
pub fn options(ui: &mut Ui, model: &Options, owner: Option<u64>, text: &Labels) -> Option<Action> {
    let real = !measuring(ui);
    let masking = model.masking;
    let eligible = model.eligible();
    let current = model.mode;
    let t = Tokens::get(ui.ctx());
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(text.text("Tool Overlay")).color(t.text_dim));
        let face = Button::new(text.text("Tool Overlay").to_owned())
            .painted(text.text(current.label()).to_owned())
            .trailing_icon(DisclosureGlyph::dropdown())
            .tooltip(text.text("When pins show on the photo (Shift+H cycles)").to_owned())
            .id_salt(("tool-overlay", owner, masking))
            .enabled(real && eligible)
            .show(ui);
        if !real {
            return;
        }
        register_response("dropdown:toolOverlay", face.response.rect, &face.response);
        let pass = ui.ctx().cumulative_pass_nr();
        let slot = face.response.id.with("menu-open");
        let mut open = ui
            .data(|data| data.get_temp::<(u64, bool)>(slot))
            .filter(|(last, _)| *last == pass || last.checked_add(1) == Some(pass))
            .is_some_and(|(_, open)| open)
            && eligible
            && ui.is_enabled();
        if eligible && ui.is_enabled() && face.clicked() {
            open = !open;
        }
        let body_interactive = open;
        Menu::new(text.text("Tool Overlay").to_owned())
            .id_salt(("tool-overlay-menu", owner, masking))
            .values()
            .tab_exits()
            .opened_by(&face.response, Trigger::Manual)
            .open(Bind::bound(&mut open))
            .show(ui, |ui, _| {
                let body_real = !measuring(ui);
                if !body_interactive {
                    ui.disable();
                }
                for mode in Mode::ALL {
                    let row = MenuItem::new(text.text(mode.label()).to_owned())
                        .id_salt(("tool-overlay-mode", owner, masking, mode.name()))
                        .entry_checked(mode == current);
                    let row = if mode == current { row.default_stop() } else { row };
                    let shown = row.show(ui);
                    if body_interactive && body_real {
                        register_response(format!("toolOverlay:{}", mode.name()), shown.response.rect, &shown.response);
                        if ui.is_enabled() && shown.ran {
                            picked = Some(mode);
                        }
                    }
                }
            });
        ui.data_mut(|data| data.insert_temp(slot, (pass, open)));
    });
    if real
        && eligible
        && ui.is_enabled()
        && let Some(mode) = picked
        && let Some(photo) = model.owner
    {
        return Some(Action { photo, masking: model.masking, mask_pins: model.mask_pins, mode });
    }
    None
}
