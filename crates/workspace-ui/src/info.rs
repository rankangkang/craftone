//! Info panel surface: camera card, copy/original-pair rows, metadata drafts, copyright status,
//! rating/label marks, GPS text and the host-provided mini-map slot.

use std::sync::Arc;

use craft::behavior::Mixed;
use craft::i18n::{Word, WordRows};
use craft::ui::choice::Rating as Stars;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _};
use craft::ui::pickers::Select;
use craft::ui::runtime::env::{Env, WordsOverride, with_env};
use egui::{Color32, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use lightcraft_workspace_api::{
    Label,
    info::{Action, Camera, CopyrightStatus, Field, FieldEdit, Info, current, human_size},
};

use crate::{
    form::{self, measuring},
    icon_button,
    icons::{Icon, paint},
    labels::Labels,
    panel, registry,
    target::{self, Target},
    text_button,
    text_field::{Options, TextField, TextFieldResponse},
    theme::Tokens,
};

/// Every static string painted by the Info panel and camera card.
pub const KEYS: &[&str] = &[
    "Info",
    "Title",
    "Caption",
    "Alt Text",
    "Extended Description",
    "Creator",
    "File Name",
    "File Path",
    "Captured",
    "Copyright",
    "Copyright Status",
    "Rights Usage Terms",
    "Copyright Info URL",
    "Location",
    "City",
    "State / Province",
    "Country",
    "GPS",
    "Mixed",
    "Unknown",
    "Copyrighted",
    "Public Domain",
    "Rename Virtual Copy…",
    "Virtual copy “{name}” of {of}",
    "a removed photo",
    "Generated demo photo",
    "All Metadata…",
    "Every EXIF, GPS and XMP field in the file",
    "Rename…",
    "Edit Capture Time…",
    "Rating",
    "Red",
    "Yellow",
    "Green",
    "Blue",
    "Purple",
    "Show Metadata For",
    "Target Photo",
    "Selected Photos",
    "Open in Browser",
    "Open the place in OpenStreetMap",
    "Fill Location",
    "Fill empty City, State and Country from GPS (offline GeoNames place names)",
    "The place names list towns of 15,000 people or more: in a smaller one, City gets the nearest larger town.",
    "Show Map",
    "latitude, longitude",
    "Original offline · editing the smart preview",
    "Original offline · no smart preview",
    "Smart preview available",
    "Find matching RAW or JPEG",
    "Paired original · {name}",
    "Selected original · {name}",
    "The other original is in Recently Deleted.",
    "The capture details differ.",
    "Compare originals",
    "Unpair originals",
    "Pair despite different capture details",
    "Pair originals",
    "Focal length",
    "Shutter speed",
    "Aperture",
    "ISO",
    "Focus",
    "Focus point",
    "{} sec",
];

/// Host-owned helpers for surfaces that need engine or app services. These run only in real
/// passes, never while sizing or measuring the panel.
pub trait Host {
    /// Draw the preview-only notice in place. Returns true when Reload was clicked.
    fn preview_only(&mut self, _ui: &mut Ui, _reason: &str) -> bool {
        false
    }

    /// The translated note that blocks the mini-map (a private location or incomplete saved
    /// locations), or `None` when the host may draw the map.
    fn map_gate(&mut self, _info: &Info) -> Option<String> {
        None
    }

    /// Draw the active photo's mini-map at `pos`, keeping to `width`.
    fn mini_map(&mut self, _ui: &mut Ui, _info: &Info, _pos: [f64; 2], _width: f32) {}
}

/// Host-resolved text and chrome for one Info panel pass.
#[derive(Clone, Copy)]
pub struct Chrome<'a> {
    pub workspace: bool,
    pub histogram: bool,
    /// The captured timestamp formatted for display, or `—`.
    pub captured: &'a str,
    /// The translated camera focus text, when the photo has a focus point.
    pub focus: Option<&'a str>,
    /// The translated sharpness/clipping line, when the photo was analyzed.
    pub analysis: Option<&'a str>,
    pub reveal_label: &'a str,
    pub reveal_enabled: bool,
    /// Review-mode marks that replace the catalog's active-photo marks.
    pub marks: Option<(u8, Option<Label>)>,
}

