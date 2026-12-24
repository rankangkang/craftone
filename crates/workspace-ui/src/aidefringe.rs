//! AI Defringe controls in Optics ▸ Defringe and Settings ▸ AI Defringe.
use craft::behavior::Proposal;
use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Props as _, Show as _};
use egui::{Align, Id, Margin, RichText, Ui};
use lightcraft_workspace_api::{
    PhotoRef,
    aidefringe::{Model, PhotoState, Section, SectionAction, Settings, SettingsAction, SettingsRequest, StoreScope},
};

use crate::{form::measuring, labels::Labels, progress, registry::register_response, theme::Tokens};

/// User-facing strings owned by the AI Defringe views.
pub const KEYS: &[&str] = &[
    "AI Defringe",
    "This build of Craftone can't run AI models.",
    "Removes colour fringes of every hue with a trained model. Install one first, in Settings under AI Defringe.",
    "Open Settings…",
    "Removes colour fringes of every hue (purple, blue, green) with the installed defringe model, leaving real colours alone. \
     The correction is made once in the background and kept; switching it off and on, or changing Amount, is instant.",
    "Removing fringes… {pct}%",
    "Starting AI Defringe…",
    "AI Defringe failed: {why}",
    "Try again",
    "Removes colour fringes (purple, blue and green edges from the lens) with a trained model: the AI Defringe switch is in the Optics panel, under Defringe. \
     Your files are never changed: each photo's correction is cached data that is made again when needed.",
    "This build has nowhere to keep a defringe model, so it cannot use one. (The desktop app has.)",
    "This build cannot run AI models.",
    "Licence: {licence}",
    "No defringe model is installed. Craftone doesn't come with one: install any ONNX defringe model. A defringe-model.json beside it gives its name and licence; without one, Craftone names it after its file.",
    "Install from file…",
    "Installing it means you accept its licence and its notice above.",
    "Accept and Install",
    "Cancel",
    "Remove",
];

fn small_button(ui: &mut Ui, id: &str, label: &str, owner: PhotoRef) -> bool {
    if measuring(ui) {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).sizing_pass().invisible());
        let shown = child.small_button(label);
        ui.allocate_space(shown.rect.size());
        return false;
    }
    let r = ui.push_id(("aidefringe-small", id, owner), |ui| ui.small_button(label)).inner;
    crate::registry::register(ui, id, r.rect);
    ui.is_enabled() && r.clicked()
}

fn action_button(ui: &mut Ui, id: &str, label: &str, enabled: bool, scope: StoreScope) -> bool {
    let real = !measuring(ui);
    let control = || Button::new(label.to_owned()).id_salt(("aidefringe-action", id, scope)).enabled(enabled);
    if !real {
        let size = control().measure_in(ui, Proposal::Width(ui.available_width()));
        ui.allocate_space(size);
        return false;
    }
    let shown = control().show(ui);
    register_response(id, shown.response.rect, &shown.response);
    enabled && ui.is_enabled() && shown.clicked()
}

fn switch(ui: &mut Ui, view: &Section, text: &Labels) -> Option<bool> {
    egui::Frame::NONE
        .inner_margin(Margin { left: 24, right: 22, top: 6, bottom: 2 })
        .show(ui, |ui| {
            let control = || {
                Checkbox::new(Bind::given(view.enabled))
                    .id_salt(("aidefringe:enabled", view.photo))
                    .label(text.text("AI Defringe").to_owned())
                    .tooltip(
                    text.text(
                        "Removes colour fringes of every hue (purple, blue, green) with the installed defringe model, leaving real colours alone. \
                         The correction is made once in the background and kept; switching it off and on, or changing Amount, is instant.",
                    )
                    .to_owned(),
                )
            };
            if measuring(ui) {
                let size = control().measure_in(ui, Proposal::Ideal);
                ui.allocate_space(size);
                return None;
            }
            let shown = control().show(ui);
            register_response("aidefringe:enabled", shown.response.interact_rect, &shown.response);
            shown.events.committed().copied().filter(|on| ui.is_enabled() && *on != view.enabled)
        })
        .inner
}

/// Header and switch for the AI Defringe block inside Optics ▸ Defringe.
pub fn header(ui: &mut Ui, view: &Section, text: &Labels) -> Vec<SectionAction> {
    let t = Tokens::get(ui.ctx());
    let mut actions = Vec::new();
    crate::basic::subtitle(ui, text.text("AI Defringe"));
    if !view.has_model {
        egui::Frame::NONE.inner_margin(Margin { left: 24, right: 22, top: 2, bottom: 6 }).show(ui, |ui| {
            let why = if view.runtime {
                "Removes colour fringes of every hue with a trained model. Install one first, in Settings under AI Defringe."
            } else {
                "This build of Craftone can't run AI models."
            };
            ui.add(egui::Label::new(RichText::new(text.text(why)).size(11.0).color(t.text_dim)).wrap());
            if view.runtime {
                ui.add_space(2.0);
                if small_button(ui, "aidefringe:settings", text.text("Open Settings…"), view.photo) {
                    actions.push(SectionAction::OpenSettings);
                }
            }
        });
        if view.enabled
            && let Some(on) = switch(ui, view, text)
        {
            actions.push(SectionAction::SetEnabled { photo: view.photo, enabled: on });
        }
        return actions;
    }
    if let Some(on) = switch(ui, view, text) {
        actions.push(SectionAction::SetEnabled { photo: view.photo, enabled: on });
    }
    actions
}

