//! Settings › Slideshow › Overlays: identity plate, rating stars, text overlays and watermark.

use egui::{RichText, Sense, Ui, vec2};
use lightcraft_workspace_api::settings::{
    Anchor, MAX_TEXTS, OFFSET_MAX, OVERLAY_SHADOW_MAX, OverlayAction, OverlayEdit, OverlayHost, OverlaySettings, PLATE_SIZE_MAX, Placement,
    PlateField, RelativeTo, STAR_SIZE_MAX, StarsField, TEXT_SIZE_MAX, TextChange, TextOverlay, WatermarkField,
};

use crate::labels::Labels;
use crate::registry;
use crate::text_field;
use crate::theme::Tokens;

use super::PageChrome;
use super::controls::{self, check, choices, heading, hint, row};

pub const KEYS: &[&str] = &[
    "Overlays",
    "Identity plate",
    "Style",
    "Text",
    "Image",
    "Choose…",
    "logo.png",
    "Your name or studio",
    "Colour",
    "Size",
    "Opacity",
    "Position",
    "Anchored to",
    "Slide",
    "Photo",
    "Offset X",
    "Offset Y",
    "Render behind image",
    "Rating stars",
    "Text overlays",
    "Remove",
    "Add text overlay",
    "{title} · {exposure}",
    "Shadow",
    "Offset",
    "Radius",
    "Angle",
    "Tokens: {file}, {name}, {title}, {caption}, {date}, {exposure}, {iso}, {focal}, {camera}, {lens}, {rating}, {creator}, {copyright}. Other text shows as typed.",
    "Watermark",
    "© Your Name",
    "Use export watermark",
    "The export watermark, drawn on the photo and sized relative to it.",
];

#[derive(Clone, Copy)]
struct Range {
    lo: f64,
    hi: f64,
    percent: bool,
}

#[derive(Clone, Copy)]
enum PlacementTarget {
    Plate,
    Stars,
}

#[derive(Clone, Copy)]
enum PlacementChange {
    Anchor(Anchor),
    RelativeTo(RelativeTo),
    OffsetX(f64),
    OffsetY(f64),
}

fn placement_edit(target: PlacementTarget, change: PlacementChange) -> OverlayEdit {
    match (target, change) {
        (PlacementTarget::Plate, PlacementChange::Anchor(anchor)) => OverlayEdit::Plate(PlateField::Anchor(anchor)),
        (PlacementTarget::Plate, PlacementChange::RelativeTo(relative)) => OverlayEdit::Plate(PlateField::RelativeTo(relative)),
        (PlacementTarget::Plate, PlacementChange::OffsetX(value)) => OverlayEdit::Plate(PlateField::OffsetX(value)),
        (PlacementTarget::Plate, PlacementChange::OffsetY(value)) => OverlayEdit::Plate(PlateField::OffsetY(value)),
        (PlacementTarget::Stars, PlacementChange::Anchor(anchor)) => OverlayEdit::Stars(StarsField::Anchor(anchor)),
        (PlacementTarget::Stars, PlacementChange::RelativeTo(relative)) => OverlayEdit::Stars(StarsField::RelativeTo(relative)),
        (PlacementTarget::Stars, PlacementChange::OffsetX(value)) => OverlayEdit::Stars(StarsField::OffsetX(value)),
        (PlacementTarget::Stars, PlacementChange::OffsetY(value)) => OverlayEdit::Stars(StarsField::OffsetY(value)),
    }
}

fn wall_colour(ui: &mut Ui, labels: &Labels, id: &str, label: &str, value: [u8; 3]) -> Option<[u8; 3]> {
    let channels = ["Red", "Green", "Blue"].map(|key| labels.text(key));
    controls::colour(ui, controls::owner(id), id, labels.text(label), channels, labels.text("Hex"), value)
}

struct SliderSpec<'a> {
    id: &'a str,
    label: &'a str,
    value: f64,
    range: Range,
}

