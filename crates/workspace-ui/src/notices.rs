//! Notice and quit-prompt text assembly plus the modal framework dialog.

use std::cell::{Cell, RefCell};

use craft::ui::contract::{Bind, Props as _, ShowContainer as _};
use craft::ui::dialog::Dialog;
use craft::ui::runtime::focus::{self, FocusTarget};
use craft::ui::runtime::overlay::Backdrop;
use egui::{Id, LayerId, Response, RichText, Ui};
use lightcraft_workspace_api::host::Space;
use lightcraft_workspace_api::notices::{self as model, DiskSpaceNotice, GpuNotice, PromptAction, PromptModel};

use crate::{
    dialogs::shell::{FooterSpec, footer_button_responses},
    form::measuring,
    input::{clear_prompt_focus, prompt_event},
    text::{FormatArg, Text},
    theme::Tokens,
};

pub const KEYS: &[&str] = &[
    model::DISK_NOTICE_KEY,
    model::GPU_NOTICE_KEY,
    model::GPU_NOTICE_NIXOS_KEY,
    model::QUIT_TASKS_TITLE,
    model::QUIT_UNSAVED_TITLE,
    model::QUIT_TASKS_ONE_KEY,
    model::QUIT_TASKS_MANY_KEY,
    model::QUIT_UNSAVED_KEY,
    "Quit Anyway",
    "Cancel",
    "Try Saving Again",
    "Open Performance Settings",
    "OK",
];

pub struct PromptRender<'a> {
    pub activate: &'a mut Option<usize>,
    pub drawn: &'a mut bool,
    pub layer: &'a mut Option<LayerId>,
    pub button_ids: &'a mut Vec<(String, Id)>,
    pub events: &'a mut Vec<egui::Event>,
}

pub fn tasks_message(count: usize, names: &str, text: &dyn Text) -> String {
    if count == 1 {
        text.format(model::QUIT_TASKS_ONE_KEY, &[("names", FormatArg::Text(names))])
    } else {
        text.format(model::QUIT_TASKS_MANY_KEY, &[("n", FormatArg::Count(count)), ("names", FormatArg::Text(names))])
    }
}

pub fn unsaved_message(count: usize, error: &str, text: &dyn Text) -> String {
    let plural = if count == 1 { "" } else { "s" };
    let lost = if count == 1 { "it is" } else { "they are" };
    text.format(
        model::QUIT_UNSAVED_KEY,
        &[("", FormatArg::Text(plural)), ("", FormatArg::Text(lost)), ("n", FormatArg::Count(count)), ("e", FormatArg::Text(error))],
    )
}

pub fn disk_space_notice(alert: &Space, text: &dyn Text) -> String {
    let notice = DiskSpaceNotice::from_space(alert);
    text.format(
        model::DISK_NOTICE_KEY,
        &[("free", FormatArg::Text(&notice.free)), ("total", FormatArg::Text(&notice.total)), ("cache", FormatArg::Text(&notice.cache))],
    )
}

pub fn gpu_notice(reason: Option<&str>, enabled: bool, text: &dyn Text) -> Option<String> {
    let notice = GpuNotice::from_reason(reason, enabled)?;
    let mut out = text.label(model::GPU_NOTICE_KEY).to_owned();
    if notice.nixos {
        out.push(' ');
        out.push_str(text.label(model::GPU_NOTICE_NIXOS_KEY));
    }
    Some(out)
}

/// Draw one modal prompt and return the chosen button action.
pub fn prompt(ui: &mut Ui, model: &PromptModel, render: PromptRender<'_>, text: &dyn Text, stack: usize) -> Option<PromptAction> {
    if measuring(ui) {
        return None;
    }
    let ctx = ui.ctx().clone();
    let t = Tokens::get(&ctx);
    let last = model.buttons.len().checked_sub(1)?;
    *render.drawn = true;
    let cancel_index = model.cancel_index.min(last);
    let mut chosen = render.activate.take().filter(|index| *index <= last);
    let specs: Vec<FooterSpec> = model
        .buttons
        .iter()
        .map(|button| FooterSpec {
            label: text.label(button.label_key).to_owned(),
            name: format!("button:{}", button.id),
            enabled: true,
            primary: false,
        })
        .collect();
    let picked = Cell::new(None);
    let shown_layer: Cell<Option<LayerId>> = Cell::new(None);
    let responses: RefCell<Vec<Response>> = RefCell::new(Vec::new());
    let restored = std::mem::take(render.events);
    let gave_back = !restored.is_empty();
    if gave_back {
        ctx.input_mut(|live| live.events.extend(restored));
    }
    craft::ui::runtime::overlay::stack_place(&ctx, stack, Id::unique(model.id), || {
        let output = Dialog::new(text.label(model.title_key).to_owned())
            .id(Id::unique(model.id))
            .opened(Bind::given(true))
            .closable(false)
            .backdrop(Backdrop::Scrim)
            .footer(|ui, _| {
                let (clicked, shown) = footer_button_responses(ui, model.id, &specs);
                if clicked.is_some() {
                    picked.set(clicked);
                }
                if !shown.is_empty() {
                    *responses.borrow_mut() = shown;
                }
            })
            .show(ui, |ui, _| {
                if ui.is_sizing_pass() {
                    ui.ctx().request_discard("notice prompt: settle its buttons before input");
                } else if !measuring(ui) {
                    shown_layer.set(Some(ui.layer_id()));
                }
                ui.set_width(420.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.add(egui::Label::new(RichText::new(&model.text).color(t.text_label)).wrap());
            })
            .output;
        if measuring(ui) {
            return;
        }
        if let Some(layer) = shown_layer.get() {
            *render.layer = Some(layer);
        }
        let responses = responses.borrow();
        *render.button_ids = specs.iter().zip(responses.iter()).map(|(spec, response)| (spec.name.clone(), response.id)).collect();
        if let Some(safe) = responses.get(cancel_index)
            && !responses.iter().any(Response::has_focus)
        {
            focus::request(&ctx, FocusTarget::Id(safe.id));
        }
        ctx.accesskit_node_builder(output.response.id, |node| {
            node.set_role(egui::accesskit::Role::AlertDialog);
            node.set_modal();
            node.set_description(model.text.clone());
        });
        if chosen.is_none() {
            chosen = picked.get().filter(|index| *index <= last).or(output.closed.map(|_| cancel_index));
        }
    });
    if gave_back {
        ctx.input_mut(|live| live.events.retain(|event| !prompt_event(event)));
    }
    if chosen.is_some() {
        clear_prompt_focus(&ctx);
    }
    chosen.and_then(|index| model.buttons.get(index).map(|button| button.action))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct English;
    impl Text for English {
        fn label<'a>(&'a self, key: &'a str) -> &'a str {
            key
        }
    }

    #[test]
    fn prompt_text_helpers_follow_the_legacy_plural_and_gpu_policy() {
        assert_eq!(tasks_message(1, "Exporting", &English), "1 task is still running: Exporting. Quitting stops it.");
        assert_eq!(tasks_message(2, "Exporting, Importing", &English), "2 tasks are still running: Exporting, Importing. Quitting stops them.");
        assert!(disk_space_notice(&Space { available: 1 << 30, total: 500 << 30, cache: 1 << 20 }, &English).contains("1.0 GB free of 500 GB"));
        assert!(gpu_notice(Some("no GPU adapter among Vulkan"), true, &English).is_some_and(|text| text.starts_with("No graphics processor found")));
        assert!(gpu_notice(Some("no GPU adapter among Vulkan"), false, &English).is_none());
    }
}