/// Typed actions emitted by one pass.
#[derive(Default)]
pub struct Output {
    pub actions: Vec<Action>,
}

fn announce_selected(response: &egui::Response, name: impl Into<String>, selected: bool) {
    let name = name.into();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, response.enabled(), selected, name.clone()));
}

fn label_color(label: Label) -> Color32 {
    match label {
        Label::Red => Color32::from_rgb(222, 72, 72),
        Label::Yellow => Color32::from_rgb(232, 196, 58),
        Label::Green => Color32::from_rgb(88, 176, 92),
        Label::Blue => Color32::from_rgb(72, 130, 222),
        Label::Purple => Color32::from_rgb(158, 100, 210),
    }
}

fn keep_edit(ui: &Ui, id: egui::Id, edit: &FieldEdit, r: &TextFieldResponse) {
    let pass = ui.ctx().cumulative_pass_nr();
    if r.editing {
        ui.data_mut(|d| d.insert_temp(id, FieldEdit { seen: pass, ..edit.clone() }));
    } else if measuring(ui) && current(edit.seen, pass) {
        // Keep a drawn draft alive across speculative passes that cannot draw its focus stop.
        ui.data_mut(|d| d.insert_temp(id, FieldEdit { seen: pass, ..edit.clone() }));
    } else if r.ending.is_some() || !current(edit.seen, pass) {
        ui.data_mut(|d| d.remove::<FieldEdit>(id));
    }
}

/// The edit kept for the field `id`, when it is still the field's.
pub fn draft(ctx: &egui::Context, id: egui::Id) -> Option<FieldEdit> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<FieldEdit>(id)).filter(|edit| current(edit.seen, pass))
}

fn meta_field(ui: &mut Ui, field: &Field, info: &Info, text: &Labels, options: Options<'_>, out: &mut Output) {
    let t = Tokens::get(ui.ctx());
    ui.label(RichText::new(text.text(field.label)).size(11.5).color(t.text_dim));
    let id = egui::Id::unique(("info-field", info.photo.library, field.key));
    let mixed = info.is_mixed(field.key);
    let value = if mixed { "" } else { field.value.as_str() };
    let mut edit: FieldEdit = draft(ui.ctx(), id).unwrap_or_else(|| FieldEdit::new(value, mixed, &info.targets));
    let widget = format!("field:{}", field.key);
    let shown = if field.lines > 1 {
        TextField::multiline(&widget, &mut edit.text).rows(field.lines)
    } else {
        TextField::singleline(&widget, &mut edit.text)
    };
    let shown = if mixed { shown.hint(text.text("Mixed")) } else { shown };
    let r = shown.label(text.text(field.label)).show_control_rows(ui, options);
    edit.typed |= edit.text != edit.start;
    keep_edit(ui, id, &edit, &r);
    if !measuring(ui) && r.committed() && (edit.text != edit.start || edit.clears()) {
        out.actions.push(Action::SetMeta { key: field.key, ids: edit.ids.clone(), value: edit.text.clone() });
    }
    ui.add_space(Env::of(ui).tokens.space.gap.section);
}

