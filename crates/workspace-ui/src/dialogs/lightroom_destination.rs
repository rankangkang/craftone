//! File ▸ Import Lightroom Catalog: choose whether the catalog merges into the open library or
//! creates and opens a new one.

use std::path::Path;

use craft::behavior::Proposal;
use craft::ui::buttons::Button;
use craft::ui::choice::{Checkbox, Radio, RadioGroup};
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::text::TextField;
use egui::{Align, Layout, RichText, Sense, Ui, vec2};
use lightcraft_workspace_api::dialogs::lightroom_destination::{Draft, Intent};

use crate::form::measuring;
use crate::text::{FormatArg, Text};
use crate::theme::Tokens;

use super::controls;

pub const KEYS: &[&str] = &[
    "Create a new library",
    "Library name",
    "Location",
    "Choose…",
    "The library is empty: the catalog's photos, collections and edits become its first.",
    "The catalog's photos, collections and edits join the ones already in this library.",
    "Craftone opens the new library, then imports the catalog into it. Its folder must be new or empty.",
    "Don't ask again (always merge into the open library)",
    "To be asked again: Settings → General → When importing a Lightroom catalog.",
];

pub const FORMAT_KEYS: &[&str] = &["Where should the Lightroom catalog “{catalog}” go?", "Merge into the open library “{library}” ({count} photo{})"];

pub struct View<'a> {
    pub catalog: &'a str,
    pub library: &'a str,
    pub photos: usize,
    /// Whether the host can show a folder picker for the new library's location.
    pub can_pick_folder: bool,
}

fn note(ui: &mut Ui, t: &Tokens, indent: f32, line: &str) {
    ui.horizontal(|ui| {
        ui.add_space(indent);
        ui.add(egui::Label::new(RichText::new(line).color(t.text_dim)).wrap());
    });
}

fn text_field(ui: &mut Ui, id: &str, label: &str, value: &mut String, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width.max(1.0), 24.0), Sense::hover());
    let shown = TextField::new(label.to_owned(), Bind::bound(value)).id_salt(id).limit(None).submits().show_at(ui, rect);
    controls::register(ui, id, &shown.response);
}

/// The destination dialog's body. Returns an intent when the host-owned folder picker was asked
/// for; measurement and sizing passes do not register controls, edit the draft or trigger it.
pub fn body(ui: &mut Ui, draft: &mut Draft, view: View<'_>, text: &impl Text) -> Option<Intent> {
    let measuring_now = measuring(ui);
    let t = Tokens::get(ui.ctx());
    let mut next = draft.clone();
    let file = Path::new(view.catalog).file_name().map_or_else(|| view.catalog.to_owned(), |name| name.to_string_lossy().into_owned());
    let question = text.format("Where should the Lightroom catalog “{catalog}” go?", &[("catalog", FormatArg::Text(&file))]);
    ui.label(&question);
    ui.label(RichText::new(view.catalog).color(t.text_dim));
    ui.add_space(4.0);
    let n = view.photos;
    let plural = if n == 1 { "" } else { "s" };
    let merge = text.format(
        "Merge into the open library “{library}” ({count} photo{})",
        &[("", FormatArg::Text(plural)), ("library", FormatArg::Text(view.library)), ("count", FormatArg::Count(n))],
    );
    let indent = ui.spacing().icon_width + ui.spacing().icon_spacing;
    let choices = |ui: &mut Ui, _: &mut craft::ui::contract::BodyCx<'_>| {
        let open = Radio::new(false).id_salt("lightroomDestination-open").label(merge.clone()).show(ui);
        controls::register(ui, "radio:lightroomDestination-open", &open);
        note(
            ui,
            &t,
            indent,
            if n == 0 {
                text.label("The library is empty: the catalog's photos, collections and edits become its first.")
            } else {
                text.label("The catalog's photos, collections and edits join the ones already in this library.")
            },
        );
        let new = Radio::new(true).id_salt("lightroomDestination-new").label(text.label("Create a new library").to_owned()).show(ui);
        controls::register(ui, "radio:lightroomDestination-new", &new);
    };
    // Measure in the legacy dialog's actual width, not the enclosing SDK column.
    let width = ui.available_width().max(1.0);
    let mut measuring_value = next.new_library;
    let mut intent = None;
    {
        let child = ui.new_child(
            egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(ui.cursor().min, vec2(width, f32::INFINITY))).sizing_pass().invisible(),
        );
        let size = RadioGroup::new(question.clone(), Bind::bound(&mut measuring_value)).id_salt("lightroomDestination").measure_in(
            &child,
            Proposal::Width(width),
            choices,
        );
        let (rect, _) = ui.allocate_exact_size(vec2(width, size.y.max(24.0)), Sense::hover());
        if !measuring_now {
            RadioGroup::new(question.clone(), Bind::bound(&mut next.new_library)).id_salt("lightroomDestination").show_at(ui, rect, choices);
        }
    }
    let choosing = next.new_library;
    ui.add_enabled_ui(choosing, |ui| {
        // A field's caption, left-aligned in a column as wide as the longer one (in any language).
        let font = egui::TextStyle::Body.resolve(ui.style());
        let caption_w = [text.label("Library name"), text.label("Location")]
            .iter()
            .map(|caption| ui.painter().layout_no_wrap((*caption).to_owned(), font.clone(), t.text_label).size().x)
            .fold(60.0_f32, f32::max)
            + 8.0;
        let caption = |ui: &mut Ui, line: &str| {
            ui.allocate_ui_with_layout(vec2(caption_w, 20.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(caption_w);
                ui.label(RichText::new(line).color(t.text_label));
            });
        };
        ui.horizontal(|ui| {
            ui.add_space(indent);
            caption(ui, text.label("Library name"));
            text_field(ui, "field:lightroomLibraryName", text.label("Library name"), &mut next.name, ui.available_width().max(120.0));
        });
        ui.horizontal(|ui| {
            ui.add_space(indent);
            caption(ui, text.label("Location"));
            let choose = view.can_pick_folder;
            let mut button = Button::new(text.label("Choose…").to_owned()).id_salt("lightroomLibraryChoose");
            let button_w = if choose { button.measure_in(ui, Proposal::Ideal).x.max(80.0) + ui.spacing().item_spacing.x } else { 0.0 };
            text_field(
                ui,
                "field:lightroomLibraryLocation",
                text.label("Location"),
                &mut next.location,
                (ui.available_width() - button_w).max(120.0),
            );
            if choose {
                let shown = button.show(ui);
                controls::register(ui, "button:lightroomLibraryChoose", &shown.response);
                if !measuring_now && ui.is_enabled() && shown.clicked() {
                    intent = Some(Intent::ChooseFolder);
                }
            }
        });
        note(ui, &t, indent, text.label("Craftone opens the new library, then imports the catalog into it. Its folder must be new or empty."));
    });
    ui.add_space(4.0);
    // It only speaks of merging: unticked and greyed out while a new library is chosen.
    let mut ticked = next.displayed_dont_ask();
    let shown = Checkbox::new(Bind::bound(&mut ticked))
        .id_salt("lightroomDontAsk")
        .label(text.label("Don't ask again (always merge into the open library)").to_owned())
        .enabled(!next.new_library)
        .show(ui);
    controls::register(ui, "check:lightroomDontAsk", &shown.response);
    if !measuring_now && !next.new_library {
        next.set_displayed_dont_ask(ticked);
    }
    ui.label(RichText::new(text.label("To be asked again: Settings → General → When importing a Lightroom catalog.")).size(11.0).color(t.text_dim));
    if !measuring_now {
        *draft = next;
    }
    intent
}
