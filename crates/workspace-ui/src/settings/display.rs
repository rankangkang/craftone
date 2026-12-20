//! Settings ▸ Display and View Options ▸ Loupe View.

use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::menu::{Menu, MenuItem};
use egui::{FontId, RichText, Sense, Ui, vec2};
use lightcraft_workspace_api::settings::{
    DisplayAction, DisplayKind, DisplaySettings, InfoOverlay, LoupeAction, LoupeInfo, LoupeInfoField, LoupeSettings,
};

use crate::labels::Labels;
use crate::registry;
use crate::theme::Tokens;

use super::PageChrome;
use super::controls::{self, check, choices, heading, hint, path_label, row};

pub const KEYS: &[&str] = &[
    "Monitor profile",
    "Profile",
    "None (the display is treated as sRGB)",
    "this screen's profile",
    "Choose Profile…",
    "Use Screen Profile",
    "Use sRGB",
    "not available here",
    "File",
    "Type",
    "Matrix/TRC",
    "LUT-based",
    "Primaries (x, y)",
    "Photos are shown through your monitor's ICC profile, so colours are right on wide-gamut and calibrated displays, and the Detail view uses the display's whole gamut. The histogram, the preview caches and exports are not affected.",
    "Profiles assigned in your desktop's colour settings are usually in ~/.local/share/icc.",
    "Loupe View",
    "Show Info Overlay",
    "Info 1",
    "Info 2",
    "Loupe Info 1",
    "Loupe Info 2",
    "Use Defaults",
    "Show briefly when photo changes",
    "General",
    "Show message when loading or rendering photos",
    "{title}: {line}",
    "None",
    "File Name",
    "Capture Date",
    "Dimensions",
    "Exposure",
    "Camera",
    "Lens",
    "Camera & Lens",
];

/// Settings ▸ Display: the monitor ICC profile picker and loaded profile details.
pub fn show(ui: &mut Ui, t: &Tokens, labels: &Labels, state: &mut DisplaySettings) -> Vec<DisplayAction> {
    let mut actions = Vec::new();
    heading(ui, t, "Monitor profile", labels.text("Monitor profile"));
    row(ui, t, labels.text("Profile"), |ui| {
        let name = match &state.profile {
            Some(profile) => profile.description.clone(),
            None => labels.text("None (the display is treated as sRGB)").to_owned(),
        };
        ui.label(RichText::new(name).color(t.text));
        if state.profile.as_ref().is_some_and(|profile| profile.is_screen) {
            hint(ui, t, labels.text("this screen's profile"));
        }
    });
    row(ui, t, "", |ui| {
        let real = controls::live(ui);
        let choose = Button::new(labels.text("Choose Profile…").to_owned()).id_salt("settingsDisplayProfile").enabled(state.can_pick).show(ui);
        if real {
            registry::register_response("button:settingsDisplayProfile", choose.response.rect, &choose.response);
        }
        if real && ui.is_enabled() && state.can_pick && choose.clicked() {
            actions.push(DisplayAction::ChooseProfile);
        }
        let none = if state.has_screen_profile { labels.text("Use Screen Profile") } else { labels.text("Use sRGB") };
        let enabled = !state.selected_profile.is_empty();
        let reset = Button::new(none.to_owned()).id_salt("settingsDisplayProfileNone").enabled(enabled).show(ui);
        if real {
            registry::register_response("button:settingsDisplayProfileNone", reset.response.rect, &reset.response);
        }
        if real && ui.is_enabled() && enabled && reset.clicked() {
            actions.push(DisplayAction::ClearProfile);
        }
        if !state.can_pick {
            hint(ui, t, labels.text("not available here"));
        }
    });
    if let Some(error) = &state.error {
        ui.label(RichText::new(error).size(11.0).color(t.reject));
    }
    if let Some(profile) = &state.profile {
        if !profile.is_screen {
            row(ui, t, labels.text("File"), |ui| {
                path_label(ui, "settingsDisplayFile", &profile.path, FontId::proportional(11.0), t.text_dim, 0.0);
            });
        }
        row(ui, t, labels.text("Type"), |ui| {
            let kind = match profile.kind {
                DisplayKind::MatrixTrc => labels.text("Matrix/TRC"),
                DisplayKind::Lut => labels.text("LUT-based"),
            };
            ui.label(RichText::new(kind).color(t.text));
        });
        row(ui, t, labels.text("Primaries (x, y)"), |ui| {
            let xy = |(index, label): (usize, &str)| format!("{label} {:.3}, {:.3}", profile.primaries[index][0], profile.primaries[index][1]);
            let text = [(0, "R"), (1, "G"), (2, "B")].map(xy).join("   ");
            ui.label(RichText::new(text).size(11.0).color(t.text_dim));
        });
    }
    hint(
        ui,
        t,
        labels.text(
            "Photos are shown through your monitor's ICC profile, so colours are right on wide-gamut and calibrated displays, and the Detail view uses the display's whole gamut. The histogram, the preview caches and exports are not affected.",
        ),
    );
    if state.linux_profile_hint {
        hint(ui, t, labels.text("Profiles assigned in your desktop's colour settings are usually in ~/.local/share/icc."));
    }
    actions
}