/// The camera card at the top of Info: camera, lens, size · file size and format, then the
/// capture settings.
pub fn camera_card(ui: &mut Ui, m: &Camera, histogram: bool, workspace: bool, focus: Option<&str>, text: &Labels) {
    let t = Tokens::get(ui.ctx());
    let card = egui::Frame::NONE
        .fill(if workspace { t.inset } else { t.canvas })
        .corner_radius(if workspace { 2. } else { 6. })
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let dim = |s: &str| RichText::new(s.to_string()).size(12.0).color(t.text_label);
            if !m.camera.is_empty() {
                ui.label(dim(&m.camera));
            }
            if !m.lens.is_empty() {
                ui.add(egui::Label::new(dim(&m.lens)).truncate());
            }
            ui.horizontal(|ui| {
                ui.label(dim(&format!("{} × {}  ·  {}", m.width, m.height, human_size(m.file_size))));
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::Frame::NONE.fill(t.chrome).corner_radius(3.0).inner_margin(egui::Margin::symmetric(5, 1)).show(ui, |ui| {
                        ui.label(RichText::new(m.format.to_uppercase()).size(10.5).color(t.text_label));
                    });
                });
            });
            let rows = [
                ("Focal length", m.focal_mm.map(|f| format!("{f:.1} mm").replace(".0 mm", " mm"))),
                ("Shutter speed", (!m.shutter.is_empty()).then(|| text.format("{} sec", &[("", m.shutter.clone())]))),
                ("Aperture", m.aperture.map(|f| format!("f / {f:.1}").replace(".0", ""))),
                ("ISO", m.iso.map(|i| i.to_string())),
            ];
            if (!workspace || !histogram) && rows.iter().any(|r| r.1.is_some()) {
                ui.add_space(6.0);
                egui::Grid::new("info-capture").num_columns(2).spacing([24.0, 3.0]).show(ui, |ui| {
                    for (k, v) in rows {
                        ui.label(dim(text.text(k)));
                        ui.label(dim(&v.unwrap_or_else(|| "—".into())));
                        ui.end_row();
                    }
                });
            }
            if let Some(focus) = focus {
                ui.add_space(3.0);
                let r = ui.horizontal_wrapped(|ui| {
                    ui.label(dim(text.text("Focus")));
                    ui.add_space(12.0);
                    ui.label(RichText::new(focus.to_owned()).size(12.0).color(t.text));
                });
                form::register(ui, "info:focus", r.response.rect);
            }
        });
    form::register(ui, "info:camera", card.response.rect);
}

fn rating_and_label(ui: &mut Ui, info: &Info, c: Chrome<'_>, text: &Labels, out: &mut Output) {
    let t = Tokens::get(ui.ctx());
    let env = Env::of(ui);
    let gap = env.tokens.space.gap;
    let side = env.tokens.size.control.sm;
    let (rating, label) = c.marks.unwrap_or((info.rating, info.label));
    let label_name = if c.marks.is_some() { None } else { info.label_name.as_deref() };
    let real = !measuring(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = gap.inline;
        if let Some(rating) = rating_row(ui, rating, text)
            && real
        {
            out.actions.push(Action::Rate { rating });
        }
        let labels = &info.labels;
        let width = side * labels.len() as f32 + gap.tight * labels.len().saturating_sub(1) as f32;
        ui.allocate_ui_with_layout(vec2(width, side), Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = gap.tight;
            for choice in labels {
                let (_, r) = ui.allocate_space(vec2(side, side));
                let key = choice.key.to_lowercase();
                let on = label == Some(choice.label);
                let colour = text.text(choice.key);
                let name = choice.custom.as_deref().unwrap_or(colour);
                let spoken = if name == colour { name.to_owned() } else { format!("{colour} · {name}") };
                let (hovered, clicked) = if real {
                    let resp = crate::target::target(ui, ("info-label", key.as_str()), r, Target::new(&spoken).selected(on).tooltip(&spoken));
                    if target::live(ui) {
                        registry::register_response(format!("label:{key}"), r, &resp);
                    }
                    (resp.hovered(), resp.clicked())
                } else {
                    (false, false)
                };
                if c.workspace {
                    ui.painter().rect_filled(r.shrink(3.), 2., label_color(choice.label));
                    ui.painter().rect_stroke(r.shrink(3.), 2., Stroke::new(1., if hovered || on { t.text } else { t.divider }), StrokeKind::Outside);
                    if on {
                        paint(ui.painter(), r.shrink(4.), Icon::Check, Color32::BLACK);
                    }
                } else {
                    ui.painter().circle_filled(r.center(), if on || hovered { 8.0 } else { 6.5 }, label_color(choice.label));
                    if on {
                        ui.painter().circle_stroke(r.center(), 10.0, Stroke::new(1.5, t.text));
                    }
                }
                if clicked && real {
                    out.actions.push(Action::SetLabel { label: if on { None } else { Some(choice.label) } });
                }
            }
        });
    });
    if let Some(l) = label {
        let shown = label_name
            .map(str::to_string)
            .or_else(|| info.labels.iter().find(|c| c.label == l).map(|c| c.custom.clone().unwrap_or_else(|| c.key.to_owned())));
        if let Some(shown) = shown {
            ui.label(RichText::new(shown).color(t.text_label));
        }
    }
}

