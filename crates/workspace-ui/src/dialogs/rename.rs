//! Batch, person, and keyword rename views.

use craft::behavior::Proposal;
use craft::ui::buttons::{Button, ToggleButton};
use craft::ui::contract::{Bind, Props as _, Show as _};
use craft::ui::runtime::focus::{self, FocusTarget};
use craft::ui::text::{NumberField, TextField as SdkTextField};
use egui::{Color32, RichText, Sense, Ui, vec2};
use lightcraft_workspace_api::dialogs::rename::{
    BLOCK_EMPTY, BLOCK_INVALID, BLOCK_MISSING, BLOCK_SAME, PRESET_LABELS, PersonRenamePlan, RENAME_PREVIEW_ROWS, RenamePreviewRow,
};
use lightcraft_workspace_api::files::TemplateHelp;

use crate::form::{just_opened, measuring};
use crate::labels::Labels;
use crate::text_field::Edges;
use crate::theme::Tokens;

use super::controls;

pub const KEYS: &[&str] = &[
    "Name",
    "Date–Name",
    "Title–Seq",
    "Custom–Seq",
    "Template",
    "Tags",
    "Show the template tags; click one to insert it",
    "Checking names…",
    "Presets",
    "Start at",
    "New name",
    "Combine with the existing person",
    "The Tags button lists placeholders for the template, such as {date} or {seq}. Each file is renamed on disk along with its XMP sidecar; a name that is taken gets -1, -2…",
    BLOCK_EMPTY,
    BLOCK_INVALID,
    BLOCK_MISSING,
    BLOCK_SAME,
    "Cut",
    "Copy",
    "Paste",
    "Select All",
];

pub const FORMAT_KEYS: &[&str] = &[
    "{n} photo{}",
    "… and {more} more",
    "Renames {n} face{} across the library. The files are not changed.",
    "“{to}” is already a person. Combining them makes one person; Undo separates them again.",
    "Renames “{from}” on {n} photo{} (keywords below it too). Use | for levels, e.g. Travel|Italy. An existing name merges the two.",
];

pub struct Body<'a> {
    pub selected: usize,
    pub total: usize,
    pub preview: Option<&'a [RenamePreviewRow]>,
    pub help: &'a TemplateHelp,
    pub unknown: &'a [String],
    pub field_edges: Option<Edges>,
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn text_options<'a>(labels: &'a Labels, edges: Option<Edges>) -> crate::text_field::Options<'a> {
    crate::text_field::Options { menu: [labels.text("Cut"), labels.text("Copy"), labels.text("Paste"), labels.text("Select All")], edges }
}

/// A preset button at its whole width (the dialog widens to the row rather than cutting the last
/// one to an ellipsis). Any press applies the preset, including the active one.
fn preset_button(ui: &mut Ui, labels: &Labels, id: &str, label: &str, selected: bool) -> bool {
    let measuring_now = measuring(ui);
    let make = || ToggleButton::new(labels.text(label).to_owned(), Bind::given(selected)).id_salt(id);
    let size = if measuring_now {
        let child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_size(ui.cursor().min, vec2(ui.available_width().max(1.0), f32::INFINITY)))
                .sizing_pass()
                .invisible(),
        );
        make().measure_in(&child, Proposal::Ideal)
    } else {
        make().measure_in(ui, Proposal::Ideal)
    };
    let (rect, _) = ui.allocate_exact_size(vec2(size.x.ceil(), size.y.max(24.0)), Sense::hover());
    if measuring_now {
        return false;
    }
    let shown = make().show_at(ui, rect);
    controls::register(ui, format!("button:{id}"), &shown.response);
    shown.events.committed().is_some()
}

fn tags_toggle(ui: &mut Ui, labels: &Labels) -> bool {
    let key = egui::Id::unique(("renameTemplate", "tags-open"));
    let mut open = ui.ctx().data(|data| data.get_temp::<bool>(key)).unwrap_or(false);
    let shown = Button::new(labels.text("Tags").to_owned()).id_salt("renameTemplateTags").selected(open).show(ui);
    let clicked = !measuring(ui) && shown.clicked();
    let response = shown.response.on_hover_text(labels.text("Show the template tags; click one to insert it").to_owned());
    controls::register(ui, "button:renameTemplateTags", &response);
    if clicked {
        open = !open;
        ui.ctx().data_mut(|data| data.insert_temp(key, open));
    }
    open
}

