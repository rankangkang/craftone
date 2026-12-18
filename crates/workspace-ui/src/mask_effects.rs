//! Mask effect preset surfaces: the Effect menu, New Effect Preset body and Manage Effect Presets body.
//!
//! Views take immutable snapshots from `lightcraft-workspace-api`, draw through the shared
//! workspace controls, and return typed actions. The host adapter runs them.
use craft::ui::buttons::{Button, IconButton};
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, FieldLayout, LabelKind, Props as _, Show as _, ShowContainer as _, SideLabel};
use craft::ui::display::{Divider, Text};
use craft::ui::fonts::FontRef;
use craft::ui::layout_components::Stack;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::popover::{Popover, PopoverOutput};
use craft::ui::primitives::{DocRun, Glyph, IconSpec};
use craft::ui::runtime::focus::{self, FocusTarget, Initial};
use craft::ui::style::DataColor;
use craft::ui::text::TextField as SdkTextField;
use egui::{Align2, Color32, Key, Modifiers, Rect, RichText, Sense, Ui, vec2};
use lightcraft_workspace_api::mask_effects::{
    self as model, EffectEntry, EffectMenuAction, EffectMenuModel, ManageEffectsAction, ManageEffectsModel, SaveEffectModel,
};

use crate::{
    form::measuring,
    icons::{Icon, paint},
    labels::Labels,
    mask_hit::{Fill, Hit},
    one_line,
    registry::{carrying, register_response},
    target::IconGlyph,
    text_field::{self, Ending, TextField, TextFieldResponse},
    theme::Tokens,
    value_menu,
};

/// How wide the New Effect Preset dialog's body is.
pub const SAVE_BODY_WIDTH: f32 = 425.0;
const PICKER_WIDTH: f32 = 28.0;
const SEARCH: &str = "maskEffectSearch";

/// User-facing strings owned by the mask-effect views.
pub const KEYS: &[&str] = &[
    "Effect",
    "Custom",
    "Search effects",
    "No effect presets yet",
    "No effect matches",
    "★ Favorites",
    "Reset Sliders",
    "Save Current Settings as New Preset…",
    "Update “{name}” with Current Settings",
    "Manage Presets…",
    "Import Presets…",
    "Export Presets…",
    "Apply to All Masks",
    "Apply to “{mask}” on Selected Photos",
    "Also the masks of the same name on the other selected photos",
    "Update with Current Settings",
    "Rename…",
    "Duplicate",
    "Remove from Favorites",
    "Add to Favorites",
    "Move to Group",
    "Delete…",
    "None",
    "New Group…",
    "Preset name",
    "Group (optional)",
    "Choose a group",
    "Settings to include",
    "All",
    "Changed Only",
    "Highlighted: sliders this mask changes. Sliders left out stay as they are when the preset is applied.",
    "Include Amount",
    "Include brush size, feather and flow",
    "Mask Curve",
    "Blacks EV",
    "Shadows EV",
    "Midtones EV",
    "Highlights EV",
    "Whites EV",
    "Color",
    "Amount",
    "No change",
    "Temp",
    "Tint",
    "Exposure",
    "Contrast",
    "Highlights",
    "Shadows",
    "Whites",
    "Blacks",
    "Texture",
    "Clarity",
    "Dehaze",
    "Hue",
    "Saturation",
    "Sharpness",
    "Radius (0 = global)",
    "Edge Masking",
    "Luminance NR",
    "Color NR",
    "Noise (combined)",
    "Moiré",
    "Defringe",
    "Lens Blur",
    "{n} preset{}",
    "Ungrouped",
    "Favorite",
    " · kept, not applied: {}",
    "Delete",
    "Cancel",
    "Apply",
    "Update with Mask",
    "Rename",
    "★ Favorite",
    "Move to Group…",
    "New group — Return",
    "Export…",
    "Select a mask to apply or update presets.",
    "Delete {n} effect preset{}? This can't be undone.",
    "Effect: {name}",
];

/// A probe from the group-picker popover. The host can turn this into test provenance
/// without the workspace view depending on the host's test-only JSON representation.
pub struct SavePopoverProbe {
    pub output: PopoverOutput,
    pub binding_after_show: bool,
    pub body_ran: bool,
    pub options: Vec<(String, egui::Response)>,
}

pub struct SaveBodyOutput {
    pub submitted: bool,
    pub popover: Option<SavePopoverProbe>,
}

pub struct ManageBodyOutput {
    pub actions: Vec<ManageEffectsAction>,
    pub field_cancelled: bool,
}

/// The menu's search text and keyboard highlight.
#[derive(Clone, Default)]
struct MenuState {
    search: String,
    highlight: Option<usize>,
    focused: bool,
}

fn state_id() -> egui::Id {
    egui::Id::unique("maskEffectMenuState")
}

fn summary_text(entry: &EffectEntry, text: &Labels) -> String {
    model::format_summary(&entry.summary_parts, |label| text.text(label).to_owned())
}