fn rating_row(ui: &mut Ui, rating: u8, text: &Labels) -> Option<u8> {
    let real = !measuring(ui);
    let mut stars =
        Stars::new(Bind::given(rating), 5).id_salt(("lc-rating", "info")).label(text.text("Rating").to_owned()).size(craft::theme::ControlSize::Sm);
    let ctx = ui.ctx().clone();
    let size = craft::ui::runtime::measure::run(&ctx, || stars.measure_in(ui, craft::behavior::Proposal::Ideal));
    let (_, room) = ui.allocate_space(size);
    if !real {
        return None;
    }
    let shown = stars.show_at(ui, room);
    let row = shown.response.rect;
    let cell = row.width() / 5.0;
    let rtl = ui.layout().prefer_right_to_left();
    for n in 1..=5u8 {
        let at = f32::from(if rtl { 5 - n } else { n - 1 });
        let star = Rect::from_min_size(pos2(row.left() + cell * at, row.top()), vec2(cell, row.height()));
        registry::register_response(format!("star:info:{n}"), star, &shown.response);
    }
    shown.events.committed().copied().filter(|_| ui.is_enabled())
}

fn metadata_for(ui: &mut Ui, info: &Info, c: Chrome<'_>, text: &Labels, out: &mut Output) {
    let t = Tokens::get(ui.ctx());
    ui.label(RichText::new(text.text("Show Metadata For")).size(11.5).color(t.text_dim));
    let on = info.batch;
    let real = !measuring(ui);
    if c.workspace {
        ui.add_space(4.);
        ui.horizontal(|ui| {
            let width = ui.available_width() / 2.;
            ui.spacing_mut().item_spacing.x = 0.;
            for (i, (id, label)) in [("infoFor-target", "Target Photo"), ("infoFor-selected", "Selected Photos")].into_iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(width, 26.), if real { Sense::click() } else { Sense::hover() });
                let label = text.text(label);
                let selected = i == 1;
                if real {
                    announce_selected(&resp, label, selected == on);
                    registry::register_response(format!("button:{id}"), r, &resp);
                }
                crate::material::segment(ui, &crate::theme::palette(ui, &t), &resp, label, on == selected, crate::material::Join::at(i, 2));
                if resp.clicked() && real && on != selected {
                    out.actions.push(Action::SetScope(selected));
                }
            }
        });
        ui.add_space(10.);
        return;
    }
    ui.horizontal_wrapped(|ui| {
        for (id, label, selected) in [("infoFor-target", "Target Photo", false), ("infoFor-selected", "Selected Photos", true)] {
            if text_button::show(ui, id, text.text(label), on == selected).clicked() && real && on != selected {
                out.actions.push(Action::SetScope(selected));
            }
        }
    });
    ui.add_space(6.0);
}