fn slider(ui: &mut Ui, labels: &Labels, spec: SliderSpec<'_>, change: impl Fn(f64) -> OverlayEdit, actions: &mut Vec<OverlayAction>) {
    let SliderSpec { id, label, value, range } = spec;
    let k = if range.percent { 100.0 } else { 1.0 };
    let suffix = if range.percent { "%" } else { "°" };
    let shape = controls::Shape { label: labels.text(label), lo: range.lo * k, hi: range.hi * k, unit: suffix, step: 0.1, log: false };
    for step in controls::slider(ui, controls::owner(id), id, &shape, value * k) {
        match step {
            controls::Step::Begin(_) | controls::Step::End => {}
            controls::Step::Preview(v) => actions.push(OverlayAction::Preview(change(v / k))),
            controls::Step::Save(v) => actions.push(OverlayAction::Commit(change(v / k))),
        }
    }
}

fn toggle(
    ui: &mut Ui,
    labels: &Labels,
    id: &str,
    value: bool,
    label: &str,
    change: impl Fn(bool) -> OverlayEdit,
    actions: &mut Vec<OverlayAction>,
) -> bool {
    let mut on = value;
    if check(ui, &format!("settings.{id}"), &mut on, labels.text(label)) {
        actions.push(OverlayAction::Commit(change(on)));
    }
    on
}

struct FieldSpec<'a> {
    id: &'a str,
    value: &'a str,
    hint_text: &'a str,
}

fn text_field(
    ui: &mut Ui,
    labels: &Labels,
    chrome: PageChrome,
    spec: FieldSpec<'_>,
    change: impl Fn(String) -> OverlayEdit,
    actions: &mut Vec<OverlayAction>,
) {
    let FieldSpec { id, value, hint_text } = spec;
    let mem = egui::Id::unique(("slideshow-overlay-field", id.to_owned()));
    let mut draft: String = ui.data(|data| data.get_temp(mem)).unwrap_or_else(|| value.to_owned());
    let widget = format!("field:{id}");
    let shown = text_field::TextField::singleline(&widget, &mut draft)
        .hint(labels.text(hint_text))
        .width(ui.available_width().clamp(80.0, 260.0))
        .show(ui, controls::opts(ui, labels, chrome));
    if controls::live(ui) {
        if shown.editing {
            ui.data_mut(|data| data.insert_temp(mem, draft.clone()));
        } else {
            ui.data_mut(|data| data.remove::<String>(mem));
        }
        if ui.is_enabled() && shown.committed() && draft != value {
            actions.push(OverlayAction::Commit(change(draft)));
        }
    }
}

fn anchor_grid(ui: &mut Ui, labels: &Labels, id: &str, value: &mut Anchor) -> bool {
    const GLYPHS: [&str; 9] = ["↖", "↑", "↗", "←", "•", "→", "↙", "↓", "↘"];
    let mut changed = false;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
        for r in 0..3 {
            ui.horizontal(|ui| {
                for c in 0..3 {
                    let i = r * 3 + c;
                    let (Some(anchor), Some(glyph)) = (Anchor::ALL.get(i), GLYPHS.get(i)) else { continue };
                    if crate::text_button::show(ui, &format!("{id}-{i}"), glyph, *value == *anchor).clicked() && *value != *anchor {
                        *value = *anchor;
                        changed = true;
                    }
                }
            });
        }
    });
    let _ = labels;
    changed
}

struct PlacementSpec<'a> {
    id: &'a str,
    photo_too: bool,
    target: PlacementTarget,
}

