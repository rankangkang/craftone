//! Software-update result and web dialogs. The host keeps the updater's lifetime and channel policy.

use craft::ui::contract::overlay::Outside;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::dialog::Dialog;
use craft::ui::display::{Spinner, Text as UiText};
use craft::ui::sections::{DialogRole, FooterButton};
use craft::ui::text::SelectableText;
use egui::Ui;
use lightcraft_workspace_api::dialogs::updates::{Action, Choice, UpdateModel, UpdateStatus, WEB_OK};

use crate::form::measuring;
use crate::registry;
use crate::text::Text;

fn result_buttons(choices: &[Choice], text: &impl Text) -> Vec<FooterButton> {
    choices.iter().map(|choice| FooterButton::new(text.label(choice.label_key).to_owned(), DialogRole::Other)).collect()
}

/// The update status body shared by the native result dialog and, with idle status, the web notice.
pub fn result_body(ui: &mut Ui, model: &UpdateModel, text: &impl Text) {
    ui.set_width(400.0_f32.min(ui.ctx().content_rect().width() - 64.0).max(160.0));
    UiText::new(model.app_version()).show(ui);
    UiText::new(model.developer_line()).show(ui);
    match &model.status {
        UpdateStatus::Checking | UpdateStatus::Installing => {
            ui.horizontal(|ui| {
                Spinner::new().show(ui);
                UiText::new(
                    text.label(if matches!(model.status, UpdateStatus::Checking) { "Checking for updates…" } else { "Installing update…" })
                        .to_owned(),
                )
                .show(ui);
            });
        }
        UpdateStatus::Failed(_) | UpdateStatus::InstallFailed(_) => {
            if let Some(heading) = model.error_heading() {
                UiText::new(text.label(heading).to_owned()).show(ui);
            }
            let error = model.error().unwrap_or("");
            // Keep arbitrary service errors scrollable and copyable; a long error cannot push
            // retry or dismissal off screen. SelectableText is the SDK's read-only control.
            egui::ScrollArea::vertical().id_salt("updatesError").max_height(160.0).show(ui, |ui| {
                SelectableText::new("Update error", error).multiline().show(ui);
            });
            if matches!(model.status, UpdateStatus::Failed(_)) {
                UiText::new(format!("All releases are listed at {}", model.info.releases_url)).show(ui);
            }
        }
        UpdateStatus::Ready => {
            UiText::new(model.info.ready_text.clone()).show(ui);
        }
        UpdateStatus::Managed => {
            UiText::new(format!(
                "{} {} follows the version chosen in the launcher, so it does not update itself.",
                model.info.app, model.info.version
            ))
            .show(ui);
        }
        UpdateStatus::Updated(version) => {
            UiText::new(format!("{} updated to {version}.", model.info.app)).show(ui);
        }
        UpdateStatus::UpToDate => {
            UiText::new(format!("{} {} is the newest version available.", model.info.app, model.info.version)).show(ui);
        }
        UpdateStatus::Idle => {}
    }
}

/// A primary click outside the result dialog: pressed outside it and released in a later pass,
/// as the old result card closed. The modeless installed-version notice ignores outside clicks.
fn outside_click(ui: &Ui, dialog: &egui::Response) -> bool {
    let key = egui::Id::unique("lightcraft.updates.outside-press");
    let rect = dialog.rect;
    let pressed = craft::ui::runtime::overlay::pressed_outside(ui.ctx(), dialog.id)
        || ui.input(|input| input.pointer.primary_pressed() && input.pointer.press_origin().is_some_and(|at| !rect.contains(at)));
    if pressed {
        ui.data_mut(|data| data.insert_temp(key, true));
    }
    let released = ui.input(|input| {
        input.events.iter().any(|event| matches!(event, egui::Event::PointerButton { button: egui::PointerButton::Primary, pressed: false, pos, .. } if !rect.contains(*pos)))
    });
    released && !pressed && ui.data_mut(|data| data.remove_temp::<bool>(key)).unwrap_or(false)
}