/// Copyright Status: Unknown / Copyrighted / Public Domain (`xmpRights:Marked`). `mixed`: the
/// selected photos' statuses differ, and any status picked is given to all of them.
pub fn copyright_status(ui: &mut Ui, current: CopyrightStatus, mixed: bool, targets: &Arc<[u64]>, text: &Labels) -> Option<Action> {
    let t = Tokens::get(ui.ctx());
    let tokens = Env::of(ui).tokens.clone();
    let label = text.text("Copyright Status").to_owned();
    ui.label(RichText::new(&label).color(t.text_label));
    let sizing = measuring(ui);
    let editable = ui.is_enabled() && !targets.is_empty() && !sizing;
    let entries: Vec<_> = CopyrightStatus::ALL.into_iter().map(|status| Entry::new(status, text.text(status.label()).to_owned())).collect();
    let value = if mixed { Mixed::Mixed } else { Mixed::Same(current) };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(1.0), tokens.size.control.md), Sense::hover());
    // The fixed field has already reserved its measured size. A speculative pass must not
    // construct the interactive picker: a real press might otherwise open its popup here.
    if sizing {
        ui.add_space(tokens.space.gap.section);
        return None;
    }
    // Keep the app's translated Mixed label without replacing the SDK's mixed binding.
    let mixed_word = text.text("Mixed");
    let words = WordRows::new().row(Word::keyed("select.mixed", "Mixed"), mixed_word);
    let shown = with_env(
        ui,
        |scope| scope.words = Some(WordsOverride::Overlay(words)),
        |ui| Select::new(label.clone(), Bind::given(value), &entries).id_salt("info-copyright-status").enabled(editable).show_at(ui, rect),
    );
    registry::register_response("field:copyrightStatus", shown.response.rect, &shown.response);
    // The SDK owns drafts, keyboard navigation and dismissal. Only its commit edits the
    // document; reselecting a common value must not create an Undo entry.
    let action = shown
        .events
        .committed()
        .copied()
        .filter(|status| editable && (mixed || *status != current))
        .map(|status| Action::SetCopyright { ids: targets.clone(), status });
    ui.add_space(tokens.space.gap.section);
    action
}

fn original_pair(ui: &mut Ui, info: &Info, text: &Labels, out: &mut Output) {
    let real = !measuring(ui);
    let Some(pair) = &info.pair else {
        if ui.button(text.text("Find matching RAW or JPEG")).clicked() && real {
            out.actions.push(Action::AutoPair { id: info.photo.id });
        }
        return;
    };
    let line = if pair.linked {
        text.format("Paired original · {name}", &[("name", pair.peer_name.clone())])
    } else {
        text.format("Selected original · {name}", &[("name", pair.peer_name.clone())])
    };
    ui.label(line);
    if pair.peer_deleted {
        ui.label(text.text("The other original is in Recently Deleted."));
    } else {
        let rows = [
            (info.format.clone(), info.width, info.height, info.captured.clone().unwrap_or_default(), info.camera.clone()),
            (pair.peer_format.clone(), pair.peer_width, pair.peer_height, pair.peer_captured.clone().unwrap_or_default(), pair.peer_camera.clone()),
        ];
        for (format, width, height, captured, camera) in rows {
            ui.label(format!("{format}  {width} × {height}  {captured}  {camera}"));
        }
        if pair.mismatch {
            ui.label(text.text("The capture details differ."));
        }
        if ui.button(text.text("Compare originals")).clicked() && real {
            out.actions.push(Action::CompareOriginals { active: info.photo.id, peer: pair.peer_id });
        }
    }
    let action = if pair.linked {
        text.text("Unpair originals")
    } else if pair.mismatch {
        text.text("Pair despite different capture details")
    } else {
        text.text("Pair originals")
    };
    if (pair.linked || !pair.peer_deleted) && ui.button(action).clicked() && real {
        out.actions.push(Action::PairOriginals { ids: [info.photo.id, pair.peer_id], linked: pair.linked, mismatch: pair.mismatch });
    }
}

fn file_section(ui: &mut Ui, info: &Info, c: Chrome<'_>, text: &Labels, out: &mut Output) {
    let t = Tokens::get(ui.ctx());
    let gap = Env::of(ui).tokens.space.gap;
    let small = |ui: &mut Ui, label: &str| ui.label(RichText::new(text.text(label)).color(t.text_label));
    let real = !measuring(ui);
    small(ui, "File Name");
    ui.allocate_ui_with_layout(vec2(ui.available_width(), Env::of(ui).tokens.size.control.md), Layout::right_to_left(egui::Align::Center), |ui| {
        if icon_button::show(ui, "infoRename", Icon::Pencil, vec2(20.0, 20.0), false, true, text.text("Rename…")).clicked() && real {
            out.actions.push(Action::Rename);
        }
        ui.with_layout(Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(RichText::new(&info.file_name).color(t.text)).truncate());
        });
    });
    ui.add_space(gap.section);
    small(ui, "File Path");
    ui.horizontal(|ui| {
        let path = info.source_path.clone().unwrap_or_else(|| text.text("Generated demo photo").to_owned());
        ui.add(egui::Label::new(RichText::new(path).size(12.0).color(t.text_label)).truncate().selectable(true));
        if info.source_path.is_some() && c.reveal_enabled {
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button::show(ui, "infoReveal", Icon::Folder, vec2(20.0, 20.0), false, true, c.reveal_label).clicked() && real {
                    out.actions.push(Action::Reveal(info.photo.id));
                }
            });
        }
    });
    ui.add_space(gap.section);
    small(ui, "Captured");
    ui.allocate_ui_with_layout(vec2(ui.available_width(), Env::of(ui).tokens.size.control.md), Layout::right_to_left(egui::Align::Center), |ui| {
        if icon_button::show(ui, "editCaptureTime", Icon::Pencil, vec2(20.0, 20.0), false, true, text.text("Edit Capture Time…")).clicked() && real
        {
            out.actions.push(Action::EditCaptureTime);
        }
        ui.with_layout(Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(RichText::new(c.captured).size(12.5).color(t.text)).truncate());
        });
    });
    ui.add_space(gap.section);
}