fn placement(
    ui: &mut Ui,
    t: &Tokens,
    labels: &Labels,
    chrome: PageChrome,
    spec: &PlacementSpec<'_>,
    p: &Placement,
    actions: &mut Vec<OverlayAction>,
) {
    let id = spec.id;
    let target = spec.target;
    row(ui, t, labels.text("Position"), |ui| {
        let mut anchor = p.anchor;
        if anchor_grid(ui, labels, &format!("{id}Anchor"), &mut anchor) {
            actions.push(OverlayAction::Commit(placement_edit(target, PlacementChange::Anchor(anchor))));
        }
    });
    if spec.photo_too {
        row(ui, t, labels.text("Anchored to"), |ui| {
            let mut relative = p.relative_to;
            let options = [(RelativeTo::Slide, labels.text("Slide")), (RelativeTo::Photo, labels.text("Photo"))];
            if choices(ui, &format!("{id}RelativeTo"), &options, &mut relative, chrome.workspace) {
                actions.push(OverlayAction::Commit(placement_edit(target, PlacementChange::RelativeTo(relative))));
            }
        });
    }
    row(ui, t, labels.text("Offset X"), |ui| {
        slider(
            ui,
            labels,
            SliderSpec {
                id: &format!("{id}OffsetX"),
                label: "Offset X",
                value: p.offset_x,
                range: Range { lo: -OFFSET_MAX / 2.0, hi: OFFSET_MAX / 2.0, percent: true },
            },
            |value| placement_edit(target, PlacementChange::OffsetX(value)),
            actions,
        );
    });
    row(ui, t, labels.text("Offset Y"), |ui| {
        slider(
            ui,
            labels,
            SliderSpec {
                id: &format!("{id}OffsetY"),
                label: "Offset Y",
                value: p.offset_y,
                range: Range { lo: -OFFSET_MAX / 2.0, hi: OFFSET_MAX / 2.0, percent: true },
            },
            |value| placement_edit(target, PlacementChange::OffsetY(value)),
            actions,
        );
    });
}

fn real_pass(ui: &Ui) -> bool {
    controls::live(ui)
}

fn text_row_button(ui: &mut Ui, owner: egui::Id, name: &str, label: &str, selected: Option<bool>, enabled: bool) -> bool {
    use craft::ui::buttons::{Button, ToggleButton};
    use craft::ui::contract::{Bind, Props as _, Show as _};
    let real = real_pass(ui);
    let (response, clicked) = if let Some(selected) = selected {
        let out = ToggleButton::new(label.to_owned(), Bind::given(selected)).id(owner).enabled(enabled).show(ui);
        let clicked = out.events.committed().is_some();
        (out.edit.response, clicked)
    } else {
        let out = Button::new(label.to_owned()).id(owner).enabled(enabled).show(ui);
        let clicked = out.clicked();
        (out.response, clicked)
    };
    if real {
        registry::register_response(format!("button:{name}"), response.rect, &response);
    }
    real && ui.is_enabled() && enabled && clicked
}

#[derive(Clone)]
struct TextRow {
    owner: egui::Id,
    name: String,
    index: usize,
    total: usize,
}

impl TextRow {
    fn id(&self, suffix: &str) -> String {
        format!("{}{suffix}", self.name)
    }
}

fn text_row_field(ui: &mut Ui, labels: &Labels, row: &TextRow, value: &str, actions: &mut Vec<OverlayAction>) {
    use craft::ui::contract::{Bind, Props as _, Show as _};
    let TextRow { owner, name, index, total } = row;
    let real = real_pass(ui);
    let committed = {
        let draft_key = owner.with("sdk-draft");
        let mut draft: String = ui.data(|data| data.get_temp(draft_key)).unwrap_or_else(|| value.to_owned());
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(80.0, 260.0), 24.0), Sense::hover());
        let out = craft::ui::text::TextField::new(labels.text("Text").to_owned(), Bind::bound(&mut draft))
            .id(owner.with("text"))
            .placeholder(labels.text("{title} · {exposure}").to_owned())
            .limit(None)
            .submits()
            .show_at(ui, rect);
        if real {
            registry::register_response(format!("field:{name}"), out.response.rect, &out.response);
            if out.escaped {
                registry::take_escape(ui.ctx());
            }
            if out.events.ended().is_some() || !ui.is_enabled() {
                ui.data_mut(|data| data.remove::<String>(draft_key));
            } else {
                ui.data_mut(|data| data.insert_temp(draft_key, draft));
            }
        }
        out.events.committed().cloned()
    };
    if real
        && ui.is_enabled()
        && let Some(after) = committed.filter(|after| after != value)
    {
        actions.push(OverlayAction::Commit(OverlayEdit::Text { index: *index, total: *total, change: TextChange::Text(after) }));
    }
}