/// A framework button whose exact widget id is its focus stop and automation id.
fn action(ui: &mut Ui, widget: &str, text: &str, enabled: bool, flat: bool) -> (bool, egui::Response) {
    let enabled = enabled && ui.is_enabled();
    let mut button = Button::new(text.to_owned()).id(egui::Id::unique(widget)).enabled(enabled);
    if flat {
        button = button.variant(craft::theme::Variant::GHOST);
    }
    let shown = button.show(ui);
    let live = !measuring(ui);
    if live {
        register_response(widget, shown.response.rect, &shown.response);
    }
    (enabled && live && shown.clicked(), shown.response)
}

/// A framework popover that `opener` toggles when `clicked`; Escape or a click away closes it.
fn popover(ui: &mut Ui, key: egui::Id, label: &str, opener: &egui::Response, clicked: bool, mut body: impl FnMut(&mut Ui) -> bool) {
    let stamp = key.with("shown-pass");
    let pass = ui.ctx().cumulative_pass_nr();
    let real = !measuring(ui);
    let (kept, previous) = ui.data(|data| (data.get_temp::<bool>(key).unwrap_or(false), data.get_temp::<u64>(stamp)));
    let mut open = kept && previous.is_some_and(|last| last == pass || last.checked_add(1) == Some(pass));
    eprintln!("POPOVER pass={pass} prev={previous:?} kept={kept} open={open} real={real} focused={:?}", ui.ctx().memory(|m| m.focused()));
    if real && clicked {
        open = !open;
    }
    let mut close = false;
    if real {
        Popover::new(label.to_owned(), Bind::bound(&mut open))
            .id_salt(key)
            .opened_by(opener)
            .initial_focus(Initial::Keep)
            .overlay(|mut overlay| {
                overlay.focus = overlay.focus.trap(false);
                overlay.dismiss = overlay.dismiss.focus_left(false);
                overlay
            })
            .show(ui, |ui, _| close |= body(ui));
        if close {
            open = false;
        }
        ui.data_mut(|data| {
            data.insert_temp(key, open);
            data.insert_temp(stamp, pass);
        });
    } else if open {
        ui.data_mut(|data| data.insert_temp(stamp, pass));
    }
}

/// What the menu's ↑ ↓ and Return did this pass: (down, up, Return).
fn menu_keys(field: &TextFieldResponse, ui: &Ui, rows: usize) -> (bool, bool, bool) {
    let returned = field.ending == Some(Ending::Return);
    if measuring(ui) || !(returned || text_field::focused(ui.ctx(), SEARCH)) {
        return (false, false, false);
    }
    ui.input_mut(|input| {
        (
            input.consume_key(Modifiers::NONE, Key::ArrowDown),
            input.consume_key(Modifiers::NONE, Key::ArrowUp),
            (input.consume_key(Modifiers::NONE, Key::Enter) || returned) && rows > 0,
        )
    })
}

fn menu_run(ui: &mut Ui, scope: &str, key: &str, text: &str, enabled: bool, tip: Option<String>) -> bool {
    let enabled = enabled && ui.is_enabled();
    let mut item = MenuItem::new(text.to_owned()).id_salt(("mask-effect-menu-row", scope, key)).enabled(enabled);
    if let Some(tip) = tip {
        item = item.tooltip(tip);
    }
    let shown = item.show(ui);
    if measuring(ui) {
        return false;
    }
    register_response(format!("maskEffectRow:{key}"), shown.response.rect, &shown.response);
    enabled && shown.ran
}

fn group_menu(ui: &mut Ui, model: &EffectMenuModel, names: &[String], text: &Labels, actions: &mut Vec<EffectMenuAction>) {
    let scope = names.join("|");
    for group in &model.move_groups {
        let label = if group.is_empty() { text.text("None").to_owned() } else { group.clone() };
        let key = format!("group:{group}");
        if menu_run(ui, &scope, &key, &label, true, None) {
            actions.push(EffectMenuAction::MoveToGroup { names: names.to_vec(), group: group.clone() });
        }
    }
    Divider::horizontal().show(ui);
    if menu_run(ui, &scope, "New Group…", text.text("New Group…"), true, None) {
        actions.push(EffectMenuAction::NewGroupPrompt { names: names.to_vec() });
    }
}

