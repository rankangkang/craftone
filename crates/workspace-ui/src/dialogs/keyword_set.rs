//! Edit Keyword Set: the framework form over the nine-slot keyword-set draft.

use craft::behavior::ColumnWidth;
use craft::ui::choice::Checkbox;
use craft::ui::contract::overlay::Outside;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::{Shade, Text as UiText};
use craft::ui::layout_components::{Grid, Stack};
use craft::ui::patterns::form_dialogs::FormDialog;
use craft::ui::runtime::env::ThemeScope;
use craft::ui::text::TextField;
use egui::Ui;
use lightcraft_workspace_api::dialogs::keymap::menu_text;
use lightcraft_workspace_api::dialogs::keyword_set::{Draft, SLOT_COUNT};

use crate::form::measuring;
use crate::registry;
use crate::text::{FormatArg, Text};

pub const KEYS: &[&str] = &["Edit Keyword Set", "Set name", "Save", "Cancel", "Save as a new set"];

pub const FORMAT_KEYS: &[&str] = &["Keywords ({first}–{last})"];

const COLUMNS: &[ColumnWidth] = &[ColumnWidth::Fixed(130.0); 3];

/// What the form reported in this pass. The host maps acceptance to `confirmed` and closing to
/// dismissal, keeping the dialog's overlay, title-bar drag region and modal layer host-owned.
pub struct Output {
    pub response: egui::Response,
    pub accepted: Option<Draft>,
    pub closed: bool,
}

fn register(ui: &Ui, id: impl Into<String>, response: &egui::Response) {
    if !measuring(ui) {
        registry::register_response(id, response.rect, response);
    }
}

fn body(ui: &mut Ui, draft: &mut Draft, replacing: bool, text: &impl Text) -> bool {
    UiText::new(text.label("Set name").to_owned()).shade(Shade::Muted).show(ui);
    let name = TextField::new(text.label("Set name").to_owned(), Bind::bound(&mut draft.name))
        .id_salt("keyword-set-name")
        .placeholder(text.label("Set name").to_owned())
        .select_on_focus()
        .limit(None)
        .sizing(Sizing::FillWidth)
        .show(ui);
    register(ui, "field:keywordSetName", &name.response);
    let mut escaped = !measuring(ui) && name.escaped;
    let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
    let first = menu_text("Alt+1", mac);
    let last = menu_text(&format!("Alt+{SLOT_COUNT}"), mac);
    UiText::new(text.format("Keywords ({first}–{last})", &[("first", FormatArg::Text(&first)), ("last", FormatArg::Text(&last))]))
        .shade(Shade::Muted)
        .show(ui);
    draft.normalize();
    Grid::new(COLUMNS).show(ui, |ui, _| {
        for (i, slot) in draft.slots.iter_mut().enumerate() {
            let label = menu_text(&format!("Alt+{}", i + 1), mac);
            let shown = TextField::new(label.clone(), Bind::bound(slot))
                .id_salt(("keyword-set-slot", i))
                .placeholder(label)
                .limit(None)
                .sizing(Sizing::FillWidth)
                .show(ui);
            escaped |= !measuring(ui) && shown.escaped;
            register(ui, format!("field:keywordSetSlot:{}", i + 1), &shown.response);
        }
    });
    if replacing {
        let shown =
            Checkbox::new(Bind::bound(&mut draft.as_new)).id_salt("keyword-set-as-new").label(text.label("Save as a new set").to_owned()).show(ui);
        register(ui, "check:keywordSetAsNew", &shown.response);
    }
    escaped
}

/// Show the Edit Keyword Set form over `draft`. Measure/sizing passes neither register controls,
/// commit draft changes, take focus, nor trigger an intent.
pub fn show(ui: &mut Ui, draft: &mut Draft, replacing: bool, mode: craft::theme::Mode, blocked: bool, text: &impl Text) -> Option<Output> {
    if measuring(ui) {
        return None;
    }
    let mut response: Option<egui::Response> = None;
    let mut accepted: Option<Draft> = None;
    let mut closed = false;
    let (_, record) = craft::ui::runtime::inspect::record(ui, egui::Id::unique("keyword-set-inspect"), |ui| {
        Stack::new().theme(ThemeScope::new().mode(mode)).show(ui, |ui, _| {
            let mut working = draft.normalized();
            let output = FormDialog::new(text.label("Edit Keyword Set").to_owned(), Bind::bound(&mut working))
                .ok_label(text.label("Save").to_owned())
                .cancel_label(text.label("Cancel").to_owned())
                .alt_resets(false)
                .closable(false)
                .opened(Bind::given(true))
                .shaped(|dialog| {
                    dialog.id(egui::Id::unique("lightcraft.keyword-set")).enabled(!blocked).overlay(|mut overlay| {
                        overlay.dismiss = overlay.dismiss.outside(Outside::Keep);
                        overlay
                    })
                })
                .show(ui, |ui, cx, values| {
                    if body(ui, values, replacing, text) {
                        cx.request_close_as(craft::ui::runtime::overlay::CloseReason::Escape);
                    }
                    true
                });
            if !measuring(ui) {
                *draft = working;
            }
            accepted = output.accepted;
            closed = output.closed.is_some();
            response = Some(output.response);
        });
    });
    let response = response?;
    if let Some(record) = record {
        for element in &record.elements {
            let Some(facts) = &element.facts else { continue };
            if facts.role != "Button" {
                continue;
            }
            let id = match facts.name.as_deref() {
                Some(name) if name == text.label("Save") => "button:dialogOk",
                Some(name) if name == text.label("Cancel") => "button:dialogCancel",
                _ => continue,
            };
            let hit = record.hits.iter().find(|hit| hit.owner == element.id && hit.part == element.part);
            let rect = hit.map_or(element.rect, |hit| hit.rect);
            let mut hit_response = response.clone();
            hit_response.id = element.id;
            hit_response.rect = rect;
            hit_response.interact_rect = rect;
            register(ui, id, &hit_response);
        }
    }
    register(ui, "dialog:window", &response);
    Some(Output { response, accepted, closed })
}