/// View ▸ Loupe Overlay ▸ View Options… (⌘J): the Loupe View tab.
pub fn view_options(ui: &mut Ui, t: &Tokens, labels: &Labels, chrome: PageChrome, state: &mut LoupeSettings) -> Vec<LoupeAction> {
    let mut actions = Vec::new();
    heading(ui, t, "Loupe View", labels.text("Loupe View"));
    let mut show = state.info_overlay != InfoOverlay::Off;
    if check(ui, "viewOptions.showInfo", &mut show, labels.text("Show Info Overlay")) {
        let next = if show { InfoOverlay::Basic } else { InfoOverlay::Off };
        state.info_overlay = next;
        actions.push(LoupeAction::SetInfoOverlay(next));
    }
    let mut picked_overlay = None;
    ui.add_enabled_ui(show, |ui| {
        ui.horizontal(|ui| {
            use InfoOverlay::{Basic, Exposure};
            let before = state.info_overlay;
            let mut overlay = before;
            let options = [(Basic, labels.text("Info 1")), (Exposure, labels.text("Info 2"))];
            if choices(ui, "viewOptionsInfo", &options, &mut overlay, chrome.workspace) && overlay != before {
                picked_overlay = Some(overlay);
            }
        });
    });
    if let Some(overlay) = picked_overlay {
        state.info_overlay = overlay;
        actions.push(LoupeAction::SetInfoOverlay(overlay));
    }
    for (n, title, defaults) in [(1u8, "Loupe Info 1", LoupeInfo::INFO1), (2, "Loupe Info 2", LoupeInfo::INFO2)] {
        heading(ui, t, title, labels.text(title));
        let mut changed = false;
        {
            let lines = if n == 1 { &mut state.info.info1 } else { &mut state.info.info2 };
            for (i, line) in lines.iter_mut().enumerate() {
                let id = format!("viewOptionsInfo{n}Line{}", i + 1);
                let name =
                    labels.format("{title}: {line}", &[("title", labels.text(title).to_owned()), ("line", labels.text(line.label()).to_owned())]);
                let (rect, _) = ui.allocate_exact_size(vec2(220.0, 24.0), Sense::hover());
                if !controls::live(ui) {
                    continue;
                }
                let face = crate::menu_field::menu_field(ui, rect, ("view-options-line", &id), &name, labels.text(line.label()));
                registry::register_response(format!("combo:{id}"), rect, &face);
                let mut picked = None;
                let pass = ui.ctx().cumulative_pass_nr();
                let slot = face.id.with("menu-open");
                let mut open = ui
                    .data(|data| data.get_temp::<(u64, bool)>(slot))
                    .filter(|(last, _)| *last == pass || last.saturating_add(1) == pass)
                    .is_some_and(|(_, open)| open);
                if ui.is_enabled() && craft::ui::contract::clicked(&face) {
                    open = !open;
                }
                Menu::new(name).id_salt(("view-options-menu", &id)).values().opened_by(&face, Trigger::Manual).open(Bind::bound(&mut open)).show(
                    ui,
                    |ui, _| {
                        for field in LoupeInfoField::ALL {
                            let measuring = !controls::live(ui);
                            let caption = labels.text(field.label()).replace('&', "&&");
                            let row = MenuItem::new(caption).id_salt((&id, field.key())).entry_checked(*line == field);
                            let row = if *line == field { row.default_stop() } else { row };
                            let row = row.show(ui);
                            if !measuring {
                                registry::register_response(format!("button:{id}-{}", field.key()), row.response.rect, &row.response);
                                if ui.is_enabled() && row.ran {
                                    picked = Some(field);
                                }
                            }
                        }
                    },
                );
                ui.data_mut(|data| data.insert_temp(slot, (pass, open)));
                if ui.is_enabled()
                    && let Some(field) = picked
                    && field != *line
                {
                    *line = field;
                    changed = true;
                }
            }
            let reset =
                Button::new(labels.text("Use Defaults").to_owned()).id_salt(("view-options-defaults", n)).enabled(*lines != defaults).show(ui);
            if controls::live(ui) {
                registry::register_response(format!("button:viewOptionsDefaults{n}"), reset.response.rect, &reset.response);
                if ui.is_enabled() && *lines != defaults && reset.clicked() {
                    *lines = defaults;
                    changed = true;
                }
            }
        }
        if changed {
            actions.push(if n == 1 { LoupeAction::SetInfo1(state.info.info1) } else { LoupeAction::SetInfo2(state.info.info2) });
        }
        let info = if n == 1 { InfoOverlay::Basic } else { InfoOverlay::Exposure };
        let mut briefly = state.info.briefly == info;
        if check(ui, &format!("viewOptions.briefly{n}"), &mut briefly, labels.text("Show briefly when photo changes")) {
            let next = if briefly { info } else { InfoOverlay::Off };
            state.info.briefly = next;
            actions.push(LoupeAction::SetBriefly(next));
        }
    }
    heading(ui, t, "General", labels.text("General"));
    let mut messages = state.messages;
    if check(ui, "viewOptions.loupeMessages", &mut messages, labels.text("Show message when loading or rendering photos")) {
        state.messages = messages;
        actions.push(LoupeAction::SetMessages(messages));
    }
    actions
}