/// Progress or failure for the selected photo's cached AI Defringe correction.
pub fn status(ui: &mut Ui, view: &Section, text: &Labels) -> Option<SectionAction> {
    if !view.has_model || !view.enabled {
        return None;
    }
    let t = Tokens::get(ui.ctx());
    let pad = Margin { left: 24, right: 22, top: 0, bottom: 6 };
    match &view.state {
        PhotoState::Running { done, total } | PhotoState::Waiting { done, total } => {
            egui::Frame::NONE.inner_margin(pad).show(ui, |ui| {
                let fraction = progress::fraction_of(*done, *total);
                let line = match fraction {
                    Some(fraction) => text.format("Removing fringes… {pct}%", &[("pct", progress::percent(fraction).to_string())]),
                    None => text.text("Starting AI Defringe…").to_owned(),
                };
                progress::Progress::new(fraction).label(line).width(ui.available_width().min(240.0)).widget("aidefringe:progress").show(ui);
            });
            None
        }
        PhotoState::Failed(why) => {
            let mut retry = false;
            egui::Frame::NONE.inner_margin(pad).show(ui, |ui| {
                let line = text.format("AI Defringe failed: {why}", &[("why", why.clone())]);
                ui.add(egui::Label::new(RichText::new(line).size(11.0).color(t.caution)).wrap());
                ui.add_space(2.0);
                retry = small_button(ui, "aidefringe:retry", text.text("Try again"), view.photo);
            });
            retry.then_some(SectionAction::Retry { photo: view.photo })
        }
        PhotoState::Off | PhotoState::NoModel | PhotoState::Ready { .. } => None,
    }
}

fn heading(ui: &mut Ui, key: &'static str, text: &Labels) {
    let t = Tokens::get(ui.ctx());
    ui.add_space(4.0);
    let r = ui.label(RichText::new(text.text(key)).font(t.semibold(12.5)).color(t.text));
    if measuring(ui) {
        return;
    }
    register_response(format!("heading:{key}"), r.rect, &r);
    if ui.data(|d| d.get_temp::<(&'static str, String)>(Id::unique("settings-goto"))).is_some_and(|(_, section)| section == key) {
        r.scroll_to_me(Some(Align::TOP));
    }
}

fn hint(ui: &mut Ui, shown: &str) {
    let t = Tokens::get(ui.ctx());
    ui.label(RichText::new(shown).size(11.0).color(t.text_dim));
}

fn licence_line(model: &Model, text: &Labels) -> String {
    text.format("Licence: {licence}", &[("licence", model.licence.clone())])
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SettingsOptions {
    pub can_pick_file: bool,
}

/// Settings ▸ AI Defringe. Returns one scoped request when the user activates a control.
pub fn settings_page(ui: &mut Ui, settings: &Settings, options: SettingsOptions, text: &Labels) -> Option<SettingsRequest> {
    ui.push_id(settings.scope, |ui| settings_body(ui, settings, options, text)).inner
}

fn settings_body(ui: &mut Ui, settings: &Settings, options: SettingsOptions, text: &Labels) -> Option<SettingsRequest> {
    let t = Tokens::get(ui.ctx());
    heading(ui, "AI Defringe", text);
    hint(
        ui,
        text.text(
            "Removes colour fringes (purple, blue and green edges from the lens) with a trained model: the AI Defringe switch is in the Optics panel, under Defringe. \
             Your files are never changed: each photo's correction is cached data that is made again when needed.",
        ),
    );
    if settings.dir.is_none() {
        hint(ui, text.text("This build has nowhere to keep a defringe model, so it cannot use one. (The desktop app has.)"));
        return None;
    }
    if !settings.runtime {
        hint(ui, text.text("This build cannot run AI models."));
    }
    let mut action = None;
    if let Some(model) = &settings.model {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(model.name.as_str()).font(t.semibold(13.5)).color(t.text));
            ui.label(RichText::new(model.version.as_str()).color(t.text_dim));
        });
        ui.label(RichText::new(licence_line(model, text)).color(t.text_label));
        if let Some(notice) = &model.notice {
            ui.add(egui::Label::new(RichText::new(notice.as_str()).color(t.text_dim)).wrap());
        }
        if action_button(ui, "aidefringe:remove", text.text("Remove"), true, settings.scope) {
            action = Some(SettingsAction::RemoveModel);
        }
    } else {
        hint(
            ui,
            text.text(
                "No defringe model is installed. Craftone doesn't come with one: install any ONNX defringe model. A defringe-model.json beside it gives its name and licence; without one, Craftone names it after its file.",
            ),
        );
    }
    ui.add_space(6.0);
    let can_install = settings.runtime && options.can_pick_file;
    if action_button(ui, "aidefringe:installFile", text.text("Install from file…"), can_install, settings.scope) && action.is_none() {
        action = Some(SettingsAction::PickFile);
    }
    if let Some(info) = &settings.picked {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(RichText::new(info.name.as_str()).font(t.semibold(13.0)).color(t.text));
            ui.label(RichText::new(licence_line(info, text)).color(t.text_label));
            if let Some(notice) = &info.notice {
                ui.add(egui::Label::new(RichText::new(notice.as_str()).color(t.text_dim)).wrap());
            }
            hint(ui, text.text("Installing it means you accept its licence and its notice above."));
            ui.horizontal(|ui| {
                if action_button(ui, "aidefringe:accept", text.text("Accept and Install"), true, settings.scope) && action.is_none() {
                    action = Some(SettingsAction::AcceptPicked);
                }
                if action_button(ui, "aidefringe:cancel", text.text("Cancel"), true, settings.scope) && action.is_none() {
                    action = Some(SettingsAction::CancelPicked);
                }
            });
        });
    }
    if let Some(why) = &settings.rejected {
        hint(ui, text.text(why));
    }
    action.map(|action| SettingsRequest { scope: settings.scope, action })
}