fn gps_section(ui: &mut Ui, info: &Info, host: &mut dyn Host, text: &Labels, options: Options<'_>, out: &mut Output) {
    let t = Tokens::get(ui.ctx());
    let real = !measuring(ui);
    let gps_mixed = info.is_mixed("gps");
    let gps = if gps_mixed { String::new() } else { info.gps_text() };
    let gid = egui::Id::unique(("info-gps", info.photo.library));
    ui.label(RichText::new(text.text("GPS")).size(11.5).color(t.text_dim));
    let mut edit: FieldEdit = draft(ui.ctx(), gid).unwrap_or_else(|| FieldEdit::new(&gps, gps_mixed, &info.targets));
    let hint = text.text(if gps_mixed { "Mixed" } else { "latitude, longitude" });
    let r = TextField::singleline("field:gps", &mut edit.text).hint(hint).label(text.text("GPS")).show_control_rows(ui, options);
    edit.typed |= edit.text != edit.start;
    keep_edit(ui, gid, &edit, &r);
    let text_value = edit.text.trim().to_owned();
    if real && r.committed() && (text_value.as_str() != edit.start || edit.clears()) {
        out.actions.push(Action::SetMeta { key: "gps", ids: edit.ids.clone(), value: text_value });
    }
    let width = r.response.rect.width();
    if info.map_available
        && let Some(pos) = info.map_gps
    {
        ui.add_space(6.0);
        if real {
            match host.map_gate(info) {
                Some(note) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(note).size(11.0).color(t.text_dim));
                        if text_button::show(ui, "showPrivateMap", text.text("Show Map"), false).clicked() {
                            out.actions.push(Action::ShowPrivateMap);
                        }
                    });
                }
                None => host.mini_map(ui, info, pos, width),
            }
        } else {
            let _ = crate::map_view::mini(ui, width);
        }
        ui.add_space(4.0);
    }
    if let Some(pretty) = info.gps_pretty() {
        ui.add(egui::Label::new(RichText::new(pretty).size(11.0).color(t.text_dim)).truncate());
        ui.horizontal_wrapped(|ui| {
            if text_button::show(ui, "showOnMap", text.text("Open in Browser"), false)
                .on_hover_text(text.text("Open the place in OpenStreetMap"))
                .clicked()
                && real
                && let Some([lat, lon]) = info.gps
            {
                let url = format!("https://www.openstreetmap.org/?mlat={lat:.6}&mlon={lon:.6}#map=15/{lat:.6}/{lon:.6}");
                out.actions.push(Action::OpenUrl(url));
            }
            if text_button::show(ui, "fillLocation", text.text("Fill Location"), false)
                .on_hover_text(format!(
                    "{}\n{}",
                    text.text("Fill empty City, State and Country from GPS (offline GeoNames place names)"),
                    text.text("The place names list towns of 15,000 people or more: in a smaller one, City gets the nearest larger town.")
                ))
                .clicked()
                && real
            {
                out.actions.push(Action::FillLocation);
            }
        });
    }
}