struct RowSlider<'a> {
    suffix: &'a str,
    label: &'a str,
    value: f64,
    range: Range,
    change: fn(f64) -> TextChange,
}

fn text_row_slider(ui: &mut Ui, labels: &Labels, row: &TextRow, spec: RowSlider<'_>, actions: &mut Vec<OverlayAction>) {
    let RowSlider { suffix: id_suffix, label, value, range, change } = spec;
    let k = if range.percent { 100.0 } else { 1.0 };
    let suffix = if range.percent { "%" } else { "°" };
    let shape = controls::Shape { label: labels.text(label), lo: range.lo * k, hi: range.hi * k, unit: suffix, step: 0.1, log: false };
    for step in controls::slider(ui, row.owner, &row.id(id_suffix), &shape, value * k) {
        match step {
            controls::Step::Begin(_) | controls::Step::End => {}
            controls::Step::Preview(v) => {
                actions.push(OverlayAction::Preview(OverlayEdit::Text { index: row.index, total: row.total, change: change(v / k) }))
            }
            controls::Step::Save(v) => {
                actions.push(OverlayAction::Commit(OverlayEdit::Text { index: row.index, total: row.total, change: change(v / k) }))
            }
        }
    }
}

fn text_row_placement(ui: &mut Ui, t: &Tokens, labels: &Labels, text_row: &TextRow, p: &Placement, actions: &mut Vec<OverlayAction>) {
    row(ui, t, labels.text("Position"), |ui| {
        ui.vertical(|ui| {
            for r in 0..3 {
                ui.horizontal(|ui| {
                    for col in 0..3 {
                        let i = r * 3 + col;
                        let (Some(anchor), Some(glyph)) = (Anchor::ALL.get(i), ["↖", "↑", "↗", "←", "•", "→", "↙", "↓", "↘"].get(i))
                        else {
                            continue;
                        };
                        if text_row_button(
                            ui,
                            text_row.owner.with(("anchor", i)),
                            &format!("{}Anchor-{i}", text_row.name),
                            glyph,
                            Some(p.anchor == *anchor),
                            true,
                        ) && p.anchor != *anchor
                        {
                            actions.push(OverlayAction::Commit(OverlayEdit::Text {
                                index: text_row.index,
                                total: text_row.total,
                                change: TextChange::Anchor(*anchor),
                            }));
                        }
                    }
                });
            }
        });
    });
    row(ui, t, labels.text("Anchored to"), |ui| {
        for (i, (value, label)) in [(RelativeTo::Slide, "Slide"), (RelativeTo::Photo, "Photo")].into_iter().enumerate() {
            if text_row_button(
                ui,
                text_row.owner.with(("relative", i)),
                &format!("{}RelativeTo-{i}", text_row.name),
                labels.text(label),
                Some(p.relative_to == value),
                true,
            ) && p.relative_to != value
            {
                actions.push(OverlayAction::Commit(OverlayEdit::Text {
                    index: text_row.index,
                    total: text_row.total,
                    change: TextChange::RelativeTo(value),
                }));
            }
        }
    });
    for (label, value, change) in [
        ("Offset X", p.offset_x, TextChange::OffsetX as fn(f64) -> TextChange),
        ("Offset Y", p.offset_y, TextChange::OffsetY as fn(f64) -> TextChange),
    ] {
        row(ui, t, labels.text(label), |ui| {
            let suffix = label.trim_start_matches("Offset ").trim();
            text_row_slider(
                ui,
                labels,
                text_row,
                RowSlider {
                    suffix: &format!("Offset{suffix}"),
                    label,
                    value,
                    range: Range { lo: -OFFSET_MAX / 2.0, hi: OFFSET_MAX / 2.0, percent: true },
                    change,
                },
                actions,
            );
        });
    }
}