fn row_menu(ui: &mut Ui, model: &EffectMenuModel, name: &str, fav: bool, text: &Labels, actions: &mut Vec<EffectMenuAction>) {
    let masks = model.mask_count;
    if menu_run(ui, name, "Apply to All Masks", text.text("Apply to All Masks"), masks > 1, None) {
        actions.push(EffectMenuAction::Apply { name: name.to_owned(), target: model::EffectApplyTarget::AllMasks });
    }
    if model.selection_count > 1 {
        let label = text.format("Apply to “{mask}” on Selected Photos", &[("mask", model.active_mask_name.clone())]);
        let tip = text.text("Also the masks of the same name on the other selected photos").to_owned();
        if menu_run(ui, name, "Apply to Selected Photos", &label, true, Some(tip)) {
            actions.push(EffectMenuAction::Apply { name: name.to_owned(), target: model::EffectApplyTarget::SelectedPhotos });
        }
    }
    Divider::horizontal().show(ui);
    if menu_run(ui, name, "Update with Current Settings", text.text("Update with Current Settings"), true, None) {
        actions.push(EffectMenuAction::Update { name: name.to_owned() });
    }
    if menu_run(ui, name, "Rename…", text.text("Rename…"), true, None) {
        actions.push(EffectMenuAction::RenamePrompt { name: name.to_owned() });
    }
    if menu_run(ui, name, "Duplicate", text.text("Duplicate"), true, None) {
        actions.push(EffectMenuAction::Duplicate { name: name.to_owned() });
    }
    let favorite_key = if fav { "Remove from Favorites" } else { "Add to Favorites" };
    if menu_run(ui, name, favorite_key, text.text(favorite_key), true, None) {
        actions.push(EffectMenuAction::SetFavorite { names: vec![name.to_owned()], favorite: !fav });
    }
    Menu::submenu_row_enabled(ui, text.text("Move to Group").to_owned(), ui.is_enabled(), |ui, _| {
        group_menu(ui, model, &[name.to_owned()], text, actions);
    });
    Divider::horizontal().show(ui);
    if menu_run(ui, name, "Delete…", text.text("Delete…"), true, None) {
        actions.push(EffectMenuAction::ConfirmDelete { names: vec![name.to_owned()] });
    }
}

fn current_check(ui: &Ui, rect: Rect, t: &Tokens) {
    ui.painter().text(rect.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, "✓", t.font(12.0), t.accent);
}

fn menu_body(ui: &mut Ui, model: &EffectMenuModel, text: &Labels, state: &mut MenuState) -> (Vec<EffectMenuAction>, bool) {
    let t = Tokens::get(ui.ctx());
    let live = !measuring(ui);
    ui.set_min_width(260.0);
    ui.set_max_width(320.0);
    let before = state.search.clone();
    let field = TextField::singleline(SEARCH, &mut state.search)
        .hint(text.text("Search effects"))
        .width(f32::INFINITY)
        .show(ui, text_field::Options::default());
    if live && !state.focused {
        text_field::focus_id(ui.ctx(), field.response.id);
        state.focused = true;
    }
    if live && state.search != before {
        state.highlight = None;
    }
    let rows = model.menu_rows(&state.search);
    let (down, up, enter) = menu_keys(&field, ui, rows.len());
    let moved = down || up;
    let mut highlight = state.highlight;
    if !rows.is_empty() {
        let last = rows.len() - 1;
        highlight = match (highlight, down, up) {
            (None, true, _) => Some(0),
            (None, _, true) => Some(last),
            (Some(index), true, _) => Some((index + 1).min(last)),
            (Some(index), _, true) => Some(index.saturating_sub(1)),
            (index, _, _) => index.filter(|index| *index <= last),
        };
    }
    let mut chosen: Option<String> = None;
    if live && enter {
        chosen = rows.get(highlight.unwrap_or(0)).map(|row| row.entry.name.clone());
    }
    let mut hovered: Option<String> = None;
    let mut actions = Vec::new();
    if !model.has_effects {
        ui.label(RichText::new(text.text("No effect presets yet")).color(t.text_dim));
    } else if rows.is_empty() {
        ui.label(RichText::new(text.text("No effect matches")).color(t.text_dim));
    }
    egui::ScrollArea::vertical().id_salt("maskEffectList").max_height(420.0).auto_shrink([false, true]).show(ui, |ui| {
        let mut section: Option<&str> = None;
        for (index, row) in rows.iter().enumerate() {
            if section != Some(row.section.as_str()) {
                section = Some(row.section.as_str());
                if !row.section.is_empty() {
                    ui.add_space(4.0);
                    let heading = if row.section == "★ Favorites" { text.text("★ Favorites").to_owned() } else { row.section.clone() };
                    ui.label(RichText::new(heading).font(t.semibold(11.5)).color(t.text_dim));
                }
            }
            let fav = row.entry.favorite;
            let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 22.0));
            if highlight == Some(index) {
                ui.painter().rect_filled(rect, 3.0, t.hover);
            }
            let hit = (live && ui.is_rect_visible(rect))
                .then(|| Hit::new(&row.widget, row.entry.display_name.clone()).fill(Fill::on_hover(t.hover, 3.0)).show_at(ui, rect));
            if model.matching_effect.as_deref() == Some(row.entry.name.as_str()) {
                current_check(ui, rect, &t);
            }
            let room = rect.width() - 22.0 - if fav { 16.0 } else { 0.0 };
            let glyph = one_line(ui.painter(), &row.entry.display_name, t.font(12.5), t.text, room);
            let elided = glyph.elided;
            ui.painter().galley(rect.left_center() + vec2(18.0, -glyph.size().y / 2.0), glyph, t.text);
            if fav {
                paint(ui.painter(), Rect::from_center_size(rect.right_center() - vec2(10.0, 0.0), vec2(11.0, 11.0)), Icon::StarFilled, t.text_dim);
            }
            if live && moved && highlight == Some(index) {
                ui.scroll_to_rect(rect, None);
            }
            let Some(hit) = hit else { continue };
            let hit = if elided { hit.on_hover_text(row.entry.display_name.clone()) } else { hit };
            if hit.hovered() || (highlight == Some(index) && moved) {
                hovered = Some(row.entry.name.clone());
            }
            if hit.clicked() {
                chosen = Some(row.entry.name.clone());
            }
            if live && !carrying(ui.ctx()) {
                Menu::context(row.entry.display_name.clone(), &hit.response)
                    .id_salt(("mask-effect-row-menu", row.widget.as_str()))
                    .show(ui, |ui, _| row_menu(ui, model, &row.entry.name, fav, text, &mut actions));
            }
        }
    });
    if live && let Some(name) = hovered.or_else(|| highlight.and_then(|index| rows.get(index)).map(|row| row.entry.name.clone())) {
        actions.push(EffectMenuAction::HoverPreview { name });
    }
    if let Some(name) = chosen {
        actions.push(EffectMenuAction::Apply { name, target: model::EffectApplyTarget::Mask });
        state.highlight = highlight;
        return (actions, true);
    }
    if live {
        state.highlight = highlight;
    }
    Divider::horizontal().show(ui);
    if action(ui, "maskEffectMenu:reset", text.text("Reset Sliders"), true, true).0 {
        actions.push(EffectMenuAction::ResetSliders);
        return (actions, true);
    }
    if action(ui, "maskEffectMenu:save", text.text("Save Current Settings as New Preset…"), true, true).0 {
        actions.push(EffectMenuAction::OpenSave);
        return (actions, true);
    }
    if let Some(last) = &model.last_applied {
        let label = text.format("Update “{name}” with Current Settings", &[("name", last.clone())]);
        if action(ui, "maskEffectMenu:update", &label, model.matching_effect.as_deref() != Some(last.as_str()), true).0 {
            actions.push(EffectMenuAction::Update { name: last.clone() });
            return (actions, true);
        }
    }
    if action(ui, "maskEffectMenu:manage", text.text("Manage Presets…"), true, true).0 {
        actions.push(EffectMenuAction::OpenManage);
        return (actions, true);
    }
    if action(ui, "maskEffectMenu:import", text.text("Import Presets…"), model.can_import, true).0 {
        actions.push(EffectMenuAction::Import);
        return (actions, true);
    }
    if action(ui, "maskEffectMenu:export", text.text("Export Presets…"), model.has_effects && model.can_export, true).0 {
        actions.push(EffectMenuAction::Export);
        return (actions, true);
    }
    (actions, false)
}

