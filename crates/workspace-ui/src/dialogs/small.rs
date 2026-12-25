//! Independent views for the remaining small dialogs.

use craft::behavior::Proposal;
use craft::theme::ControlSize;
use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _, Sizing};
use craft::ui::layout_components::Row;
use craft::ui::runtime::focus::{self, FocusTarget};
use craft::ui::text::{NumberField, TextField as SdkTextField};
use egui::{Color32, RichText, Sense, Ui, vec2};
use lightcraft_workspace_api::{
    dialogs::common::{
        AllMetadataSnapshot, CaptureMode, CaptureTimeDraft, CaptureTimeSnapshot, ConfirmRejectedSnapshot, ContactSheetDraft, CreatePresetDraft,
        DeleteEffectsSnapshot, DeleteKeywordSnapshot, DeletePresetGroupSnapshot, EmptyRecentlyDeletedSnapshot, KeywordTagDraft, LABEL_COLORS,
        LABEL_NAMES, LabelNamesDraft, LabelSetSnapshot, LensDatabaseSnapshot, LightroomCatalogSnapshot, LightroomResultSnapshot, MoveKeywordSnapshot,
        MovePhotosDraft, NewAlbumDraft, RemoveFolderSnapshot, SelectionSettingsDraft,
    },
    edit::Destination,
    keyword_list::hover_path,
};

use crate::form::measuring;
use crate::labels::Labels;
use crate::registry;
use crate::text::{FormatArg, Text};
use crate::theme::Tokens;

use super::{export, shell};

fn count(value: u64) -> FormatArg<'static> {
    FormatArg::Count(usize::try_from(value).unwrap_or(usize::MAX))
}

fn text_field(
    ui: &mut Ui,
    widget: &str,
    value: &mut String,
    label: &str,
    hint: &str,
    options: crate::text_field::Options<'_>,
) -> crate::text_field::TextFieldResponse {
    crate::text_field::TextField::singleline(widget, value).hint(hint.to_owned()).label(label.to_owned()).width(f32::INFINITY).show(ui, options)
}

/// A one-field prompt (`field:prompt`) or Rename Album (`field:albumName`).
pub fn text_prompt(ui: &mut Ui, value: &mut String, hint: &str, widget: &str, text: &impl Text, options: crate::text_field::Options<'_>) -> bool {
    shell::dialog_field(ui, widget, value, text.label(hint), options)
}

fn new_album_name_field(ui: &mut Ui, value: &mut String, text: &impl Text) -> bool {
    let real = !measuring(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(1.0), 24.0), Sense::hover());
    let mut draft = value.clone();
    let target = if real { &mut *value } else { &mut draft };
    let shown = SdkTextField::new(text.label("Name").to_owned(), Bind::bound(target))
        .id_salt("field:albumName")
        .placeholder(text.label("Name").to_owned())
        .limit(None)
        .select_on_focus()
        .submits()
        .show_at(ui, rect);
    if real {
        registry::register_response("field:albumName", shown.response.rect, &shown.response);
    }
    if real
        && ui.is_enabled()
        && (crate::form::just_opened(ui, "field:albumName")
            || (!shown.response.has_focus()
                && !shown.submitted
                && !shown.escaped
                && shown.left_by_tab.is_none()
                && ui.memory(|memory| memory.focused().is_none())))
    {
        focus::request(ui.ctx(), FocusTarget::Id(shown.response.id));
    }
    real && ui.is_enabled() && shown.submitted
}

/// New Album / Create Folder body.
pub fn new_album(ui: &mut Ui, draft: &mut NewAlbumDraft, text: &impl Text) -> bool {
    let submitted = new_album_name_field(ui, &mut draft.name, text);
    if draft.include_selected_available() {
        ui.add_space(6.0);
        let mut candidate = draft.include_selected;
        let shown = Checkbox::new(Bind::bound(&mut candidate))
            .id_salt("albumIncludeSelected")
            .label(text.label("Include selected photos").to_owned())
            .show(ui);
        if !measuring(ui) {
            registry::register_response("check:albumIncludeSelected", shown.response.rect, &shown.response);
            if ui.is_enabled() {
                draft.include_selected = candidate;
            }
        }
    }
    submitted
}

/// Create Preset body, including the shared settings-group checklist.
pub fn create_preset(ui: &mut Ui, draft: &mut CreatePresetDraft, labels: &Labels, text: &impl Text, options: crate::text_field::Options<'_>) -> bool {
    let mut local = draft.clone();
    let submitted = shell::dialog_field(ui, "field:presetName", &mut local.name, text.label("Preset name"), options);
    crate::text_field::TextField::singleline("field:presetGroup", &mut local.group)
        .hint(text.label("Group"))
        .label(text.label("Group"))
        .width(f32::INFINITY)
        .show(ui, options);
    let t = Tokens::get(ui.ctx());
    ui.label(RichText::new(text.label("Settings to include")).color(t.text_dim));
    export::group_checklist(ui, labels, "presetInclude", &mut local.groups);
    if !measuring(ui) {
        *draft = local;
    }
    submitted
}