fn text_row_shadow(ui: &mut Ui, labels: &Labels, row: &TextRow, value: bool, actions: &mut Vec<OverlayAction>) -> bool {
    use craft::ui::contract::{Bind, Props as _, Show as _};
    let real = real_pass(ui);
    let (response, next) = {
        let out = craft::ui::choice::Checkbox::new(Bind::given(value)).id(row.owner.with("shadow")).label(labels.text("Shadow").to_owned()).show(ui);
        let next = out.events.committed().copied();
        (out.response, next)
    };
    if real {
        registry::register_response(format!("check:settings.{}Shadow", row.name), response.rect, &response);
        if ui.is_enabled()
            && let Some(on) = next.filter(|on| *on != value)
        {
            actions.push(OverlayAction::Commit(OverlayEdit::Text { index: row.index, total: row.total, change: TextChange::Shadow(on) }));
            return on;
        }
    }
    value
}

#[derive(Clone, Default)]
struct TextRows {
    generation: u64,
    next: u64,
    ids: Vec<egui::Id>,
    observed: Vec<TextOverlay>,
}

impl TextRows {
    fn append(&mut self) {
        self.next = self.next.saturating_add(1);
        self.ids.push(egui::Id::unique("slideshow-text-editor").with((self.generation, self.next)));
    }

    fn prepare(&mut self, generation: u64, texts: &[TextOverlay]) {
        if self.generation != generation || self.observed != texts {
            self.generation = generation;
            self.ids.clear();
            for _ in texts {
                self.append();
            }
            self.observed = texts.to_vec();
        }
    }
}

fn rows_key(ctx: &egui::Context) -> egui::Id {
    egui::Id::unique("slideshow-text-rows").with(ctx.viewport_id())
}

/// Sync the row identities to an authoritative overlay list after the host applies committed edits.
pub fn sync_text_rows(ctx: &egui::Context, generation: u64, texts: &[TextOverlay]) {
    let key = rows_key(ctx);
    let Some(mut rows) = ctx.data(|data| data.get_temp::<TextRows>(key)) else { return };
    if rows.generation == generation && rows.ids.len() == texts.len() {
        rows.observed = texts.to_vec();
        ctx.data_mut(|data| data.insert_temp(key, rows));
    }
}