/// The Effect menu above the mask's sliders.
pub fn effect_row(ui: &mut Ui, model: &EffectMenuModel, text: &Labels) -> crate::masking::Emitted<EffectMenuAction> {
    let t = Tokens::get(ui.ctx());
    let mut emitted = crate::masking::Emitted::default();
    egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 22, top: 2, bottom: 4 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(text.text("Effect")).font(t.font(12.0)).color(t.text_label)).selectable(false));
            let current = model.matching_effect.as_deref().map(model::display_name);
            let label = current.clone().unwrap_or_else(|| text.text("Custom").to_owned());
            let shown = value_menu::dropdown(ui, "maskEffect", &label, t.font(12.0), t.text);
            let clicked = shown.clicked() && !measuring(ui);
            popover(ui, egui::Id::unique(("mask-effect-menu", model.photo, model.mask)), text.text("Effect"), &shown.response, clicked, |ui| {
                if clicked {
                    ui.data_mut(|data| data.insert_temp(state_id(), MenuState::default()));
                }
                let mut state: MenuState = ui.data(|data| data.get_temp(state_id())).unwrap_or_default();
                let (actions, close) = menu_body(ui, model, text, &mut state);
                if !measuring(ui) {
                    ui.data_mut(|data| data.insert_temp(state_id(), state));
                }
                emitted.actions.extend(actions);
                close
            });
        });
    });
    if measuring(ui) {
        emitted.actions.clear();
    }
    emitted
}