pub fn copy_settings(ui: &mut Ui, groups: &mut Vec<String>, labels: &Labels) {
    export::group_checklist(ui, labels, "copyGroup", groups);
}

/// Contact Sheet PDF body: paper, orientation, grid, captions and the page summary.
pub fn contact_sheet(ui: &mut Ui, draft: &mut ContactSheetDraft, selected: usize, text: &impl Text) {
    let live = !measuring(ui);
    let mut local = draft.clone();
    local.normalize();
    let pages = local.pages(selected);
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    ui.label(text.format(
        "{n} selected photo{} · {pages} page{}",
        &[
            ("", FormatArg::Text(plural(selected))),
            ("", FormatArg::Text(plural(pages))),
            ("n", FormatArg::Count(selected)),
            ("pages", FormatArg::Count(pages)),
        ],
    ));
    shell::field(ui, text.label("Paper"), |ui| {
        let entries = [
            craft::ui::contract::Entry::new("a4".to_owned(), "A4".to_owned()),
            craft::ui::contract::Entry::new("letter".to_owned(), text.label("Letter").to_owned()),
        ];
        if let Some(paper) =
            crate::form::picker(ui, "combo:contactSheetPaper", text.label("Paper"), local.paper.clone(), &entries, Some(local.paper.clone()), None)
        {
            local.paper = paper;
        }
    });
    shell::dialog_check(ui, "check:contactSheetLandscape", text.label("Landscape"), &mut local.landscape);
    shell::field(ui, text.label("Columns"), |ui| {
        let mut columns = local.columns as i32;
        whole_number(ui, "field:contactSheetColumns", text.label("Columns"), &mut columns, 1..=8, "");
        local.columns = columns.clamp(1, 8) as usize;
    });
    shell::field(ui, text.label("Rows"), |ui| {
        let mut rows = local.rows as i32;
        whole_number(ui, "field:contactSheetRows", text.label("Rows"), &mut rows, 1..=10, "");
        local.rows = rows.clamp(1, 10) as usize;
    });
    shell::dialog_check(ui, "check:contactSheetCaptions", text.label("Filename captions"), &mut local.captions);
    let t = Tokens::get(ui.ctx());
    ui.label(RichText::new(text.label("150 dpi · sRGB · current edits · fit without cropping")).color(t.text_label));
    ui.label(RichText::new(text.label("Choose a PDF destination after confirming. Print the PDF from your viewer.")).color(t.text_label));
    if live {
        *draft = local;
    }
}

/// The preview host data for Paste/Sync local changes.
pub struct LocalPreview<'a> {
    pub key: egui::Id,
    pub summary: &'a str,
    pub photos: &'a [Destination],
}

fn local_details(ui: &mut Ui, key: egui::Id, groups: &[String], photos: &[Destination], text: &impl Text) {
    let page = crate::saved::preview_page(ui, key, photos.len(), text.label("Previous"), text.label("Next"));
    let start = page.start;
    egui::ScrollArea::vertical().id_salt(("changes", start)).max_height(130.).show(ui, |ui| {
        for entry in &photos[page] {
            let photo_id = entry.photo.to_string();
            ui.label(text.format("Photo {id}", &[("id", FormatArg::Text(&photo_id))]));
            for (group, label) in [("masks", "Masks"), ("spots", "Repairs")] {
                if !groups.iter().any(|g| g == group) {
                    continue;
                }
                let c = if group == "masks" { entry.masks } else { entry.spots };
                ui.label(text.format(
                    "{group} · Add {added} · Update {updated} · Remove {removed} · Unchanged {same} · Conflicts {conflicts} · Skip {skipped}",
                    &[
                        ("group", FormatArg::Text(text.label(label))),
                        ("added", count(c.added)),
                        ("updated", count(c.updated)),
                        ("removed", count(c.removed)),
                        ("same", count(c.unchanged)),
                        ("conflicts", count(c.conflicts)),
                        ("skipped", count(c.skipped)),
                    ],
                ));
                for (shown, label) in [
                    (c.outside, "Repair path or manual source outside the photo."),
                    (c.unavailable, "Could not load the destination for repair source selection."),
                    (c.no_source, "No source fits the whole repair stroke."),
                ] {
                    if shown {
                        ui.label(text.label(label));
                    }
                }
                if c.incompatible {
                    ui.label(text.label("Smart masks skipped because the original or its decoded image differs."));
                }
            }
        }
    });
}