/// Draw the Info panel and return the typed actions for this pass.
pub fn panel_view(ui: &mut Ui, info: &Info, host: &mut dyn Host, c: Chrome<'_>, text: &Labels, options: Options<'_>) -> Output {
    let t = Tokens::get(ui.ctx());
    let mut out = Output::default();
    let real = !measuring(ui);
    if !c.workspace {
        panel::header(ui, text.text("Info"));
    }
    let margin = if c.workspace {
        egui::Margin::symmetric(13, 8)
    } else {
        let space = &Env::of(ui).tokens.space;
        egui::Margin::symmetric(space.pad.roomy as i8, space.gap.stack as i8)
    };
    egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
        if c.workspace {
            let txt = RichText::new(&info.file_name).font(t.semibold(13.)).color(t.text);
            ui.add(egui::Label::new(txt).truncate()).on_hover_text(&info.file_name);
            ui.add_space(5.);
        }
        camera_card(ui, &info.camera(), c.histogram, c.workspace, c.focus, text);
        if info.pair_eligible {
            original_pair(ui, info, text, &mut out);
        }
        ui.add_space(6.0);
        if let Some(why) = &info.preview_only {
            if real && host.preview_only(ui, why) {
                out.actions.push(Action::ReloadPreviewOnly { id: info.photo.id });
            }
            ui.add_space(6.0);
        }
        if let Some(copy) = &info.copy {
            let of = copy.of.clone().unwrap_or_else(|| text.text("a removed photo").to_owned());
            let line = text.format("Virtual copy “{name}” of {of}", &[("name", copy.name.clone()), ("of", of)]);
            ui.label(RichText::new(line).color(t.text_label));
        }
        if info.can_rename_copy && ui.button(text.text("Rename Virtual Copy…")).clicked() && real {
            out.actions.push(Action::RenameCopy { id: info.photo.id });
        }
        rating_and_label(ui, info, c, text, &mut out);
    });
    panel::divider(ui);
    panel::padded(ui, c.workspace, |ui| {
        let gap = Env::of(ui).tokens.space.gap;
        ui.spacing_mut().item_spacing.y = gap.row;
        if info.several {
            metadata_for(ui, info, c, text, &mut out);
        }
        for key in ["title", "caption", "altText", "extendedDescription", "creator"] {
            if let Some(field) = info.field(key) {
                meta_field(ui, field, info, text, options, &mut out);
            }
        }
        file_section(ui, info, c, text, &mut out);
        if let Some(field) = info.field("copyright") {
            meta_field(ui, field, info, text, options, &mut out);
        }
        if let Some(action) = copyright_status(ui, info.copyright, info.is_mixed("copyrightStatus"), &info.targets, text)
            && real
        {
            out.actions.push(action);
        }
        for key in ["usageTerms", "copyrightUrl"] {
            if let Some(field) = info.field(key) {
                meta_field(ui, field, info, text, options, &mut out);
            }
        }
        for key in ["location", "city", "state", "country"] {
            if let Some(field) = info.field(key) {
                meta_field(ui, field, info, text, options, &mut out);
            }
        }
        gps_section(ui, info, host, text, options, &mut out);
        if let Some(line) = c.analysis {
            ui.add_space(4.0);
            ui.label(RichText::new(line).color(t.text_dim));
        }
        if let Some(a) = info.availability {
            let (key, colour) = match a {
                lightcraft_workspace_api::info::Availability::OfflineSmart => ("Original offline · editing the smart preview", t.accent),
                lightcraft_workspace_api::info::Availability::OfflineNoSmart => ("Original offline · no smart preview", t.accent),
                lightcraft_workspace_api::info::Availability::Smart => ("Smart preview available", t.text_dim),
            };
            ui.add_space(6.0);
            ui.label(RichText::new(text.text(key)).color(colour));
        }
        ui.add_space(10.0);
        if text_button::show(ui, "allMetadata", text.text("All Metadata…"), false)
            .on_hover_text(text.text("Every EXIF, GPS and XMP field in the file"))
            .clicked()
            && real
        {
            out.actions.push(Action::AllMetadata);
        }
    });
    out
}