fn start_field(ui: &mut Ui, labels: &Labels, start: &mut u32) {
    let label = labels.text("Start at");
    let mut value = Some(f64::from(*start));
    let (rect, _) = ui.allocate_exact_size(vec2(96.0_f32.min(ui.available_width().max(1.0)), 24.0), Sense::hover());
    let shown = NumberField::new(label.to_owned(), Bind::bound(&mut value))
        .id_salt("renameStart")
        .range(0.0..=999_999.0)
        .step(1.0)
        .snap_typed(true)
        .commit_decimals(0)
        .fixed_decimals(0)
        .show_at(ui, rect);
    controls::register(ui, "field:renameStart", &shown.response);
    if !measuring(ui)
        && let Some(value) = value.filter(|value| value.is_finite())
    {
        *start = value.round().clamp(0.0, 999_999.0) as u32;
    }
}

/// Same single-field dialog contract as a dialog's one field, with an SDK-owned editor.
fn name_field(ui: &mut Ui, labels: &Labels, field_edges: Option<Edges>, id: &str, value: &mut String, hint: &str) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(1.0), 24.0), Sense::hover());
    let shown_hint = labels.text(hint).to_owned();
    let options = text_options(labels, field_edges);
    // recorded, so the field's edit menu items (`{id}:paste` ...) are registered while that menu is open
    let (shown, record) = craft::ui::runtime::inspect::record(ui, egui::Id::unique(("name-field-inspect", id)), |ui| {
        SdkTextField::new(shown_hint.clone(), Bind::bound(value))
            .id_salt(id)
            .placeholder(shown_hint)
            .limit(None)
            .select_on_focus()
            .submits()
            .show_at(ui, rect)
    });
    if !measuring(ui) {
        crate::text_field::register_field(ui, id, &shown.response, record.as_deref(), options.menu);
    }
    if !measuring(ui)
        && ui.is_enabled()
        && (just_opened(ui, id)
            || (!shown.response.has_focus()
                && !shown.submitted
                && !shown.escaped
                && shown.left_by_tab.is_none()
                && ui.memory(|memory| memory.focused().is_none())))
    {
        focus::request(ui.ctx(), FocusTarget::Id(shown.response.id));
    }
    !measuring(ui) && shown.submitted
}

/// The body of the Rename dialog.
pub fn body(ui: &mut Ui, labels: &Labels, template: &mut String, start: &mut u32, info: Body<'_>) {
    let t = Tokens::get(ui.ctx());
    let n = info.selected;
    ui.label(RichText::new(labels.format("{n} photo{}", &[("n", n.to_string()), ("", plural(n).into())])).color(t.text_dim));
    let mut draft_template = template.clone();
    let mut draft_start = *start;
    // The template is the framework's text field; a tag from the Tags list goes in at its caret.
    let template_id = egui::Id::unique("rename-template");
    let tags_open = controls::field(ui, labels.text("Template"), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let mut open = false;
        controls::trailing_button_row(ui, |ui| {
            open = tags_toggle(ui, labels);
            let width = ui.available_width();
            crate::template::template_field(ui, "field:renameTemplate", labels.text("Template"), &mut draft_template, template_id, "{name}", width);
        });
        open
    });
    if tags_open {
        crate::template::tag_help(ui, "renameTemplate", &mut draft_template, template_id, info.help, labels);
    }
    crate::template::unknown_tags_warning(ui, info.unknown, labels);
    controls::field(ui, labels.text("Presets"), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (index, (label, preset)) in PRESET_LABELS.iter().enumerate() {
            if preset_button(ui, labels, &format!("renamePreset-{index}"), label, draft_template == *preset) {
                draft_template = (*preset).to_string();
            }
        }
    });
    controls::field(ui, labels.text("Start at"), |ui| start_field(ui, labels, &mut draft_start));
    ui.label(
        RichText::new(labels.text(
            "The Tags button lists placeholders for the template, such as {date} or {seq}. Each file is renamed on disk along with its XMP sidecar; a name that is taken gets -1, -2…",
        ))
        .color(t.text_dim),
    );
    preview_slot(ui, &t, labels, info.preview, info.total);
    let more = info.total.saturating_sub(RENAME_PREVIEW_ROWS);
    if more > 0 {
        ui.label(RichText::new(labels.format("… and {more} more", &[("more", more.to_string())])).color(t.text_dim));
    }
    if !measuring(ui) {
        *template = draft_template;
        *start = draft_start;
    }
}