fn local_mode(ui: &mut Ui, groups: &[String], replace: &mut bool, workspace: bool, preview: Option<LocalPreview<'_>>, text: &impl Text) -> bool {
    if !has_local_groups(groups) {
        if !measuring(ui) {
            *replace = false;
        }
        return false;
    }
    let live = !measuring(ui);
    let mut candidate = *replace;
    let response = crate::settings::controls::option_check(ui, &mut candidate, text.label("Replace selected masks or repairs"), workspace);
    if live {
        registry::register_response("replaceLocalEdits", response.rect, &response);
        if ui.is_enabled() {
            *replace = candidate;
        }
    }
    let shown_replace = if live { *replace } else { candidate };
    ui.label(text.label(if shown_replace {
        "An empty source clears the corresponding edits on the selected photos."
    } else {
        "Merge keeps existing edits and skips local changes to linked items."
    }));
    let review = Button::new(text.label("Preview local changes").to_owned()).id_salt("previewLocalEdits").size(ControlSize::Sm).show(ui);
    if live {
        registry::register_response("previewLocalEdits", review.response.rect, &review.response);
    }
    let preview_clicked = live && ui.is_enabled() && review.clicked();
    if let Some(preview) = preview {
        let line = ui.label(preview.summary);
        if live {
            ui.ctx().accesskit_node_builder(line.id, |node| node.set_live(egui::accesskit::Live::Polite));
            ui.collapsing(text.label("By photo"), |ui| local_details(ui, preview.key, groups, preview.photos, text));
        } else {
            ui.label(text.label("By photo"));
        }
    }
    preview_clicked
}

/// Local groups are only Masking and Remove.
fn has_local_groups(groups: &[String]) -> bool {
    groups.iter().any(|group| matches!(group.as_str(), "masks" | "spots"))
}

pub fn paste_settings(
    ui: &mut Ui,
    draft: &mut SelectionSettingsDraft,
    labels: &Labels,
    text: &impl Text,
    workspace: bool,
    preview: Option<LocalPreview<'_>>,
) -> bool {
    let n = draft.selected;
    let plural = if n == 1 { "" } else { "s" };
    let line = text
        .format("Paste into {n} photo{} — only settings that were copied are pasted", &[("n", FormatArg::Count(n)), ("", FormatArg::Text(plural))]);
    let t = Tokens::get(ui.ctx());
    ui.label(RichText::new(line).color(t.text_dim));
    export::group_checklist(ui, labels, "pasteGroup", &mut draft.groups);
    local_mode(ui, &draft.groups, &mut draft.replace_local_edits, workspace, preview, text)
}

pub fn sync_settings(
    ui: &mut Ui,
    draft: &mut SelectionSettingsDraft,
    source_name: Option<&str>,
    labels: &Labels,
    text: &impl Text,
    workspace: bool,
    preview: Option<LocalPreview<'_>>,
) -> bool {
    if let Some(name) = source_name {
        let n = draft.selected.saturating_sub(1);
        let count = text.format("{n} photo{}", &[("n", FormatArg::Count(n)), ("", FormatArg::Text(if n == 1 { "" } else { "s" }))]);
        let t = Tokens::get(ui.ctx());
        let palette = crate::theme::palette(ui, &t);
        crate::saved::sync_source(ui, &palette, text.label("Source"), name, &count);
    }
    export::group_checklist(ui, labels, "syncGroup", &mut draft.groups);
    local_mode(ui, &draft.groups, &mut draft.replace_local_edits, workspace, preview, text)
}

fn whole_number(ui: &mut Ui, name: &str, label: &str, value: &mut i32, range: std::ops::RangeInclusive<i32>, suffix: &str) {
    let mut exact = Some(f64::from(*value));
    let (rect, _) = ui.allocate_exact_size(vec2(72.0, 24.0), Sense::hover());
    let shown = NumberField::new(label.to_owned(), Bind::bound(&mut exact))
        .id_salt(("lc-whole-number", name))
        .range(f64::from(*range.start())..=f64::from(*range.end()))
        .step(1.0)
        .snap_typed(true)
        .commit_decimals(0)
        .fixed_decimals(0)
        .show_at(ui, rect);
    if !suffix.trim().is_empty() {
        ui.label(suffix.trim());
    }
    if measuring(ui) {
        return;
    }
    registry::register_response(name, rect, &shown.response);
    if let Some(v) = exact.filter(|v| v.is_finite()) {
        *value = (v.round() as i64).clamp(i64::from(*range.start()), i64::from(*range.end())) as i32;
    }
}

fn decimal_number(ui: &mut Ui, name: &str, label: &str, value: &mut f32, range: std::ops::RangeInclusive<f64>, step: f64, decimals: usize) {
    let mut exact = Some(f64::from(*value));
    let (rect, _) = ui.allocate_exact_size(vec2(80.0, 24.0), Sense::hover());
    let shown = NumberField::new(label.to_owned(), Bind::bound(&mut exact))
        .id_salt(("lc-decimal-number", name))
        .range(range)
        .step(step)
        .commit_decimals(decimals)
        .fixed_decimals(decimals)
        .show_at(ui, rect);
    if measuring(ui) {
        return;
    }
    registry::register_response(name, rect, &shown.response);
    if let Some(v) = exact.filter(|v| v.is_finite()) {
        *value = v as f32;
    }
}