fn text_overlays_impl(
    ui: &mut Ui,
    t: &Tokens,
    labels: &Labels,
    _chrome: PageChrome,
    state: &mut OverlaySettings,
    generation: u64,
) -> (Vec<OverlayAction>, bool) {
    let real = real_pass(ui);
    let key = rows_key(ui.ctx());
    let mut rows = ui.data(|data| data.get_temp::<TextRows>(key)).unwrap_or_default();
    rows.prepare(generation, &state.texts);
    let mut actions = Vec::new();
    ui.add_space(6.0);
    ui.label(RichText::new(labels.text("Text overlays")).font(t.semibold(11.5)).color(t.text));
    let texts = state.texts.clone();
    let total = texts.len();
    for (i, overlay) in texts.iter().enumerate() {
        let Some(owner) = rows.ids.get(i).copied() else { continue };
        let text_row = TextRow { owner, name: format!("slideshowText{i}"), index: i, total };
        let mut remove = false;
        ui.push_id(owner, |ui| {
            ui.add_space(2.0);
            row(ui, t, &format!("{} {}", labels.text("Text"), i + 1), |ui| {
                text_row_field(ui, labels, &text_row, &overlay.text, &mut actions);
                remove = text_row_button(ui, owner.with("remove"), &format!("{}Remove", text_row.name), labels.text("Remove"), None, true);
            });
            let _ = &overlay;
        });
        if remove {
            actions.push(OverlayAction::Commit(OverlayEdit::RemoveText(i)));
            if i < state.texts.len() {
                state.texts.remove(i);
            }
            if i < rows.ids.len() {
                rows.ids.remove(i);
            }
            if i < rows.observed.len() {
                rows.observed.remove(i);
            }
            ui.data_mut(|data| data.insert_temp(key, rows));
            return (actions, true);
        }
        ui.push_id(owner, |ui| {
            row(ui, t, labels.text("Size"), |ui| {
                text_row_slider(
                    ui,
                    labels,
                    &text_row,
                    RowSlider {
                        suffix: "Size",
                        label: "Size",
                        value: overlay.size,
                        range: Range { lo: 0.01, hi: TEXT_SIZE_MAX / 2.0, percent: true },
                        change: TextChange::Size,
                    },
                    &mut actions,
                );
            });
            row(ui, t, labels.text("Colour"), |ui| {
                let channels = ["Red", "Green", "Blue"].map(|key| labels.text(key));
                if let Some(color) = controls::colour(
                    ui,
                    owner.with("colour"),
                    &text_row.id("Color"),
                    labels.text("Colour"),
                    channels,
                    labels.text("Hex"),
                    overlay.color,
                ) {
                    actions.push(OverlayAction::Commit(OverlayEdit::Text { index: i, total, change: TextChange::Color(color) }));
                }
            });
            row(ui, t, labels.text("Opacity"), |ui| {
                text_row_slider(
                    ui,
                    labels,
                    &text_row,
                    RowSlider {
                        suffix: "Opacity",
                        label: "Opacity",
                        value: overlay.opacity,
                        range: Range { lo: 0.0, hi: 1.0, percent: true },
                        change: TextChange::Opacity,
                    },
                    &mut actions,
                );
            });
            text_row_placement(ui, t, labels, &text_row, &overlay.place, &mut actions);
            let shadow = overlay.shadow;
            if text_row_shadow(ui, labels, &text_row, shadow.on, &mut actions) {
                for (label, value, lo, hi, percent, suffix, change) in [
                    ("Opacity", shadow.opacity, 0.0, 1.0, true, "ShadowOpacity", TextChange::ShadowOpacity as fn(f64) -> TextChange),
                    ("Offset", shadow.offset, 0.0, OVERLAY_SHADOW_MAX, true, "ShadowOffset", TextChange::ShadowOffset),
                    ("Radius", shadow.radius, 0.0, OVERLAY_SHADOW_MAX, true, "ShadowRadius", TextChange::ShadowRadius),
                    ("Angle", shadow.angle, -180.0, 180.0, false, "ShadowAngle", TextChange::ShadowAngle),
                ] {
                    row(ui, t, labels.text(label), |ui| {
                        text_row_slider(
                            ui,
                            labels,
                            &text_row,
                            RowSlider { suffix, label, value, range: Range { lo, hi, percent }, change },
                            &mut actions,
                        );
                    });
                }
            }
        });
    }
    if state.texts.len() < MAX_TEXTS
        && text_row_button(ui, key.with((rows.generation, "add")), "slideshowAddText", labels.text("Add text overlay"), None, true)
    {
        actions.push(OverlayAction::Commit(OverlayEdit::AddText));
        state.texts.push(TextOverlay::default());
        rows.ids.push(egui::Id::unique("slideshow-text-editor").with((rows.generation, rows.next.saturating_add(1))));
        rows.next = rows.next.saturating_add(1);
        rows.observed.push(TextOverlay::default());
    }
    if real {
        rows.observed = state.texts.clone();
        ui.data_mut(|data| data.insert_temp(key, rows));
    }
    (actions, false)
}

/// The text-overlay row list, shared by the Overlays section and the host's direct flow tests.
pub fn text_overlays(
    ui: &mut Ui,
    t: &Tokens,
    labels: &Labels,
    chrome: PageChrome,
    state: &mut OverlaySettings,
    generation: u64,
) -> (Vec<OverlayAction>, bool) {
    text_overlays_impl(ui, t, labels, chrome, state, generation)
}

/// Host inputs for the Overlays section.
pub struct OverlayContext<'a> {
    pub host: OverlayHost,
    pub generation: u64,
    pub warnings: &'a [String],
}