/// The requested-check result: app info, status and real SDK footer buttons. `None` while idle
/// or measuring; otherwise the chosen action for the host to apply.
pub fn result_dialog(ui: &mut Ui, model: &UpdateModel, text: &impl Text) -> Option<Action> {
    if model.status.is_idle() || measuring(ui) {
        return None;
    }
    let buttons = result_buttons(&model.choices, text);
    let title = text.label(model.title).to_owned();
    let (output, record) = craft::ui::runtime::inspect::record(ui, egui::Id::unique("lightcraft.updates.inspect"), |ui| {
        let dialog =
            Dialog::new(title.clone()).id_salt("lightcraft.updates.result").opened(Bind::given(true)).buttons(buttons).overlay(|mut overlay| {
                // The old result card dismissed on an outside click, except the modeless
                // installed-version notice. No update operation is canceled by dismissing it.
                overlay.dismiss = overlay.dismiss.outside(Outside::Keep);
                overlay
            });
        let dialog = if model.modeless { dialog.modeless() } else { dialog };
        dialog.show(ui, |ui, _| result_body(ui, model, text)).output
    });
    let mut answer = output.picked.and_then(|at| model.choices.get(at).map(|choice| choice.action));
    if answer.is_none() && (output.closed.is_some() || (!model.modeless && outside_click(ui, &output.response))) {
        answer = Some(Action::Close);
    }
    registry::register_response("dialog:updates", output.response.rect, &output.response);
    // Footer hit areas come from real SDK controls, including their clip and layer. They
    // are not invisible proxy widgets, and measurement publishes no automation targets.
    if let Some(record) = record {
        for element in &record.elements {
            let Some(facts) = &element.facts else { continue };
            if facts.role != "Button" {
                continue;
            }
            let Some(choice) = model.choices.iter().find(|choice| facts.name.as_deref() == Some(text.label(choice.label_key))) else {
                continue;
            };
            let Some(hit) = record.hits.iter().find(|hit| hit.owner == element.id && hit.part == element.part) else {
                continue;
            };
            let mut response = output.response.clone();
            response.id = element.id;
            response.rect = hit.rect;
            response.interact_rect = hit.rect;
            registry::register_response(choice.id, hit.rect, &response);
        }
    }
    answer
}

/// The browser's answer to a requested check, in a modeless dialog with one OK: true once it is
/// dismissed (OK, Escape or Enter).
pub fn web_dialog(ui: &mut Ui, message: Option<&str>, text: &impl Text) -> bool {
    if measuring(ui) {
        return false;
    }
    let buttons = [FooterButton::new(text.label(WEB_OK.label_key).to_owned(), DialogRole::Accept)];
    let title = text.label("Craftone Updates").to_owned();
    let (output, record) = craft::ui::runtime::inspect::record(ui, egui::Id::unique("lightcraft.updates.web.inspect"), |ui| {
        Dialog::new(title)
            .id_salt("lightcraft.updates.web")
            .opened(Bind::given(true))
            .buttons(buttons)
            .close_on_enter(true)
            // the rest of the application stays reachable, as before
            .modeless()
            .show(ui, |ui, _| {
                if let Some(message) = message {
                    UiText::new(message.to_owned()).show(ui);
                }
            })
            .output
    });
    if let Some(record) = record {
        for element in &record.elements {
            let Some(facts) = &element.facts else { continue };
            if facts.role != "Button" || facts.name.as_deref() != Some(text.label(WEB_OK.label_key)) {
                continue;
            }
            if let Some(hit) = record.hits.iter().find(|hit| hit.owner == element.id && hit.part == element.part) {
                let mut response = output.response.clone();
                response.id = element.id;
                response.rect = hit.rect;
                response.interact_rect = hit.rect;
                registry::register_response(WEB_OK.id, hit.rect, &response);
            }
        }
    }
    output.picked.is_some() || output.closed.is_some()
}