/// Edit Capture Time body.
pub fn capture_time(
    ui: &mut Ui,
    draft: &mut CaptureTimeDraft,
    snapshot: &CaptureTimeSnapshot,
    text: &impl Text,
    options: crate::text_field::Options<'_>,
) {
    let mut local = draft.clone();
    let live = !measuring(ui);
    let n = snapshot.selected;
    shell::field(ui, text.label("Change"), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (i, (label, mode)) in [("Set date & time", "set"), ("Shift by", "shift"), ("Time zone", "zone")].iter().enumerate() {
            let shown = crate::text_button::show(ui, &format!("captureMode-{i}"), text.label(label), local.mode == *mode);
            if live && ui.is_enabled() && shown.clicked() {
                local.mode = (*mode).to_owned();
            }
        }
    });
    let mode = CaptureMode::parse(&local.mode);
    match mode {
        CaptureMode::Set => {
            shell::field(ui, text.label("New time"), |ui| {
                text_field(ui, "field:captureTime", &mut local.time, text.label("New time"), "2026-09-30 14:05:00", options);
            });
            if n > 1 {
                shell::dialog_check(ui, "captureTimeEach", text.label("Give every selected photo this time"), &mut local.each);
            }
        }
        CaptureMode::Shift => {
            shell::field(ui, text.label("Shift"), |ui| {
                whole_number(ui, "field:captureDays", text.label("Days"), &mut local.days, -36_500..=36_500, " d");
                whole_number(ui, "field:captureHours", text.label("Hours"), &mut local.hours, -100_000..=100_000, " h");
                whole_number(ui, "field:captureMinutes", text.label("Minutes"), &mut local.minutes, -1_000_000..=1_000_000, " min");
            });
        }
        CaptureMode::Zone => {
            shell::field(ui, text.label("Hours"), |ui| {
                decimal_number(ui, "field:captureZone", text.label("Hours"), &mut local.zone, -26.0..=26.0, 0.25, 2);
            });
        }
    }
    if let Some(preview) = &snapshot.preview {
        let t = Tokens::get(ui.ctx());
        let line = match &preview.after {
            Some(after) => format!("{}: {} → {}", preview.name, preview.current.replace('T', " "), after.replace('T', " ")),
            None if preview.unreadable && !(mode == CaptureMode::Set && n == 1) => {
                text.label("The active photo's capture time can't be read").to_owned()
            }
            None => text.label("Enter a date as YYYY-MM-DD HH:MM:SS").to_owned(),
        };
        ui.label(RichText::new(line).color(t.text_label));
    }
    if n > 1 {
        let t = Tokens::get(ui.ctx());
        let note = if mode == CaptureMode::Set && local.each {
            text.format("All {n} selected photos get this time.", &[("n", FormatArg::Count(n))])
        } else {
            text.format("All {n} selected photos move by the same amount.", &[("n", FormatArg::Count(n))])
        };
        ui.label(RichText::new(note).color(t.text_dim));
    }
    if live {
        *draft = local;
    }
}

/// Create / Edit Keyword Tag body. Measurement passes neither mutate the draft nor call `observe`.
pub fn keyword_tag(ui: &mut Ui, draft: &mut KeywordTagDraft, text: &impl Text, observe: &mut dyn FnMut(&Ui, &str, &egui::Response)) -> bool {
    let live = !measuring(ui);
    let mut local = draft.clone();
    let caller = (local.editing.clone(), local.parent.clone());
    let caller_ref = &caller;

    let field = |ui: &mut Ui, alias: &str, label: &str, hint: &str, value: &mut String, first: bool| -> bool {
        let real = !measuring(ui);
        let item = |measuring: bool| {
            let field = SdkTextField::new(text.label(label).to_owned(), Bind::given(value.clone()))
                .id_salt(("keyword-tag-fields", caller_ref, alias, measuring))
                .placeholder(text.label(hint).to_owned())
                .limit(None)
                .submits();
            if first { field.select_on_focus() } else { field }
        };
        if !real {
            let child = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).sizing_pass().invisible());
            let size = Row::new().measure_in(&child, Proposal::Ideal, |ui, _| item(true).show(ui));
            ui.allocate_exact_size(vec2(ui.available_width().max(1.0), size.y), Sense::hover());
            return false;
        }
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(1.0), 24.0), Sense::hover());
        let shown = item(false).show_at(ui, rect);
        registry::register_response(alias, shown.response.rect, &shown.response);
        if !ui.is_enabled() {
            return false;
        }
        if let Some(next) = shown.events.landed() {
            *value = next.clone();
        }
        if first && crate::form::just_opened(ui, "keyword-tag") {
            focus::request(ui.ctx(), FocusTarget::Id(shown.response.id));
        }
        shown.submitted
    };

    fn option(
        ui: &mut Ui,
        caller: &(Option<String>, Option<String>),
        alias: &str,
        label: String,
        value: &mut bool,
        enabled: bool,
        observe: &mut dyn FnMut(&Ui, &str, &egui::Response),
    ) {
        let current = *value;
        let enabled = enabled && ui.is_enabled();
        let item = |measuring: bool| {
            Checkbox::new(Bind::given(current))
                .id_salt(("keyword-tag-options", caller, alias, measuring))
                .label(label.clone())
                .enabled(enabled)
                .sizing(Sizing::FillWidth)
        };
        if measuring(ui) {
            let child = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).sizing_pass().invisible());
            let size = Row::new().measure_in(&child, Proposal::Ideal, |ui, _| item(true).show(ui));
            ui.allocate_exact_size(size, Sense::hover());
            return;
        }
        let out = item(false).show(ui);
        registry::register_response(alias, out.response.rect, &out.response);
        observe(ui, alias, &out.response);
        if let Some(&next) = out.events.committed()
            && enabled
            && next != current
        {
            *value = next;
        }
    }

    let caption = |ui: &mut Ui, key: &str| {
        ui.add(egui::Label::new(RichText::new(text.label(key)).color(Tokens::get(ui.ctx()).text_dim)).selectable(false));
    };
    caption(ui, "Keyword Name");
    let mut submitted = field(ui, "field:keywordTagName", "Keyword Name", "Keyword Name", &mut local.name, true);
    ui.add_space(4.0);
    caption(ui, "Synonyms");
    submitted |= field(ui, "field:keywordSynonyms", "Synonyms", "Separated by commas", &mut local.synonyms, false);
    ui.add_space(6.0);
    if local.editing.is_none() {
        if let Some(parent) = local.parent.as_ref() {
            let label = text.format("Put inside “{parent}”", &[("parent", FormatArg::Text(&hover_path(parent)))]);
            option(ui, &caller, "check:keywordInside", label, &mut local.inside, true, observe);
        }
        option(
            ui,
            &caller,
            "check:keywordAddToSelected",
            text.label("Add to Selected Photos").to_owned(),
            &mut local.add_to_selected,
            local.has_selection,
            observe,
        );
        ui.add_space(4.0);
    }
    caption(ui, "Keyword Tag Options");
    for (on, label, alias) in [
        (&mut local.include_on_export, "Include on Export", "check:keywordIncludeOnExport"),
        (&mut local.export_containing, "Export Containing Keywords", "check:keywordExportContaining"),
        (&mut local.export_synonyms, "Export Synonyms", "check:keywordExportSynonyms"),
        (&mut local.person, "Person", "check:keywordPerson"),
    ] {
        option(ui, &caller, alias, text.label(label).to_owned(), on, true, observe);
    }
    if live {
        *draft = local;
    }
    submitted
}