/// Keep the centered dialog the same size when the worker publishes. Give each sampled file one
/// line in both states. Elision and full-name tooltips never change the dialog's size.
fn preview_slot(ui: &mut Ui, t: &Tokens, labels: &Labels, rows: Option<&[RenamePreviewRow]>, total: usize) {
    let count = total.min(RENAME_PREVIEW_ROWS);
    if count == 0 {
        return;
    }
    let icon = 16.0;
    let gap = 2.0;
    let row_height = ui.text_style_height(&egui::TextStyle::Body).max(icon).ceil();
    let width = ui.available_width();
    let height = row_height * count as f32 + gap * (count - 1) as f32;
    let (slot, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let row = |index: usize| egui::Rect::from_min_size(slot.min + vec2(0.0, index as f32 * (row_height + gap)), vec2(width, row_height));
    let child = |ui: &mut Ui, rect| ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    if let Some(rows) = rows {
        let arrow_width = icon.min(width);
        let column_gap = 8.0_f32.min((width - arrow_width) * 0.25);
        let name_width = (width - arrow_width - 2.0 * column_gap).max(0.0);
        let font = egui::TextStyle::Body.resolve(ui.style());
        // Cap the source column at half, but give its unused space to the destinations.
        let from_width = ui
            .fonts_mut(|fonts| {
                rows.iter().take(count).fold(0.0_f32, |max, plan| {
                    max.max(fonts.layout_job(egui::text::LayoutJob::simple_singleline(plan.from.clone(), font.clone(), t.text_dim)).size().x)
                })
            })
            .ceil()
            .min(name_width * 0.5);
        for (index, plan) in rows.iter().take(count).enumerate() {
            let row = row(index);
            let from = egui::Rect::from_min_size(row.min, vec2(from_width, row_height));
            let arrow_at = from.right() + column_gap;
            let arrow = egui::Rect::from_center_size(egui::pos2(arrow_at + arrow_width * 0.5, row.center().y), vec2(arrow_width, arrow_width));
            let to = egui::Rect::from_min_size(egui::pos2(arrow.right() + column_gap, row.top()), vec2(name_width - from_width, row_height));
            preview_name(ui, from, (index, false), &plan.from, &font, t.text_dim);
            crate::icons::paint(ui.painter(), arrow, crate::icons::Icon::ChevronRight, t.text_dim);
            preview_name(ui, to, (index, true), &plan.to, &font, t.text);
        }
    } else {
        let row = row(0);
        let mut pending = child(ui, row);
        if width >= 24.0 {
            crate::progress::spinner(&mut pending, 12.0);
        }
        pending.add(egui::Label::new(egui::RichText::new(labels.text("Checking names…")).color(t.text_dim)).truncate());
    }
}

fn preview_name(ui: &Ui, rect: egui::Rect, key: (usize, bool), name: &str, font: &egui::FontId, color: Color32) {
    let (galley, shortened) = ui.fonts_mut(|fonts| {
        let mut layout = |text| fonts.layout_job(egui::text::LayoutJob::simple_singleline(text, font.clone(), color));
        let full = layout(name.into());
        if full.size().x <= rect.width() {
            return (full, false);
        }
        // Keep roughly twice as much of the end as the start: sequence, collision suffix,
        // and extension are usually there. Test fitted text with the actual proportional font.
        let mut offsets: Vec<_> = name.char_indices().map(|(byte, _)| byte).collect();
        offsets.push(name.len());
        let mut low = 0;
        let mut high = offsets.len().saturating_sub(2);
        let mut fitted = layout("…".into());
        while low < high {
            let keep = low + (high - low).div_ceil(2);
            let prefix = keep / 3;
            let suffix = keep - prefix;
            let candidate = layout(format!("{}…{}", &name[..offsets[prefix]], &name[offsets[offsets.len() - 1 - suffix]..]));
            if candidate.size().x <= rect.width() {
                fitted = candidate;
                low = keep;
            } else {
                high = keep - 1;
            }
        }
        (fitted, true)
    });
    let sense = if shortened { egui::Sense::focusable_noninteractive() } else { egui::Sense::hover() };
    let response = ui.interact(rect, ui.make_persistent_id(("rename-preview-name", key)), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, response.enabled(), name));
    let painter = ui.painter().with_clip_rect(rect);
    if galley.size().x <= rect.width() {
        painter.galley(egui::pos2(rect.left(), rect.center().y - galley.size().y * 0.5), galley, color);
    }
    if shortened {
        if response.has_focus() {
            if response.gained_focus() {
                response.scroll_to_me(None);
            }
            painter.rect_stroke(rect, 2.0, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
            egui::Tooltip::for_widget(&response).show(|ui| ui.add(egui::Label::new(name).wrap()));
        } else {
            response.on_hover_text(name);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonBodyOutcome {
    pub submitted: bool,
    pub plan: PersonRenamePlan,
}

/// The body of the RenamePerson dialog. The plan is recomputed after the field's draft changes so
/// the warning and merge checkbox always describe the name currently shown.
pub fn person_body(
    ui: &mut Ui,
    labels: &Labels,
    field_edges: Option<Edges>,
    to: &mut String,
    merge: &mut bool,
    plan_for: impl Fn(&str) -> PersonRenamePlan,
) -> PersonBodyOutcome {
    let t = Tokens::get(ui.ctx());
    let mut draft = to.clone();
    let submitted = name_field(ui, labels, field_edges, "field:personName", &mut draft, "Name");
    let plan = plan_for(&draft);
    let mut draft_merge = *merge;
    if !plan.needs_merge {
        draft_merge = false;
    }
    if let Some(why) = plan.block {
        ui.label(RichText::new(labels.text(why)).color(t.caution));
    } else {
        ui.label(
            RichText::new(labels.format(
                "Renames {n} face{} across the library. The files are not changed.",
                &[("n", plan.faces.to_string()), ("", plural(plan.faces).into())],
            ))
            .color(t.text_dim),
        );
    }
    if plan.needs_merge {
        ui.label(
            RichText::new(labels.format(
                "“{to}” is already a person. Combining them makes one person; Undo separates them again.",
                &[("to", draft.trim().to_owned())],
            ))
            .color(t.caution),
        );
        controls::check_as(ui, "personMerge", "check:personMerge", labels.text("Combine with the existing person"), &mut draft_merge);
    }
    if !measuring(ui) {
        *to = draft;
        *merge = draft_merge;
    }
    PersonBodyOutcome { submitted, plan }
}

/// The body of the RenameKeyword dialog. Returns whether the name field submitted.
pub fn keyword_body(ui: &mut Ui, labels: &Labels, field_edges: Option<Edges>, to: &mut String, from: &str, count: usize) -> bool {
    let t = Tokens::get(ui.ctx());
    let mut draft = to.clone();
    let submitted = name_field(ui, labels, field_edges, "field:keywordName", &mut draft, "New name");
    ui.label(
        RichText::new(labels.format(
            "Renames “{from}” on {n} photo{} (keywords below it too). Use | for levels, e.g. Travel|Italy. An existing name merges the two.",
            &[("from", from.to_owned()), ("n", count.to_string()), ("", plural(count).into())],
        ))
        .color(t.text_dim),
    );
    if !measuring(ui) {
        *to = draft;
    }
    submitted
}