/// Draw the Overlays sections and return the typed actions. The caller applies them and then calls
/// [`sync_text_rows`] with the authoritative list.
pub fn sections(
    ui: &mut Ui,
    t: &Tokens,
    labels: &Labels,
    chrome: PageChrome,
    state: &mut OverlaySettings,
    ctx: &OverlayContext<'_>,
) -> (Vec<OverlayAction>, bool) {
    let mut actions = Vec::new();
    heading(ui, t, "Overlays", labels.text("Overlays"));

    let plate = state.identity_plate.clone();
    if toggle(ui, labels, "slideshowPlate", plate.enabled, "Identity plate", |on| OverlayEdit::Plate(PlateField::Enabled(on)), &mut actions) {
        let mem = egui::Id::unique("slideshow-plate-graphic");
        let mut graphic = !plate.image.is_empty() || ui.data(|data| data.get_temp::<bool>(mem)).unwrap_or(false);
        let before = graphic;
        row(ui, t, labels.text("Style"), |ui| {
            let options = [(false, labels.text("Text")), (true, labels.text("Image"))];
            choices(ui, "slideshowPlateStyle", &options, &mut graphic, chrome.workspace);
        });
        if graphic != before && controls::live(ui) {
            ui.data_mut(|data| data.insert_temp(mem, graphic));
            if !graphic && !plate.image.is_empty() {
                actions.push(OverlayAction::Commit(OverlayEdit::Plate(PlateField::Image(String::new()))));
                state.identity_plate.image.clear();
            }
        }
        if graphic {
            row(ui, t, labels.text("Image"), |ui| {
                if ctx.host.can_pick_image && crate::text_button::show(ui, "slideshowPlateChoose", labels.text("Choose…"), false).clicked() {
                    actions.push(OverlayAction::ChoosePlateImage);
                }
                text_field(
                    ui,
                    labels,
                    chrome,
                    FieldSpec { id: "slideshowPlateImage", value: &plate.image, hint_text: "logo.png" },
                    |value| OverlayEdit::Plate(PlateField::Image(value)),
                    &mut actions,
                );
            });
        } else {
            row(ui, t, labels.text("Text"), |ui| {
                text_field(
                    ui,
                    labels,
                    chrome,
                    FieldSpec { id: "slideshowPlateText", value: &plate.text, hint_text: "Your name or studio" },
                    |value| OverlayEdit::Plate(PlateField::Text(value)),
                    &mut actions,
                );
            });
            row(ui, t, labels.text("Colour"), |ui| {
                if let Some(color) = wall_colour(ui, labels, "slideshowPlateColor", "Colour", plate.color) {
                    actions.push(OverlayAction::Commit(OverlayEdit::Plate(PlateField::Color(color))));
                }
            });
        }
        row(ui, t, labels.text("Size"), |ui| {
            slider(
                ui,
                labels,
                SliderSpec {
                    id: "slideshowPlateSize",
                    label: "Size",
                    value: plate.size,
                    range: Range { lo: 0.01, hi: PLATE_SIZE_MAX, percent: true },
                },
                |value| OverlayEdit::Plate(PlateField::Size(value)),
                &mut actions,
            );
        });
        row(ui, t, labels.text("Opacity"), |ui| {
            slider(
                ui,
                labels,
                SliderSpec { id: "slideshowPlateOpacity", label: "Opacity", value: plate.opacity, range: Range { lo: 0.0, hi: 1.0, percent: true } },
                |value| OverlayEdit::Plate(PlateField::Opacity(value)),
                &mut actions,
            );
        });
        placement(
            ui,
            t,
            labels,
            chrome,
            &PlacementSpec { id: "slideshowPlate", photo_too: true, target: PlacementTarget::Plate },
            &plate.place,
            &mut actions,
        );
        toggle(
            ui,
            labels,
            "slideshowPlateBehind",
            plate.behind,
            "Render behind image",
            |on| OverlayEdit::Plate(PlateField::Behind(on)),
            &mut actions,
        );
    }

    ui.add_space(4.0);
    let stars = state.rating_stars.clone();
    if toggle(ui, labels, "slideshowStars", stars.enabled, "Rating stars", |on| OverlayEdit::Stars(StarsField::Enabled(on)), &mut actions) {
        row(ui, t, labels.text("Colour"), |ui| {
            if let Some(color) = wall_colour(ui, labels, "slideshowStarsColor", "Colour", stars.color) {
                actions.push(OverlayAction::Commit(OverlayEdit::Stars(StarsField::Color(color))));
            }
        });
        row(ui, t, labels.text("Size"), |ui| {
            slider(
                ui,
                labels,
                SliderSpec {
                    id: "slideshowStarsSize",
                    label: "Size",
                    value: stars.size,
                    range: Range { lo: 0.01, hi: STAR_SIZE_MAX, percent: true },
                },
                |value| OverlayEdit::Stars(StarsField::Size(value)),
                &mut actions,
            );
        });
        placement(
            ui,
            t,
            labels,
            chrome,
            &PlacementSpec { id: "slideshowStars", photo_too: true, target: PlacementTarget::Stars },
            &stars.place,
            &mut actions,
        );
    }

    let (mut text_actions, removed) = text_overlays(ui, t, labels, chrome, state, ctx.generation);
    actions.append(&mut text_actions);
    if removed {
        return (actions, true);
    }
    hint(
        ui,
        t,
        labels.text(
            "Tokens: {file}, {name}, {title}, {caption}, {date}, {exposure}, {iso}, {focal}, {camera}, {lens}, {rating}, {creator}, {copyright}. Other text shows as typed.",
        ),
    );

    ui.add_space(4.0);
    let watermark = state.watermark.clone();
    if toggle(ui, labels, "slideshowWatermark", state.show_watermark, "Watermark", OverlayEdit::ShowWatermark, &mut actions) {
        row(ui, t, labels.text("Text"), |ui| {
            text_field(
                ui,
                labels,
                chrome,
                FieldSpec { id: "slideshowWatermarkText", value: &watermark.text, hint_text: "© Your Name" },
                |value| OverlayEdit::Watermark(WatermarkField::Text(value)),
                &mut actions,
            );
        });
        row(ui, t, labels.text("Size"), |ui| {
            slider(
                ui,
                labels,
                SliderSpec {
                    id: "slideshowWatermarkSize",
                    label: "Size",
                    value: f64::from(watermark.size),
                    range: Range { lo: 0.01, hi: 0.15, percent: true },
                },
                |value| OverlayEdit::Watermark(WatermarkField::Size(value)),
                &mut actions,
            );
        });
        row(ui, t, labels.text("Opacity"), |ui| {
            slider(
                ui,
                labels,
                SliderSpec {
                    id: "slideshowWatermarkOpacity",
                    label: "Opacity",
                    value: f64::from(watermark.opacity),
                    range: Range { lo: 0.05, hi: 1.0, percent: true },
                },
                |value| OverlayEdit::Watermark(WatermarkField::Opacity(value)),
                &mut actions,
            );
        });
        row(ui, t, labels.text("Position"), |ui| {
            let mut anchor = watermark.anchor;
            if anchor_grid(ui, labels, "slideshowWatermarkAnchor", &mut anchor) {
                actions.push(OverlayAction::Commit(OverlayEdit::Watermark(WatermarkField::Anchor(anchor))));
            }
        });
        if ctx.host.has_export_watermark
            && crate::text_button::show(ui, "slideshowUseExportWatermark", labels.text("Use export watermark"), false).clicked()
        {
            actions.push(OverlayAction::UseExportWatermark);
        }
        hint(ui, t, labels.text("The export watermark, drawn on the photo and sized relative to it."));
    }
    for warning in ctx.warnings {
        ui.label(RichText::new(warning).size(11.0).color(t.caution));
    }
    (actions, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_cover_the_overlay_sections() {
        for key in ["Overlays", "Identity plate", "Text overlays", "Watermark"] {
            assert!(KEYS.contains(&key), "{key}");
        }
    }
}