fn label_name_field(ui: &mut Ui, real: bool, alias: &str, label: &str, value: &mut String, hint: &str) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(1.0), 24.0), Sense::hover());
    let eligible = ui.is_enabled() && ui.is_visible() && ui.clip_rect().intersects(rect) && real;
    let mut local = value.clone();
    let target = if real { value } else { &mut local };
    let shown =
        SdkTextField::new(label.to_owned(), Bind::bound(target)).id_salt(alias).placeholder(hint.to_owned()).limit(None).submits().show_at(ui, rect);
    if real {
        registry::register_response(alias, shown.response.rect, &shown.response);
    }
    eligible && shown.escaped
}

/// Edit Color Label Names body. Returns true when a field took Escape.
pub fn label_names(ui: &mut Ui, draft: &mut LabelNamesDraft, sets: &[LabelSetSnapshot], text: &impl Text) -> bool {
    let real = !measuring(ui);
    let mut candidate = draft.clone();
    let mut escaped = false;
    shell::field(ui, text.label("Set"), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let choices = |ui: &mut Ui, candidate: &mut LabelNamesDraft| {
            for set in sets {
                if crate::text_button::show(ui, &format!("labelSet-{}", set.name), &set.name, false).clicked() && !measuring(ui) {
                    candidate.names.clone_from(&set.names);
                }
            }
        };
        if measuring(ui) && !ui.is_sizing_pass() {
            let mut sizing =
                ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).layout(*ui.layout()).sizing_pass().invisible());
            choices(&mut sizing, &mut candidate);
            ui.advance_cursor_after_rect(sizing.min_rect());
        } else {
            choices(ui, &mut candidate);
        }
    });
    for i in 0..LABEL_NAMES.len() {
        let colour = LABEL_NAMES[i];
        let rgb = LABEL_COLORS[i];
        shell::field(ui, text.label(colour), |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 6.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
            escaped |= label_name_field(
                ui,
                real,
                &format!("field:labelName-{}", colour.to_lowercase()),
                text.label(colour),
                &mut candidate.names[i],
                text.label(colour),
            );
        });
    }
    shell::field(ui, text.label("Save as set"), |ui| {
        escaped |= label_name_field(ui, real, "field:labelSetName", text.label("Save as set"), &mut candidate.save_as, text.label("Optional name"));
    });
    let t = Tokens::get(ui.ctx());
    ui.label(
        RichText::new(
            text.label("Names appear in the label menu, the filter bar and the Info panel, and are written to XMP. Empty = the colour's name."),
        )
        .color(t.text_dim),
    );
    if real && ui.is_enabled() {
        *draft = candidate;
    }
    escaped
}