/// Save owns these two naming leaves; the manager keeps its native focus path.
fn save_naming_field(ui: &mut Ui, widget: &str, value: &mut String, hint: &str, width: f32, autofocus: bool) -> bool {
    let width = width.min(ui.available_width()).max(1.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, ui.spacing().interact_size.y.max(24.0)), Sense::hover());
    let real = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
    let eligible = real && ui.is_enabled() && ui.is_visible() && ui.clip_rect().intersects(rect);
    let shown = SdkTextField::new(hint.to_owned(), Bind::bound(value))
        .id_salt(widget)
        .placeholder(hint.to_owned())
        .enabled(ui.is_enabled())
        .read_only(!ui.is_enabled())
        .limit(None)
        .submits()
        .show_at(ui, rect);
    if real {
        register_response(widget, shown.response.rect, &shown.response);
    }
    if eligible
        && shown.submitted
        && let Some(focused) = focus::focused_rec(ui.ctx()).filter(|record| record.stop.id == shown.response.id)
    {
        ui.memory_mut(|memory| memory.surrender_focus(focused.stop.root));
    }
    if eligible && let Some(focused) = focus::focused_rec(ui.ctx()).filter(|record| record.stop.id == shown.response.id && record.stop.text) {
        ui.memory_mut(|memory| memory.set_focus_surrender(focused.stop.root, egui::SurrenderFocusOn::Never));
    }
    if eligible && autofocus && value.is_empty() && ui.memory(|memory| memory.focused().is_none()) {
        focus::request(ui.ctx(), FocusTarget::Id(shown.response.id));
    }
    eligible && shown.submitted
}

/// Editable draft of the New Effect Preset dialog.
pub struct SaveDraft<'a> {
    pub name: &'a mut String,
    pub group: &'a mut String,
    pub fields: &'a mut Vec<String>,
    pub amount: &'a mut bool,
    pub brush: &'a mut bool,
}

/// The New Effect Preset dialog's body.
pub fn save_body(ui: &mut Ui, model: &SaveEffectModel, draft: SaveDraft<'_>, text: &Labels) -> SaveBodyOutput {
    let SaveDraft { name, group, fields, amount, brush } = draft;
    let live = !measuring(ui);
    let mut name_copy = name.clone();
    let mut group_copy = group.clone();
    let mut fields_copy = fields.clone();
    let mut amount_copy = *amount;
    let mut brush_copy = *brush;
    let (name, group, fields, amount, brush) = if live {
        (name, group, fields, amount, brush)
    } else {
        (&mut name_copy, &mut group_copy, &mut fields_copy, &mut amount_copy, &mut brush_copy)
    };
    let t = Tokens::get(ui.ctx());
    let enter = save_naming_field(ui, "field:effectName", name, text.text("Preset name"), f32::INFINITY, true);

    let key = egui::Id::unique("lightcraft.save-effect.group-popup");
    let stamp = key.with("shown-pass");
    let pass = ui.ctx().cumulative_pass_nr();
    let real = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
    let (kept, previous) = ui.data(|data| (data.get_temp::<bool>(key).unwrap_or(false), data.get_temp::<u64>(stamp)));
    let mut popup = kept && previous.is_some_and(|last| last == pass || last.checked_add(1) == Some(pass));
    let mut picked = None;
    let mut popup_probe_buttons: Vec<(String, egui::Response)> = Vec::new();
    let mut popover_probe = None;
    ui.horizontal(|ui| {
        save_naming_field(
            ui,
            "field:effectGroup",
            group,
            text.text("Group (optional)"),
            ui.available_width() - PICKER_WIDTH - ui.spacing().item_spacing.x,
            false,
        );
        let (rect, _) = ui.allocate_exact_size(vec2(PICKER_WIDTH, ui.spacing().interact_size.y.max(24.0)), Sense::hover());
        let dots = IconGlyph(Icon::Dots);
        let picker = IconButton::new(IconSpec::glyph(&dots))
            .id_salt("button:effectGroupPick")
            .label(text.text("Choose a group").to_owned())
            .tooltip(text.text("Choose a group").to_owned())
            .show_at(ui, rect);
        if real {
            register_response("button:effectGroupPick", picker.response.rect, &picker);
            if picker.clicked() {
                popup = !popup;
            }
        }
        let popup_result = Popover::new(text.text("Choose a group").to_owned(), Bind::bound(&mut popup))
            .id_salt("save-effect-group-choices")
            .opened_by(&picker)
            .initial_focus(Initial::Keep)
            .overlay(|mut overlay| {
                overlay.focus = overlay.focus.trap(false);
                overlay.dismiss = overlay.dismiss.focus_left(false).opener_escape(craft::ui::contract::overlay::OpenerEscape::CloseAndBlur);
                overlay
            })
            .show(ui, |ui, _| {
                for value in &model.groups {
                    let label = if value.is_empty() { text.text("None").to_owned() } else { value.clone() };
                    let option = Button::new(label.clone()).id_salt(("save-effect-group-option", value.as_str())).show(ui);
                    if real {
                        popup_probe_buttons.push((label, option.response.clone()));
                        register_response(format!("popup:{}", if value.is_empty() { "None" } else { value.as_str() }), option.response.rect, &option);
                        if option.clicked() {
                            picked = Some(value);
                        }
                    }
                }
            });
        if real {
            popover_probe = Some(SavePopoverProbe {
                body_ran: popup_result.inner.is_some(),
                output: popup_result.output,
                binding_after_show: popup,
                options: popup_probe_buttons,
            });
        }
    });
    if real {
        if let Some(value) = picked {
            *group = value.clone();
            popup = false;
        }
        ui.data_mut(|data| {
            data.insert_temp(key, popup);
            data.insert_temp(stamp, pass);
        });
    }
    ui.label(RichText::new(text.text("Settings to include")).color(t.text_dim));
    let all_fields = model.all_fields();
    let changed_fields = model.changed_fields();
    Stack::new().id_salt("save-effect-include-block").show(ui, |ui, cx| {
        ui.set_width(SAVE_BODY_WIDTH);
        let real = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
        ui.columns(2, |cols| {
            for (index, item) in model.checklist.iter().enumerate() {
                let mut on = fields.iter().any(|field| field == &item.field);
                let was = on;
                let words = text.text(item.label).to_owned();
                let font = egui::TextStyle::Body.resolve(cols[index % 2].style());
                let face = match &font.family {
                    egui::FontFamily::Proportional => FontRef::proportional(),
                    egui::FontFamily::Monospace => FontRef::monospace(),
                    egui::FontFamily::Name(name) => FontRef::named(name),
                };
                let run = DocRun::new(words.clone(), face, font.size, DataColor::new(if item.changed { t.text } else { t.text_label }));
                let run = if item.changed { run.bold() } else { run };
                let shown = cx.labelled_with(
                    &mut cols[index % 2],
                    ("effectInclude", item.field.as_str()),
                    words.into(),
                    SideLabel::new().layout(FieldLayout::After).kind(LabelKind::Hidden),
                    Checkbox::new(Bind::bound(&mut on)),
                    Text::spans(&[run]),
                );
                if real {
                    register_response(format!("effectInclude:{}", item.field), shown.response.rect, &shown.response);
                    if on != was {
                        fields.retain(|field| field != &item.field);
                        if on {
                            fields.push(item.field.clone());
                        }
                    }
                }
            }
        });
        ui.horizontal(|ui| {
            for (id, words) in [("all", "All"), ("none", "None"), ("changed", "Changed Only")] {
                let shown = Button::new(text.text(words).to_owned()).id_salt(("effectInclude", id)).show(ui);
                if real {
                    register_response(format!("effectInclude:{id}"), shown.response.rect, &shown);
                    if shown.clicked() {
                        *fields = match id {
                            "all" => all_fields.clone(),
                            "none" => Vec::new(),
                            _ => changed_fields.clone(),
                        };
                    }
                }
            }
        });
        ui.label(
            RichText::new(text.text("Highlighted: sliders this mask changes. Sliders left out stay as they are when the preset is applied."))
                .color(t.text_dim)
                .size(11.0),
        );
        let shown = Checkbox::new(Bind::bound(&mut *amount)).label(text.text("Include Amount").to_owned()).id_salt("check:effectAmount").show(ui);
        if real {
            register_response("check:effectAmount", shown.response.rect, &shown.response);
        }
        let shown = Checkbox::new(Bind::bound(&mut *brush))
            .label(text.text("Include brush size, feather and flow").to_owned())
            .id_salt("check:effectBrush")
            .show(ui);
        if real {
            register_response("check:effectBrush", shown.response.rect, &shown.response);
        }
    });
    SaveBodyOutput { submitted: enter, popover: popover_probe }
}