/// All Metadata body, filtered by its search text.
pub fn all_metadata(ui: &mut Ui, snapshot: &mut AllMetadataSnapshot, text: &impl Text, options: crate::text_field::Options<'_>) {
    let live = !measuring(ui);
    let mut search = snapshot.search.clone();
    let t = Tokens::get(ui.ctx());
    let header = if snapshot.selected_count > 1 {
        text.format("{n} selected photos", &[("n", FormatArg::Count(snapshot.selected_count))])
    } else {
        snapshot.title.clone()
    };
    ui.label(RichText::new(header).color(t.text_label));
    crate::text_field::TextField::singleline("field:metadataSearch", &mut search)
        .hint(text.label("Filter fields"))
        .label(text.label("Filter fields"))
        .width(f32::INFINITY)
        .show(ui, options);
    if live {
        snapshot.search.clone_from(&search);
    }
    let groups = snapshot.groups(&search);
    egui::ScrollArea::vertical().max_height(shell::list_height(ui, 440.0)).auto_shrink([false, true]).show(ui, |ui| {
        if groups.is_empty() {
            ui.label(RichText::new(text.label(&snapshot.note)).color(t.text_dim));
        }
        for group in &groups {
            ui.add_space(6.0);
            ui.label(RichText::new(&group.name).font(t.semibold(12.5)).color(t.text));
            egui::Grid::new(format!("meta-{}", group.name)).num_columns(2).spacing([16.0, 3.0]).striped(true).show(ui, |ui| {
                for (name, value) in &group.rows {
                    ui.label(RichText::new(name).color(t.text_dim));
                    if snapshot.is_mixed(&group.name, name) {
                        ui.add(egui::Label::new(RichText::new(text.label("Mixed")).italics().color(t.text_dim)).wrap());
                    } else {
                        ui.add(egui::Label::new(RichText::new(value).color(t.text_label)).wrap().selectable(true));
                    }
                    ui.end_row();
                }
            });
        }
    });
}

/// First-run lens database offer.
pub fn lens_database(ui: &mut Ui, snapshot: LensDatabaseSnapshot, text: &impl Text) {
    let t = Tokens::get(ui.ctx());
    ui.label(RichText::new(text.label("Download lens profiles?")).strong());
    ui.add_space(4.0);
    let paragraph = text.format(
        "Craftone can correct distortion and vignetting for many lenses using the open lens database (lensfun, about {size} MB).",
        &[("size", count(snapshot.size_mb))],
    );
    ui.add(egui::Label::new(paragraph).wrap());
    ui.add_space(4.0);
    ui.add(
        egui::Label::new(
            RichText::new(text.label("Nothing is downloaded until you choose Download. You can download it later from Settings.")).color(t.text_dim),
        )
        .wrap(),
    );
}

pub fn lightroom_catalog(ui: &mut Ui, snapshot: &LightroomCatalogSnapshot, text: &impl Text) {
    let t = Tokens::get(ui.ctx());
    ui.label(text.label("This is a Lightroom catalog, not a Craftone library. Import it into a Craftone library instead?"));
    ui.label(RichText::new(snapshot.catalog.as_deref().unwrap_or(snapshot.folder.as_str())).color(t.text_dim));
    let what = if snapshot.asks_destination {
        "The import reads the catalog without changing it. Next, choose whether its photos, edits, keywords and collections join the library open now or go into a new library."
    } else {
        "The import reads the catalog without changing it and adds its photos, edits, keywords and collections to the library open now."
    };
    ui.label(RichText::new(text.label(what)).color(t.text_dim));
}

pub fn lightroom_result(ui: &mut Ui, snapshot: &LightroomResultSnapshot, text: &impl Text) {
    ui.label(snapshot.summary.as_str());
    ui.add_space(8.0);
    if let Some(library) = &snapshot.library {
        ui.label(text.label("Destination library"));
        ui.add(egui::Label::new(library.as_str()).wrap().selectable(true));
        ui.label(text.label("Lightroom catalogs import into the open library; no separate catalog folder is created."));
    } else {
        ui.label(text.label("These photos are only in memory. Open a library on disk and import the catalog again to save them."));
    }
    for detail in &snapshot.details {
        ui.add(egui::Label::new(detail.as_str()).wrap().selectable(true));
    }
}

/// System Info rows and its clipboard button.
pub fn system_info(ui: &mut Ui, rows: &[(String, String)], text: &impl Text) {
    let t = Tokens::get(ui.ctx());
    egui::Grid::new("sysinfo").num_columns(2).spacing([16.0, 4.0]).striped(true).show(ui, |ui| {
        for (k, v) in rows {
            ui.label(RichText::new(text.label(k)).color(t.text_dim));
            ui.add(egui::Label::new(RichText::new(v).color(t.text_label)).wrap());
            ui.end_row();
        }
    });
    if shell::dialog_button(ui, "button:systemInfoCopy", text.label("Copy to Clipboard")) {
        let text: String = rows.iter().map(|(k, v)| format!("{k}: {v}\n")).collect();
        ui.ctx().copy_text(text);
    }
}

pub fn confirm_rejected(ui: &mut Ui, snapshot: &ConfirmRejectedSnapshot, text: &impl Text) {
    ui.label(text.format(
        "Move {count} rejected photos in this view to Recently Deleted? {hidden} are inside collapsed stacks.",
        &[("count", FormatArg::Count(snapshot.count)), ("hidden", FormatArg::Count(snapshot.hidden))],
    ));
    ui.label(text.label("This removes the listed photos from the library, including photos in albums. Files stay on disk."));
    let height = ui.text_style_height(&egui::TextStyle::Body);
    egui::ScrollArea::vertical().max_height(245.).show_rows(ui, height, snapshot.photos.len(), |ui, range| {
        for row in &snapshot.photos[range] {
            let mut name = row.file_name.clone();
            if let Some(copy) = &row.copy_name {
                name.push_str(" · ");
                name.push_str(copy);
            }
            if row.collapsed {
                name.push_str(" · ");
                name.push_str(text.label("Collapsed stack"));
            }
            ui.add(egui::Label::new(&name).truncate()).on_hover_text(name);
        }
    });
}

pub fn confirm_delete(ui: &mut Ui, count: usize, text: &impl Text) {
    let what =
        if count == 1 { text.label("this photo").to_owned() } else { text.format("these {count} photos", &[("count", FormatArg::Count(count))]) };
    ui.label(text.format("Move {what} to Recently Deleted?", &[("what", FormatArg::Text(&what))]));
    let t = Tokens::get(ui.ctx());
    ui.label(RichText::new(text.label("They can be restored from Recently Deleted until it is emptied.")).color(t.text_dim));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmptyDeletedIntent {
    CopyPaths,
    SavePaths,
}

/// Empty Recently Deleted body. Clipboard/write service work stays in the host.
pub fn empty_recently_deleted(
    ui: &mut Ui,
    snapshot: &EmptyRecentlyDeletedSnapshot,
    copy_pending: bool,
    can_save_paths: bool,
    text: &impl Text,
) -> Option<EmptyDeletedIntent> {
    let t = Tokens::get(ui.ctx());
    let what = if snapshot.photos == 1 {
        text.label("this photo").to_owned()
    } else {
        text.format("these {count} photos", &[("count", FormatArg::Count(snapshot.photos))])
    };
    ui.label(text.format("Remove {what} from the library?", &[("what", FormatArg::Text(&what))]));
    let storage = if cfg!(target_arch = "wasm32") {
        text.label("No files will be deleted from browser storage.")
    } else {
        text.label("No files will be deleted from disk.")
    };
    ui.label(RichText::new(storage).color(t.text_dim));
    match snapshot.files {
        0 => {}
        1 => {
            ui.label(RichText::new(text.label("This library will stop using one source path.")).color(t.text_dim));
        }
        n => {
            let count = text.format("This library will stop using {files} source paths.", &[("files", FormatArg::Count(n))]);
            ui.label(RichText::new(count).color(t.text_dim));
        }
    }
    let mut intent = None;
    if !snapshot.paths.is_empty() {
        if copy_pending {
            ui.label(text.label("Waiting for clipboard access…"));
        } else if shell::dialog_button(ui, "button:copyKeptPaths", text.label("Copy File Paths")) {
            intent = Some(EmptyDeletedIntent::CopyPaths);
        }
        if can_save_paths && shell::dialog_button(ui, "button:saveKeptPaths", text.label("Save Path List")) {
            intent = Some(EmptyDeletedIntent::SavePaths);
        }
    }
    ui.label(RichText::new(text.label("Undo returns the photos to Recently Deleted.")).color(t.text_dim));
    intent
}

pub fn move_keyword(ui: &mut Ui, snapshot: &MoveKeywordSnapshot, text: &impl Text) {
    let name = snapshot.keyword.rsplit('|').next().unwrap_or(&snapshot.keyword);
    let t = Tokens::get(ui.ctx());
    match &snapshot.parent {
        Some(parent) => {
            let shown = parent.replace('|', " › ");
            ui.label(text.format(
                "“{parent}” has a “{name}” already. Merge the two?",
                &[("parent", FormatArg::Text(&shown)), ("name", FormatArg::Text(name))],
            ));
        }
        None => {
            ui.label(text.format("There is a “{name}” at the top level already. Merge the two?", &[("name", FormatArg::Text(name))]));
        }
    }
    ui.label(RichText::new(text.label("Their photos and the keywords below them come together under one keyword.")).color(t.text_dim));
}

pub fn delete_keyword(ui: &mut Ui, snapshot: &DeleteKeywordSnapshot, text: &impl Text) {
    let name = snapshot.keyword.replace('|', " › ");
    let t = Tokens::get(ui.ctx());
    ui.label(text.format("Delete the keyword “{name}”?", &[("name", FormatArg::Text(&name))]));
    let detail = if snapshot.count == 0 {
        text.label("No photo has it; the keywords below it go too.").to_owned()
    } else {
        text.format(
            "It is taken off {count} photo{}, with the keywords below it. Undo brings it back.",
            &[("count", FormatArg::Count(snapshot.count)), ("", FormatArg::Text(if snapshot.count == 1 { "" } else { "s" }))],
        )
    };
    ui.label(RichText::new(detail).color(t.text_dim));
}

pub fn delete_effects(ui: &mut Ui, snapshot: &DeleteEffectsSnapshot, text: &impl Text) {
    let t = Tokens::get(ui.ctx());
    let what = match snapshot.names.as_slice() {
        [one] => text.format("Delete the effect preset “{name}”?", &[("name", FormatArg::Text(one))]),
        _ => text.format("Delete these {n} effect presets?", &[("n", FormatArg::Count(snapshot.names.len()))]),
    };
    ui.label(what);
    ui.label(RichText::new(text.label("Masks keep their sliders. Export presets first to keep a copy.")).color(t.text_dim));
}

pub fn delete_preset_group(ui: &mut Ui, snapshot: &DeletePresetGroupSnapshot, text: &impl Text) {
    let t = Tokens::get(ui.ctx());
    ui.label(if snapshot.count == 1 {
        text.format("Delete the group “{name}” and its only preset?", &[("name", FormatArg::Text(&snapshot.name))])
    } else {
        text.format(
            "Delete the group “{name}” and its {n} presets?",
            &[("name", FormatArg::Text(&snapshot.name)), ("n", FormatArg::Count(snapshot.count))],
        )
    });
    ui.label(RichText::new(text.label("This can't be undone. Export presets first to keep a copy.")).color(t.text_dim));
}

pub fn move_photos(ui: &mut Ui, draft: &mut MovePhotosDraft, text: &impl Text) {
    let t = Tokens::get(ui.ctx());
    let n = draft.files;
    ui.label(text.format(
        "Move {n} file{} to “{}”?",
        &[("n", FormatArg::Count(n)), ("", FormatArg::Text(if n == 1 { "" } else { "s" })), ("", FormatArg::Text(&draft.name))],
    ));
    ui.label(RichText::new(text.label("Their files and XMP sidecars move on disk. Edit → Undo moves them back.")).color(t.text_dim));
    ui.add_space(4.0);
    let real = !measuring(ui);
    let mut candidate = draft.dont_ask;
    let shown = Checkbox::new(Bind::bound(&mut candidate))
        .id_salt("moveDontAsk")
        .label(text.label("Don't ask again").to_owned())
        .tooltip(text.label("Settings → Confirm before moving photos to another folder on disk turns it back on").to_owned())
        .show(ui);
    if real {
        registry::register_response("check:moveDontAsk", shown.response.rect, &shown.response);
        if ui.is_enabled() {
            draft.dont_ask = candidate;
        }
    }
}

pub fn remove_folder(ui: &mut Ui, snapshot: &RemoveFolderSnapshot, text: &impl Text) {
    let t = Tokens::get(ui.ctx());
    ui.label(text.format(
        "Remove “{name}” and its {count} photo{} from the library?",
        &[
            ("name", FormatArg::Text(&snapshot.name)),
            ("count", FormatArg::Count(snapshot.count)),
            ("", FormatArg::Text(if snapshot.count == 1 { "" } else { "s" })),
        ],
    ));
    ui.label(RichText::new(&snapshot.path).color(t.text_dim));
    let scope =
        if snapshot.disk { "All the photos imported from this disk are included." } else { "That includes the photos in the folders inside it." };
    ui.label(RichText::new(text.label(scope)).color(t.text_dim));
    ui.label(RichText::new(text.label("They move to Recently Deleted and can be restored; no file on disk is touched.")).color(t.text_dim));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labels::Labels;
    use crate::text::LabelsText;
    use egui_kittest::{Harness, kittest::Queryable};
    use lightcraft_workspace_api::dialogs::common::MetadataRow;

    fn setup(ctx: &egui::Context) {
        let mut fonts = egui::FontDefinitions::default();
        let proportional = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts.families.insert(egui::FontFamily::Name(crate::theme::FONT_SEMIBOLD.into()), proportional);
        ctx.set_fonts(fonts);
    }

    #[test]
    fn all_metadata_shows_the_selected_count_and_mixed_rows() {
        let snapshot = AllMetadataSnapshot {
            title: "IMG_0001.JPG".into(),
            exif: vec![
                MetadataRow { group: "Camera".into(), name: "Model".into(), value: "X100".into(), mixed: false },
                MetadataRow { group: "Camera".into(), name: "Serial".into(), value: String::new(), mixed: true },
            ],
            xmp: vec![],
            note: "No metadata found".into(),
            search: String::new(),
            selected_count: 3,
        };
        let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(720.0, 480.0)).build_ui_state(
            |ui, snapshot: &mut AllMetadataSnapshot| {
                let labels = Labels::default();
                all_metadata(ui, snapshot, &LabelsText(&labels), crate::text_field::Options::default());
            },
            snapshot,
        );
        h.run_steps(3);
        assert!(h.query_by_label("3 selected photos").is_some());
        assert!(h.query_by_label("X100").is_some());
        assert!(h.query_by_label("Mixed").is_some());
        h.state_mut().search = "Mixed".into();
        h.run_steps(2);
        assert!(h.query_by_label("Serial").is_some());
        assert!(h.query_by_label("Model").is_none(), "filtering by Mixed drops shared rows");
    }
}