fn favorite_star_icon(favorite: bool, lit: Color32, quiet: Color32) -> FavoriteStar {
    FavoriteStar { favorite, lit, quiet }
}

#[derive(craft::ui::contract::MemoProps)]
struct FavoriteStar {
    favorite: bool,
    lit: Color32,
    quiet: Color32,
}

impl Glyph for FavoriteStar {
    fn paint(&self, painter: &egui::Painter, _: &craft::ui::style::UiTokens, rect: Rect, _: Color32, _: bool) {
        let side = 12.0;
        let star = Rect::from_center_size(rect.center(), vec2(side, side));
        paint(painter, star, if self.favorite { Icon::StarFilled } else { Icon::Star }, if self.favorite { self.lit } else { self.quiet });
    }
}

/// Editable search, selection and inline edits of the Manage Effect Presets window.
pub struct ManageDraft<'a> {
    pub search: &'a mut String,
    pub selected: &'a mut Vec<String>,
    pub rename: &'a mut Option<(String, String)>,
    pub confirm_delete: &'a mut bool,
    pub new_group: &'a mut String,
}

/// The Manage Effect Presets window's body.
pub fn manage_body(ui: &mut Ui, model: &ManageEffectsModel, draft: ManageDraft<'_>, text: &Labels) -> ManageBodyOutput {
    let ManageDraft { search, selected, rename, confirm_delete, new_group } = draft;
    let live = !measuring(ui);
    let mut search_copy = search.clone();
    let mut selected_copy = selected.clone();
    let mut rename_copy = rename.clone();
    let mut confirm_copy = *confirm_delete;
    let mut group_copy = new_group.clone();
    let (search, selected, rename, confirm_delete, new_group) = if live {
        (search, selected, rename, confirm_delete, new_group)
    } else {
        (&mut search_copy, &mut selected_copy, &mut rename_copy, &mut confirm_copy, &mut group_copy)
    };
    let t = Tokens::get(ui.ctx());
    let mut actions = Vec::new();
    let mut field_cancelled = false;
    ui.set_min_width(500.0);
    selected.retain(|name| model.contains(name));
    ui.horizontal(|ui| {
        let field = TextField::singleline("field:effectSearch", search)
            .hint(text.text("Search effects"))
            .width(ui.available_width() - 120.0)
            .show(ui, text_field::Options::default());
        if field.cancelled() {
            field_cancelled = true;
        }
        let n = model.total;
        let plural = if n == 1 { "" } else { "s" };
        let caption = text.format("{n} preset{}", &[("", plural.to_owned()), ("n", n.to_string())]);
        ui.label(RichText::new(caption).color(t.text_dim));
    });
    let q = search.trim().to_lowercase();
    let mut commit_rename: Option<(String, String)> = None;
    egui::ScrollArea::vertical().id_salt("manageEffects").max_height(380.0).auto_shrink([false, true]).show(ui, |ui| {
        for group in &model.groups {
            let list: Vec<&EffectEntry> = group
                .entries
                .iter()
                .filter(|entry| q.is_empty() || entry.name.to_lowercase().contains(&q) || entry.group.to_lowercase().contains(&q))
                .collect();
            if list.is_empty() {
                continue;
            }
            ui.add_space(4.0);
            let heading = if group.name.is_empty() { text.text("Ungrouped").to_owned() } else { group.name.clone() };
            let caption = format!("{heading}  ({})", list.len());
            let galley = ui.painter().layout_no_wrap(caption.clone(), t.semibold(12.0), t.text_label);
            let (_, heading_rect) = ui.allocate_space(galley.size());
            let hit = live.then(|| Hit::new(&format!("effectGroup:{}", group.name), caption.clone()).show_at(ui, heading_rect));
            ui.painter().galley(heading_rect.min, galley, t.text_label);
            if let Some(hit) = hit
                && hit.clicked()
            {
                let names: Vec<String> = list.iter().map(|entry| entry.name.clone()).collect();
                *selected = names.clone();
                actions.push(ManageEffectsAction::Select { names });
            }
            for entry in list {
                let is_selected = selected.contains(&entry.name);
                ui.horizontal(|ui| {
                    let side = ui.spacing().interact_size.y;
                    let (id, rect) = ui.allocate_space(vec2(side, side));
                    if live {
                        let star = favorite_star_icon(entry.favorite, t.star, t.icon);
                        let favorite_name = text.text("Favorite");
                        let shown = IconButton::new(IconSpec::glyph(&star))
                            .id(id)
                            .label(favorite_name.to_owned())
                            .tooltip(favorite_name.to_owned())
                            .selected(entry.favorite)
                            .show_at(ui, rect);
                        if ui.is_rect_visible(rect) {
                            register_response(format!("effectStar:{}", entry.name), rect, &shown);
                        }
                        if ui.is_enabled() && shown.clicked() {
                            actions.push(ManageEffectsAction::SetFavorite { names: vec![entry.name.clone()], favorite: !entry.favorite });
                        }
                    }
                    if let Some((old, value)) = rename.as_mut().filter(|(old, _)| *old == entry.name) {
                        let shown = TextField::singleline("field:effectRename", value)
                            .width(220.0)
                            .select_on_focus(true)
                            .show(ui, text_field::Options::default());
                        if live && !shown.editing && shown.ending.is_none() {
                            text_field::focus_id(ui.ctx(), shown.response.id);
                        }
                        if shown.cancelled() {
                            *rename = None;
                        } else if shown.committed() {
                            commit_rename = Some((old.clone(), value.trim().to_owned()));
                        }
                        return;
                    }
                    let (_, rect) = ui.allocate_space(vec2(240.0, 22.0));
                    let plate = if is_selected { Fill::new(t.tool_active, t.tool_active, 3.0) } else { Fill::on_hover(t.hover, 3.0) };
                    let row = (live && ui.is_rect_visible(rect)).then(|| {
                        Hit::new(&format!("effectRow:{}", entry.name), entry.display_name.clone()).fill(plate).selected(is_selected).show_at(ui, rect)
                    });
                    let glyph = one_line(ui.painter(), &entry.display_name, t.font(12.5), t.text, rect.width() - 8.0);
                    let elided = glyph.elided;
                    ui.painter().galley(rect.left_center() + vec2(4.0, -glyph.size().y / 2.0), glyph, t.text);
                    let row = match row {
                        Some(row) if elided => Some(row.on_hover_text(entry.display_name.clone())),
                        other => other,
                    };
                    if let Some(row) = row {
                        if row.clicked() {
                            let add = ui.input(|input| input.modifiers.command || input.modifiers.shift);
                            if add {
                                if is_selected {
                                    selected.retain(|name| name != &entry.name);
                                } else {
                                    selected.push(entry.name.clone());
                                }
                            } else {
                                *selected = vec![entry.name.clone()];
                            }
                            actions.push(ManageEffectsAction::Select { names: selected.clone() });
                        }
                        if row.double_clicked() {
                            *rename = Some((entry.name.clone(), entry.name.clone()));
                        }
                    }
                    let mut info = summary_text(entry, text);
                    if !entry.extra_unmapped.is_empty() {
                        info += &text.format(" · kept, not applied: {}", &[("", entry.extra_unmapped.join(", "))]);
                    }
                    ui.add(egui::Label::new(RichText::new(info).color(t.text_dim).size(11.0)).truncate());
                });
            }
        }
    });
    if let Some((old, to)) = commit_rename {
        *rename = None;
        if !to.is_empty() && to != old {
            actions.push(ManageEffectsAction::Rename { name: old, to });
        }
    }
    Divider::horizontal().show(ui);
    let n = selected.len();
    let one = if n == 1 { selected.first().cloned() } else { None };
    let has_mask = model.has_active_mask();
    if *confirm_delete && n > 0 {
        let plural = if n == 1 { "" } else { "s" };
        let caption = text.format("Delete {n} effect preset{}? This can't be undone.", &[("", plural.to_owned()), ("n", n.to_string())]);
        ui.label(RichText::new(caption).color(t.text));
        ui.horizontal(|ui| {
            if action(ui, "button:effectDeleteConfirm", text.text("Delete"), true, false).0 {
                actions.push(ManageEffectsAction::ConfirmDelete { names: selected.clone() });
                selected.clear();
                *confirm_delete = false;
            }
            if action(ui, "button:effectDeleteCancel", text.text("Cancel"), true, false).0 {
                *confirm_delete = false;
            }
        });
        return ManageBodyOutput { actions, field_cancelled };
    }
    ui.horizontal_wrapped(|ui| {
        let button = |ui: &mut Ui, id: &str, label: &str, enabled: bool| action(ui, &format!("button:effect{id}"), label, enabled, false).0;
        if button(ui, "Apply", text.text("Apply"), one.is_some() && has_mask)
            && let (Some(name), Some(mask)) = (&one, model.active_mask)
        {
            actions.push(ManageEffectsAction::Apply { name: name.clone(), mask });
        }
        if button(ui, "Update", text.text("Update with Mask"), one.is_some() && has_mask)
            && let (Some(name), Some(mask)) = (&one, model.active_mask)
        {
            actions.push(ManageEffectsAction::Update { name: name.clone(), mask });
        }
        if button(ui, "Rename", text.text("Rename"), one.is_some())
            && let Some(name) = &one
        {
            *rename = Some((name.clone(), name.clone()));
        }
        if button(ui, "Duplicate", text.text("Duplicate"), one.is_some())
            && let Some(name) = &one
        {
            actions.push(ManageEffectsAction::Duplicate { name: name.clone() });
        }
        if button(ui, "Favorite", text.text("★ Favorite"), n > 0) {
            actions.push(ManageEffectsAction::SetFavorite { names: selected.clone(), favorite: !model.all_favorites(selected) });
        }
        let (clicked, response) = action(ui, "button:effectGroup", text.text("Move to Group…"), n > 0, false);
        popover(ui, egui::Id::unique("mask-effect-move-to-group"), text.text("Move to Group…"), &response, clicked, |ui| {
            let names = selected.clone();
            let mut close = false;
            for group in &model.group_names {
                let label = if group.is_empty() { text.text("None").to_owned() } else { group.clone() };
                if action(ui, &format!("popup:effectGroup:{label}"), &label, true, true).0 {
                    actions.push(ManageEffectsAction::MoveToGroup { names: names.clone(), group: group.clone() });
                    close = true;
                }
            }
            Divider::horizontal().show(ui);
            let shown = TextField::singleline("field:effectNewGroup", new_group)
                .hint(text.text("New group — Return"))
                .width(180.0)
                .show(ui, text_field::Options::default());
            if shown.ending == Some(Ending::Return) && !new_group.trim().is_empty() {
                actions.push(ManageEffectsAction::NewGroup { names, group: new_group.trim().to_owned() });
                new_group.clear();
                close = true;
            }
            close
        });
        if button(ui, "Export", text.text("Export…"), n > 0 && model.export_enabled) {
            actions.push(ManageEffectsAction::Export { names: selected.clone() });
        }
        if button(ui, "Delete", text.text("Delete…"), n > 0) {
            *confirm_delete = true;
        }
    });
    if !has_mask {
        ui.label(RichText::new(text.text("Select a mask to apply or update presets.")).color(t.text_dim).size(11.0));
    }
    ManageBodyOutput { actions, field_cancelled }
}
