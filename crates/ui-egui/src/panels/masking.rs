//! The Masking panel: create masks, list them, edit components and local adjustments.

use egui::{Rect, Sense, Stroke, pos2, vec2};
use lightcraft_catalog::PhotoId;
use lightcraft_develop::{ControlSpec, LocalAdjustments, MaskShape, Section, Track};
use lightcraft_workspace_api::masking::{AdjustmentAction, RangeUi};
use lightcraft_workspace_ui::masking as view;
use serde_json::json;

use super::right::header;
use crate::LightcraftApp;
use crate::icons::{Icon, paint};
use crate::theme::Tokens;
use crate::widgets::{divider, icon_button, one_line, register, text_button, text_button_quiet};

#[path = "mask_controls.rs"]
pub(in crate::panels) mod controls;
use controls::{Fill, Hit, measuring};
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _};
use craft::ui::menu::{Menu, MenuItem};

impl LightcraftApp {
    pub(crate) fn mask_preview_photo(&self) -> Option<&lightcraft_catalog::Photo> {
        if self.ui.view != crate::state::ViewMode::Detail || self.ui.right != crate::state::RightPanel::Masking || self.ui.fullscreen {
            return None;
        }
        self.session.catalog.photo(self.session.active()?).filter(|photo| !photo.develop.masks.is_empty()).map(AsRef::as_ref)
    }

    /// A new edit replaces the settings Arc. Stop previewing at once so the user sees the edit,
    /// even if the mask list and the photo id stayed the same.
    pub(crate) fn mask_effects_hidden(&self) -> bool {
        self.ui
            .masks_hidden
            .as_ref()
            .is_some_and(|(id, settings)| self.mask_preview_photo().is_some_and(|p| p.id == *id && std::sync::Arc::ptr_eq(&p.develop, settings)))
    }

    /// Two commands can leave the panel or photo and come back before the next frame.
    pub(crate) fn end_stale_mask_preview(&mut self) {
        if self.ui.masks_hidden.is_some() && !self.mask_effects_hidden() {
            self.ui.masks_hidden = None;
        }
    }
}

const fn spec(id: &'static str, label: &'static str, min: f64, max: f64, step: f64, decimals: u8, track: Track) -> ControlSpec {
    ControlSpec { id, label, section: Section::Light, min, max, default: 0.0, step, decimals, track }
}

/// Local adjustment sliders (key = `LocalAdjustments` field name).
pub const LOCAL: &[ControlSpec] = &[
    spec("temp", "Temp", -100.0, 100.0, 1.0, 0, Track::Temp),
    spec("tint", "Tint", -100.0, 100.0, 1.0, 0, Track::Tint),
    spec("exposure", "Exposure", -4.0, 4.0, 0.01, 2, Track::Centered),
    spec("contrast", "Contrast", -100.0, 100.0, 1.0, 0, Track::Centered),
    spec("highlights", "Highlights", -100.0, 100.0, 1.0, 0, Track::Centered),
    spec("shadows", "Shadows", -100.0, 100.0, 1.0, 0, Track::Centered),
    spec("whites", "Whites", -100.0, 100.0, 1.0, 0, Track::Centered),
    spec("blacks", "Blacks", -100.0, 100.0, 1.0, 0, Track::Centered),
    spec("texture", "Texture", -100.0, 100.0, 1.0, 0, Track::Centered),
    spec("clarity", "Clarity", -100.0, 100.0, 1.0, 0, Track::Centered),
    spec("dehaze", "Dehaze", -100.0, 100.0, 1.0, 0, Track::Centered),
    spec("hue", "Hue", -100.0, 100.0, 1.0, 0, Track::Rainbow),
    spec("saturation", "Saturation", -100.0, 100.0, 1.0, 0, Track::Gradient { from: "#7a7a7a", to: "#e04a3a" }),
    spec("sharpness", "Sharpness", -100.0, 100.0, 1.0, 0, Track::Centered),
    spec("sharpen_radius", "Radius (0 = global)", 0.0, 3.0, 0.1, 1, Track::Plain),
    spec("sharpen_masking", "Edge Masking", 0.0, 100.0, 1.0, 0, Track::Plain),
    spec("nr_luminance", "Luminance NR", 0.0, 100.0, 1.0, 0, Track::Plain),
    spec("nr_color", "Color NR", 0.0, 100.0, 1.0, 0, Track::Plain),
    spec("noise", "Noise (combined)", -100.0, 100.0, 1.0, 0, Track::Centered),
    spec("moire", "Moiré", -100.0, 100.0, 1.0, 0, Track::Centered),
    spec("defringe", "Defringe", -100.0, 100.0, 1.0, 0, Track::Centered),
    spec("lens_blur", "Lens Blur", 0.0, 100.0, 1.0, 0, Track::Plain),
];

pub fn local_get(a: &LocalAdjustments, key: &str) -> f64 {
    lightcraft_engine::cmd::mask_effects::get(a, key)
}

fn kind_label(s: &MaskShape) -> (&'static str, Icon) {
    match s {
        MaskShape::Brush { .. } => ("Brush", Icon::Brush),
        MaskShape::Linear { .. } => ("Linear Gradient", Icon::Linear),
        MaskShape::Radial { .. } => ("Radial Gradient", Icon::Radial),
        MaskShape::ColorRange { .. } => ("Color Range", Icon::Picker),
        MaskShape::LuminanceRange { .. } => ("Luminance Range", Icon::Sliders),
        MaskShape::DepthRange { .. } => ("Depth Range", Icon::Sliders),
        MaskShape::Subject => ("Subject", Icon::Subject),
        MaskShape::Sky => ("Sky", Icon::Sky),
        MaskShape::Background => ("Background", Icon::Invert),
        MaskShape::Object { .. } => ("Object", Icon::Target),
        MaskShape::Prompt { .. } => ("Describe", Icon::Chat),
        MaskShape::People { parts, .. } => {
            let label = lightcraft_engine::cmd::PERSON_PARTS
                .iter()
                .find(|(key, _, _)| parts.first().is_some_and(|p| p == key))
                .map_or("People", |(_, name, _)| *name);
            (label, Icon::Subject)
        }
        MaskShape::Landscape { .. } => ("Landscape", Icon::Sky),
    }
}

const TILE: f32 = 52.0;
const TILE_GAP: f32 = 6.0;
/// Room left and right of a tile's label.
const TILE_PAD: f32 = 3.0;

/// Columns, tile width and label size of the Create New Mask grid in `width`, `label(size)` being
/// the widest label at a font size: four tiles of up to 52 pt (at least 48), else three, else two —
/// the first that fits the labels at 10.5 pt, or at 9.5 pt before a column is dropped. A tile grows
/// past 52 pt for a long (translated) label. In a panel too narrow even for that, two tiles whose
/// labels are cut short.
fn tile_layout(width: f32, label: impl Fn(f32) -> f32) -> (usize, f32, f32) {
    let room = |n: usize| ((width - (n as f32 - 1.0) * TILE_GAP) / n as f32).floor();
    for n in [4, 3, 2] {
        let w = room(n);
        if n == 4 && w < 48.0 {
            continue;
        }
        for size in [10.5, 9.5] {
            let need = (label(size) + 2.0 * TILE_PAD).ceil();
            if need <= w {
                return (n, w.min(TILE.max(need)), size);
            }
        }
    }
    (2, room(2).max(24.0), 9.5)
}

mod highlights;
pub(crate) use highlights::{reviewing_highlights, sampled};
mod adapter;
mod people;
mod workbench;

/// Focus only belongs to the current photo and mask. With no explicit selection the
/// engine keeps its normal last-brush and first-colour-range behaviour.
pub(crate) fn focused(app: &LightcraftApp) -> Option<usize> {
    let (photo, mid, i) = app.ui.mask_focus?;
    (Some(photo) == app.session.active() && Some(mid) == app.session.active_mask).then_some(i)
}
fn focus(app: &mut LightcraftApp, mid: u32, index: usize, shape: &MaskShape) {
    app.ui.mask_focus = app.session.active().map(|photo| (photo, mid, index));
    app.ui.tool = match shape {
        MaskShape::Brush { .. } => "brush",
        MaskShape::ColorRange { .. } => "colorRange",
        _ => "",
    }
    .into();
}
use lightcraft_develop::{DevelopSettings, Mask};
const TILES: [(&str, &str, Icon); 10] = [
    ("object", "Object", Icon::Target),
    ("prompt", "Describe", Icon::Chat),
    ("subject", "Subject", Icon::Subject),
    ("sky", "Sky", Icon::Sky),
    ("background", "Background", Icon::Invert),
    ("brush", "Brush", Icon::Brush),
    ("linear", "Linear", Icon::Linear),
    ("radial", "Radial", Icon::Radial),
    ("luminanceRange", "Luminance", Icon::Sliders),
    ("colorRange", "Color", Icon::Picker),
];

fn create(app: &mut LightcraftApp, ui: &egui::Ui, kind: &str) {
    let result = match kind {
        "highlights" => return highlights::start(app, ui, "new"),
        "findPeople" => return people::start(app, ui),
        "people" => return start_people(app, ui, "new"),
        "object" => return start_object(app, ui.ctx(), "new"),
        "prompt" => return start_describe(app, "new"),
        "brush" => app.run("tool.brush", json!({"new":true})),
        _ => app.run("mask.add", json!({"kind":kind})),
    };
    if let Err(e) = result {
        app.toast_error(ui.ctx(), e);
        return;
    }
    if matches!(kind, "linear" | "radial" | "colorRange") {
        app.ui.tool = kind.into();
    }
    if kind == "colorRange" {
        app.toast(ui.ctx(), crate::i18n::tr("Click the photo to pick a colour · ⇧-click adds more"));
    }
}
pub(crate) fn browser(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let d = app.session.develop_of(id).unwrap_or_default();
    workbench::browser(app, ui, id, &d, true);
}

fn creation_status(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    describe_field(app, ui, true);
    people::picker(app, ui);
    highlights::show(app, ui);
    let seg = &app.session.segmenter;
    let status = if seg.analyzing() {
        Some("Analyzing the photo for AI masks…")
    } else if seg.busy() {
        Some("Selecting…")
    } else if seg.detail_busy() || app.ui.detail_due.is_some() {
        Some("Refining the mask's detail…")
    } else {
        None
    };
    if let Some(status) = status {
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            crate::progress::spinner(ui, 14.0);
            ui.add(egui::Label::new(egui::RichText::new(crate::i18n::tr(status)).color(t.text_dim)).wrap());
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
    // the model download, while its dialog is closed
    let download = seg.download_status();
    if download.running && app.ui.dialog.is_none() {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            // the bar takes what the Details button leaves
            let details = ui.spacing().interact_size.x + 30.0;
            sam_download_bar(ui, download.done, download.total, (ui.available_width() - details).max(96.0));
            if text_button_quiet(ui, "maskSamDetails", crate::i18n::tr("Details"), false).clicked() {
                app.offer_sam_download(None);
            }
        });
    }
}

/// Draw the tools on a standalone surface without the dock's scroll area.
pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let panel = ui.max_rect();
    show_in_panel(app, ui, id, panel);
}

pub(super) fn show_in_panel(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, panel: Rect) {
    if app.ui.presentation().workspace_controls {
        return self::panel(app, ui, id, false);
    }
    let t = Tokens::get(ui.ctx());
    let d = app.session.develop_of(id).unwrap_or_default();
    header(ui, "Create New Mask");
    // Measure both margins from the panel edges. The scroll area can reserve space on the right.
    let gutter = craft::ui::runtime::env::Env::of(ui).tokens.space.inset.page_margin;
    let left = (panel.left() + gutter - ui.max_rect().left()).round().max(0.0) as i8;
    let right = (ui.max_rect().right() - panel.right() + gutter).round().max(0.0) as i8;
    let margin = egui::Margin { left, right, top: 0, bottom: 10 };
    egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
        let tiles = if lightcraft_engine::segment::Segmenter::AVAILABLE { &TILES[..] } else { &TILES[2..] };
        // four 52 pt tiles a row when they and their labels fit, else fewer (wider for a long label)
        let widest = |size: f32| {
            let font = t.font(size);
            tiles
                .iter()
                .map(|(_, l, _)| ui.painter().layout_no_wrap(crate::i18n::tr(l).to_string(), font.clone(), t.text_dim).size().x)
                .fold(0.0, f32::max)
        };
        let (cols, tile, size) = tile_layout(ui.available_width(), widest);
        // Centre the whole grid so the shorter final row stays aligned with the columns above.
        let grid_width = cols as f32 * tile + (cols - 1) as f32 * TILE_GAP;
        let inset = ((ui.available_width() - grid_width) * 0.5).max(0.0);
        let area = ui.available_rect_before_wrap().shrink2(vec2(inset, 0.0));
        let mut grid = ui.new_child(egui::UiBuilder::new().max_rect(area));
        let tiles = egui::Grid::new("mask-tiles").spacing(vec2(TILE_GAP, TILE_GAP)).show(&mut grid, |ui| {
            for (i, (kind, label, icon)) in tiles.iter().enumerate() {
                let (_, r) = ui.allocate_space(vec2(tile, 52.0));
                let resp = Hit::new(&format!("maskNew:{kind}"), crate::i18n::tr(label)).fill(Fill::new(t.inset, t.hover, 4.0)).show_at(ui, r);
                paint(ui.painter(), Rect::from_center_size(r.center() - vec2(0.0, 7.0), vec2(20.0, 20.0)), *icon, t.text_label);
                // (cut short only in a panel too narrow for the label: the full name on hover)
                let label = crate::i18n::tr(label);
                let g = one_line(ui.painter(), label, t.font(size), t.text_dim, tile - 2.0 * TILE_PAD);
                let elided = g.elided;
                let at = pos2(r.center().x, r.bottom() - 9.0) - g.size() / 2.0;
                register(ui, format!("maskNewLabel:{kind}"), Rect::from_min_size(at, g.size()));
                ui.painter().galley(at, g, t.text_dim);
                let resp = if elided { resp.on_hover_text(label) } else { resp };
                if resp.clicked() {
                    // a gradient picked before and not drawn is put down: another choice here replaces it, or
                    // the next drag on the photo would still draw that gradient
                    if crate::panels::detail::gradient_tool(&app.ui.tool).is_some() {
                        app.ui.tool.clear();
                    }
                    match *kind {
                        "colorRange" => {
                            // an empty colour range; clicking the photo samples it
                            let _ = app.run("mask.add", json!({"kind": "colorRange"}));
                            app.ui.tool = "colorRange".into();
                            app.toast(ui.ctx(), crate::i18n::tr("Click the photo to pick a colour · ⇧-click adds more"));
                        }
                        "object" => start_object(app, ui.ctx(), "new"),
                        "prompt" => start_describe(app, "new"),
                        "brush" => {
                            let _ = app.run("tool.brush", json!({"new": true}));
                        }
                        // picked with the pointer, a drag on the photo draws it (#2311); by keyboard
                        // or a screen reader, it is placed at once and its handles move with the arrows
                        "linear" | "radial" if !resp.by_key() => {
                            let _ = app.run(&format!("tool.{kind}"), json!({"draw": true}));
                        }
                        "linear" | "radial" => {
                            let _ = app.run(&format!("tool.{kind}"), json!({}));
                        }
                        k => {
                            let _ = app.run("mask.add", json!({"kind": k}));
                        }
                    }
                }
                if i % cols == cols - 1 {
                    ui.end_row();
                }
            }
        });
        ui.advance_cursor_after_rect(tiles.response.rect);
        ui.vertical_centered(|ui| {
            let highlights = text_button(ui, "selectHighlights", crate::i18n::tr("Select Highlights"), false);
            crate::widgets::register_response("maskNew:highlights", highlights.rect, &highlights);
            if highlights.clicked() {
                create(app, ui, "highlights");
            }
        });
        creation_status(app, ui);
    });
    divider(ui);
    // mask list
    egui::Frame::NONE.inner_margin(egui::Margin { left: 16, right: 16, top: 8, bottom: 8 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(egui::RichText::new(crate::i18n::tr("Masks")).font(t.semibold(13.0)).color(t.text_label)).selectable(false));
            let shown = !app.mask_effects_hidden();
            let icon = if shown { Icon::Eye } else { Icon::EyeOff };
            let enabled = app.mask_preview_photo().is_some();
            if icon_button(ui, "maskEffects", icon, vec2(24.0, 24.0), shown, enabled, "Show mask adjustments").clicked()
                && let Err(e) = app.run("view.maskEffects", json!({}))
            {
                app.toast(ui.ctx(), e);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // lit while the overlay is on to stay; a click does what O does
                let on = app.ui.mask_overlay;
                if icon_button(ui, "maskOverlay", Icon::Eye, vec2(24.0, 24.0), on, true, "Show overlay (O)").clicked()
                    && let Err(e) = app.run("view.maskOverlay", json!({}))
                {
                    app.toast(ui.ctx(), e);
                }
                let all = app.ui.mask_overlay_all;
                let all_mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
                let all_base = crate::i18n::tr("Show all overlays");
                let all_tip = match crate::shortcuts::shortcut_of(&app.ui.settings.keymap, "view.maskOverlayAll") {
                    Some(sc) => format!("{all_base} ({})", crate::menubar::shortcut_text(sc, all_mac)),
                    None => all_base.to_string(),
                };
                if icon_button(ui, "maskOverlayAll", Icon::Stack, vec2(24.0, 24.0), all, true, &all_tip).clicked() {
                    app.ui.mask_overlay_all = !all;
                }
            });
        });
        if d.masks.is_empty() {
            ui.label(egui::RichText::new(crate::i18n::tr("No masks yet. Choose a mask type above.")).color(t.text_dim));
        }
        let count = d.masks.len();
        for (index, m) in d.masks.iter().enumerate() {
            let sel = app.session.active_mask == Some(m.id);
            if let Some((rid, name)) = app.ui.renaming_mask.as_mut().filter(|(rid, _)| *rid == m.id) {
                // inline rename: Enter (or leaving the field) commits, Escape cancels
                let rid = *rid;
                let widget = format!("maskRename:{rid}");
                let r = crate::text_field::TextField::singleline(&widget, name).width(f32::INFINITY).select_on_focus(true).show(ui);
                // a field that just appeared takes the keyboard at once
                if !r.editing && r.ending.is_none() {
                    crate::text_field::focus_id(ui.ctx(), r.response.id);
                }
                if r.cancelled() {
                    app.ui.renaming_mask = None;
                } else if r.committed() {
                    let name = name.trim().to_string();
                    app.ui.renaming_mask = None;
                    if !name.is_empty() && name != m.name {
                        let _ = app.run("mask.rename", json!({"id": rid, "name": name}));
                    }
                }
                continue;
            }
            let (_, r) = ui.allocate_space(vec2(ui.available_width(), 30.0));
            let plate = if sel { Fill::new(t.tool_active, t.tool_active, 4.0) } else { Fill::new(t.chrome, t.hover.gamma_multiply(0.7), 4.0) };
            let resp = Hit::new(&format!("mask:{}", m.id), m.name.clone()).fill(plate).selected(sel).show_at(ui, r);
            let icon = m.components.first().map(|c| kind_label(&c.shape).1).unwrap_or(Icon::Mask);
            paint(ui.painter(), Rect::from_min_size(r.min + vec2(8.0, 7.0), vec2(16.0, 16.0)), icon, t.text_label);
            // a long name is cut short (with …) before the eye, the full name on hover
            let color = if m.visible { t.text } else { t.text_disabled };
            let g = one_line(ui.painter(), &m.name, t.font(13.0), color, r.width() - 32.0 - 32.0);
            let elided = g.elided;
            let at = pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0);
            register(ui, format!("maskName:{}", m.id), Rect::from_min_size(at, g.size()));
            ui.painter().galley(at, g, color);
            let resp = if elided { resp.on_hover_text(&m.name) } else { resp };
            // the mask's own row (name, eye, menu) is where its effect is judged, the eye switching it
            // on and off: the pointer on it shows no overlay (a component row under it does)
            // show / hide on hover (and always while hidden)
            // (the pointer test, not `hovered`: over the eye, the row itself no longer counts as hovered)
            if ui.rect_contains_pointer(r) || !m.visible {
                let er = Rect::from_center_size(pos2(r.right() - 16.0, r.center().y), vec2(22.0, 22.0));
                let eye = Hit::new(&format!("maskVisible:{}", m.id), crate::i18n::tr("Show mask")).selected(m.visible).show_at(ui, er);
                paint(
                    ui.painter(),
                    er.shrink(3.0),
                    if m.visible { Icon::Eye } else { Icon::EyeOff },
                    if eye.hovered() { t.text } else { t.text_dim },
                );
                if eye.clicked() {
                    let _ = app.run("mask.visible", json!({"id": m.id}));
                }
            }
            if resp.clicked() {
                let _ = app.run("mask.select", json!({"id": m.id}));
            }
            if resp.double_clicked() {
                app.ui.renaming_mask = Some((m.id, m.name.clone()));
            }
            // (the framework's secondary click and Shift+F10; carrying photos opens nothing)
            if !measuring(ui) && !crate::widgets::carrying(ui.ctx()) {
                Menu::context(m.name.clone(), &resp.response)
                    .id_salt(("mask-context-menu", m.id))
                    .show(ui, |ui, _| mask_menu(app, ui, m.id, &m.name, m.visible, index, count));
            }
            if sel {
                // right under the selected mask: ＋ adds to it, − takes away from it (any mask
                // type; Describe… opens its field here)
                ui.horizontal(|ui| {
                    ui.add_space(30.0);
                    let plus = text_button(ui, &format!("maskPlus:{}", m.id), "+", false).on_hover_text(crate::i18n::tr("Add to this mask"));
                    opener_menu(ui, &plus, ("maskPlus", m.id), "Add to this mask", |ui| component_menu(app, ui, "add", ("maskPlus", m.id)));
                    let minus = text_button(ui, &format!("maskMinus:{}", m.id), "−", false).on_hover_text(crate::i18n::tr("Subtract from this mask"));
                    opener_menu(ui, &minus, ("maskMinus", m.id), "Subtract from this mask", |ui| {
                        component_menu(app, ui, "subtract", ("maskMinus", m.id))
                    });
                });
                describe_field(app, ui, false);
            }
        }
        if !d.masks.is_empty() {
            ui.add_space(6.0);
            overlay_options(app, ui, id);
        }
    });
    let Some(mid) = app.session.active_mask else { return };
    let Some(m) = d.masks.iter().find(|m| m.id == mid).cloned() else { return };
    divider(ui);
    egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 22, top: 8, bottom: 8 }).show(ui, |ui| {
        for (i, c) in m.components.iter().enumerate() {
            let (kind, icon) = kind_label(&c.shape);
            let label = c.name.clone().unwrap_or_else(|| match &c.shape {
                MaskShape::Prompt { text, .. } => format!("“{text}”"),
                _ => menu_label(kind).to_string(),
            });
            let row = ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                paint(ui.painter(), r, icon, t.text_label);
                let op = match c.op {
                    lightcraft_develop::MaskOp::Add => "",
                    lightcraft_develop::MaskOp::Subtract => "− ",
                    lightcraft_develop::MaskOp::Intersect => {
                        // drawn: Inter has no ∩, only the CJK faces do (issue #1950)
                        let (r, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
                        intersect_mark(ui.painter(), r, ui.visuals().text_color());
                        ""
                    }
                };
                if let Some((_, _, name)) = app.ui.renaming_component.as_mut().filter(|(mid, k, _)| *mid == m.id && *k == i) {
                    // inline rename: Enter (or leaving the field) commits, Escape cancels
                    let widget = format!("componentRename:{i}");
                    let r = crate::text_field::TextField::singleline(&widget, name)
                        .width((ui.available_width() - 30.0).max(1.0))
                        .select_on_focus(true)
                        .show(ui);
                    // a field that just appeared takes the keyboard at once
                    if !r.editing && r.ending.is_none() {
                        crate::text_field::focus_id(ui.ctx(), r.response.id);
                    }
                    if r.cancelled() {
                        app.ui.renaming_component = None;
                    } else if r.committed() {
                        let name = name.trim().to_string();
                        app.ui.renaming_component = None;
                        if Some(&name) != c.name.as_ref() {
                            let _ = app.run("mask.component", json!({"id": m.id, "component": i, "action": "rename", "name": name}));
                        }
                    }
                    return;
                }
                // a long name is cut short (with …) before the options button, not past the panel
                let text = format!("{op}{label}{}", if c.invert { crate::i18n::tr(" (inverted)") } else { "" });
                let room = (ui.available_width() - crate::widgets::text_button_size(ui, "…") - ui.spacing().item_spacing.x).max(0.0);
                let ink = ui.visuals().text_color();
                let galley = one_line(ui.painter(), &text, egui::TextStyle::Body.resolve(ui.style()), ink, room);
                let (_, name_rect) = ui.allocate_space(galley.size());
                let resp = Hit::new(&format!("component:{i}"), text.clone()).show_at(ui, name_rect);
                ui.painter().galley(name_rect.min, galley, ink);
                if resp.double_clicked() {
                    app.ui.renaming_component = Some((m.id, i, label.clone()));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let more = text_button_quiet(ui, &format!("componentMenu{i}"), "…", false).on_hover_text(crate::i18n::tr("Component options"));
                    component_row_popup(app, ui, &resp, &more, m.id, i, &label, m.components.len());
                });
            });
            // the pointer on a component's row shows the whole mask's overlay, to see where it is
            if ui.rect_contains_pointer(row.response.rect) {
                app.ui.mask_hover = app.session.active().map(|photo| (photo, m.id));
            }
            range_controls(app, ui, id, m.id, i, &c.shape);
        }
        ui.add_space(6.0);
        // wraps: the five actions are wider than a narrow panel
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            let add = text_button(ui, "maskAddComp", crate::i18n::tr("Add"), false);
            opener_menu(ui, &add, "maskAddComp", "Add", |ui| component_menu(app, ui, "add", "maskAddComp"));
            let sub = text_button(ui, "maskSubComp", crate::i18n::tr("Subtract"), false);
            opener_menu(ui, &sub, "maskSubComp", "Subtract", |ui| component_menu(app, ui, "subtract", "maskSubComp"));
            let int = text_button(ui, "maskIntComp", crate::i18n::tr("Intersect"), false);
            opener_menu(ui, &int, "maskIntComp", "Intersect", |ui| component_menu(app, ui, "intersect", "maskIntComp"));
            if text_button(ui, "maskInvert", crate::i18n::tr("Invert"), m.invert).clicked() {
                let _ = app.run("mask.invert", json!({}));
            }
            if icon_button(ui, "maskDelete", Icon::Trash, vec2(26.0, 24.0), false, true, "Delete mask").clicked() {
                delete_mask(app, None);
            }
        });
    });
    if app.ui.tool == "brush" {
        divider(ui);
        brush_settings(app, ui, id);
    }
    divider(ui);
    super::mask_effects::effect_row(app, ui, &m);
    if let Some(model) = adapter::adjustments(app, id, Some(m.id)) {
        let text = adapter::words(ui.ctx());
        let open = !app.ui.section_folded("maskLensBlur");
        let mut light = |ui: &mut egui::Ui| super::edit::mask_light(app, ui, &m);
        let shown = view::classic_adjustments(ui, &model, open, false, &text, &mut light);
        adapter::note_focus(ui.ctx(), shown.focus);
        if !measuring(ui) {
            adapter::apply_adjustments(app, ui.ctx(), shown.actions);
        }
    }
}

pub(super) fn panel(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, secondary: bool) {
    let d = app.session.develop_of(id).unwrap_or_default();
    if !secondary {
        workbench::browser(app, ui, id, &d, false);
        divider(ui);
    }
    workbench::title(app, ui, id, d.masks.iter().find(|m| Some(m.id) == app.session.active_mask));
    let Some(mid) = app.session.active_mask else { return };
    let Some(m) = d.masks.iter().find(|m| m.id == mid).cloned() else { return };
    divider(ui);
    super::mask_effects::effect_row(app, ui, &m);
    let Some(model) = adapter::adjustments(app, id, Some(m.id)) else { return };
    let text = adapter::words(ui.ctx());
    let ctx = ui.ctx().clone();
    let options = crate::widgets::text_field::options(&ctx);
    let workspace = app.ui.presentation().workspace_controls;
    let mut nudge = |ui: &mut egui::Ui, control: &str, enabled: bool, input: &mut lightcraft_workspace_api::edit::Input| {
        crate::widgets::take_workspace_nudge(ui, control, enabled, input);
    };
    let amount = view::workbench_amount(ui, &model, &text, options, &mut nudge);
    show_adjustments(app, ui, amount);
    let sections = {
        let mut light = |ui: &mut egui::Ui| super::edit::mask_light(app, ui, &m);
        view::workbench_sections(ui, &model, &text, options, workspace, &mut nudge, &mut light)
    };
    show_adjustments(app, ui, sections);
    let refine = view::workbench_refine(ui, &model, &text);
    show_adjustments(app, ui, refine);
    divider(ui);
    let open = !app.ui.section_folded("maskLensBlur");
    let lens = view::lens_blur_block(ui, &model, open, workspace, &text);
    show_adjustments(app, ui, lens);
    ui.add_space(30.0);
}

/// Translate fixed action labels, but never mutate or translate user-entered mask names.
fn menu_label(source: &str) -> &str {
    crate::i18n::tr(source)
}

/// One row of a framework menu: whether it ran this pass (a click, Enter or Space). A row runs
/// nothing while the menu is only being measured, and the names it publishes are `maskMenu:{key}`.
fn menu_run(ui: &mut egui::Ui, scope: impl std::hash::Hash + std::fmt::Debug, key: &str, label: &str, enabled: bool) -> bool {
    let enabled = enabled && ui.is_enabled();
    let shown = MenuItem::new(menu_label(label).to_owned()).id_salt(("mask-menu", scope, key)).enabled(enabled).show(ui);
    if measuring(ui) {
        return false;
    }
    crate::widgets::register_response(format!("maskMenu:{key}"), shown.response.rect, &shown.response);
    enabled && shown.ran
}

/// The right-click menu of a mask in the Masks list.
fn mask_menu(app: &mut LightcraftApp, ui: &mut egui::Ui, id: u32, name: &str, visible: bool, index: usize, count: usize) {
    use craft::ui::display::Divider;
    let mut run = |ui: &mut egui::Ui, key: &str, label: &str, enabled: bool, cmd: &str, p: serde_json::Value| {
        if menu_run(ui, id, key, label, enabled) {
            let _ = app.run(cmd, p);
        }
    };
    run(ui, "duplicate", "Duplicate Mask", true, "mask.duplicate", json!({"id": id}));
    run(ui, "duplicateInvert", "Duplicate and Invert Mask", true, "mask.duplicate", json!({"id": id, "invert": true}));
    run(ui, "invert", "Invert Mask", true, "mask.invert", json!({"id": id}));
    run(ui, "visible", if visible { "Hide Mask" } else { "Show Mask" }, true, "mask.visible", json!({"id": id}));
    Divider::horizontal().show(ui);
    run(ui, "moveUp", "Move Up", index > 0, "mask.move", json!({"id": id, "delta": -1}));
    run(ui, "moveDown", "Move Down", index + 1 < count, "mask.move", json!({"id": id, "delta": 1}));
    Divider::horizontal().show(ui);
    if menu_run(ui, id, "rename", "Rename…", true) {
        app.ui.renaming_mask = Some((id, name.to_string()));
    }
    if menu_run(ui, id, "delete", "Delete Mask", true) {
        delete_mask(app, Some(id));
    }
}

/// Overlay colours offered as swatches (the colour of the selected one is used for the tint).
pub const OVERLAY_COLORS: [[u8; 3]; 5] = [[230, 30, 40], [40, 200, 70], [40, 110, 240], [250, 210, 30], [255, 255, 255]];
/// The names of [`OVERLAY_COLORS`], in the same order (View ▸ Mask Overlay lists them).
pub const OVERLAY_COLOR_NAMES: [&str; 5] = ["Red", "Green", "Blue", "Yellow", "White"];

fn show_adjustments(app: &mut LightcraftApp, ui: &egui::Ui, shown: view::Emitted<AdjustmentAction>) {
    adapter::note_focus(ui.ctx(), shown.focus);
    if !measuring(ui) {
        adapter::apply_adjustments(app, ui.ctx(), shown.actions);
    }
}

/// How the selected mask is shown: overlay mode, colour, opacity and pins.
fn overlay_options(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let Some(model) = adapter::overlay(app, id) else { return };
    let text = adapter::words(ui.ctx());
    let actions = {
        let mut pins_extra = |ui: &mut egui::Ui| super::right::tool_overlay_options(app, ui);
        let shown = view::classic(ui, &model, &text, &mut pins_extra);
        adapter::note_focus(ui.ctx(), shown.focus);
        shown.actions
    };
    if !measuring(ui) {
        adapter::apply_overlay(app, ui.ctx(), actions);
    }
}

#[cfg(test)]
#[path = "mask_overlay_options_flow_tests.rs"]
mod mask_overlay_options_flow_tests;

/// Controls for a range component: luminance/depth bars, colour samples, object bounds or edge.
fn range_controls(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, mid: u32, comp: usize, shape: &MaskShape) {
    if let MaskShape::People { parts, seg: Some(_), .. } = shape
        && parts.is_empty()
    {
        ui.menu_button(crate::i18n::tr("Intersect with part"), |ui| {
            for &(key, label, _) in lightcraft_engine::cmd::PERSON_PARTS {
                if ui.button(crate::i18n::tr(label)).clicked() {
                    ui.close();
                    if let Err(e) = app.run_typed("mask.addComponent", json!({"kind":"people","part":key,"op":"intersect"})) {
                        app.ai_error(ui.ctx(), e, None);
                    }
                }
            }
        });
        return;
    }
    let Some(model) = adapter::adjustments(app, id, Some(mid)) else { return };
    let range = RangeUi {
        color_picking: app.ui.tool == "colorRange",
        luminance_map: app.ui.mask_overlay && app.ui.mask_overlay_mode == "colorOnBw",
        depth_map: false,
        workspace: app.ui.presentation().workspace_controls,
    };
    let text = adapter::words(ui.ctx());
    let shown = view::range_controls(ui, &model, comp, range, &text);
    show_adjustments(app, ui, shown);
}

#[cfg(test)]
#[path = "mask_range_controls_flow_tests.rs"]
mod mask_range_controls_flow_tests;

#[derive(Clone, Copy, PartialEq, Eq)]
struct ComponentMenuTarget {
    library: u64,
    photo: Option<PhotoId>,
    revision: u64,
    mask: u32,
    component: usize,
}

impl ComponentMenuTarget {
    fn current(app: &LightcraftApp, mask: u32, component: usize) -> Self {
        Self { library: app.session.library_generation(), photo: app.session.active(), revision: app.session.catalog.revision, mask, component }
    }
    fn live(self, app: &LightcraftApp) -> bool {
        self == Self::current(app, self.mask, self.component)
            && app.session.active_mask == Some(self.mask)
            && self
                .photo
                .and_then(|id| app.session.develop_of(id))
                .is_some_and(|d| d.masks.iter().any(|m| m.id == self.mask && m.components.get(self.component).is_some()))
    }
    fn key(self) -> (u64, Option<PhotoId>, u64, u32, usize) {
        (self.library, self.photo, self.revision, self.mask, self.component)
    }
}

enum ComponentRowAction {
    Command(serde_json::Value),
    Rename,
}

#[allow(clippy::too_many_arguments)]
fn component_row_popup(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    row: &egui::Response,
    more: &egui::Response,
    mask: u32,
    k: usize,
    label: &str,
    count: usize,
) {
    use craft::ui::contract::{Props as _, ShowContainer as _, Trigger};
    if ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx()) {
        return;
    }
    let target = ComponentMenuTarget::current(app, mask, k);
    if row.secondary_clicked() && crate::widgets::carrying(ui.ctx()) {
        return;
    }
    let owner_key = ui.scope_id().with(("mask-component-captured-owner", row.id, more.id));
    let mut captured = ui.data(|d| d.get_temp::<ComponentMenuTarget>(owner_key)).unwrap_or(target);
    let interactive = captured == target && captured.live(app);
    let mut pending = None;
    let mut targets = Vec::new();
    let mut body_layer = None;
    // Keep SDK-owned opener state: an explicit false open binding bypasses opener triggers.
    // This id belongs to the opener slot, not the target currently occupying that row.
    let shown = craft::ui::menu::Menu::context(crate::i18n::tr("Component options"), row)
        .opened_by(more, Trigger::Click)
        .id_salt(("mask-component-menu", row.id, more.id))
        .show(ui, |ui, menu| {
            if !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx()) {
                body_layer = Some(ui.layer_id());
            }
            ui.add_enabled_ui(interactive, |ui| {
                pending = component_row_menu(app, ui, captured, label, count, &mut targets);
            });
            if pending.is_some() {
                menu.request_close();
            }
        });
    let opening = craft::ui::runtime::overlay::opening(ui.ctx(), shown.output.response.id);
    let active = body_layer.and_then(|layer| egui::AreaState::load(ui.ctx(), layer.id)).is_some_and(|state| state.interactable);
    if opening && body_layer.is_some() {
        // Only the SDK's genuine open transition establishes a new document owner.
        captured = target;
        ui.data_mut(|d| d.insert_temp(owner_key, captured));
    } else if !interactive && active {
        craft::ui::runtime::overlay::request_close(ui.ctx(), shown.output.response.id, craft::ui::runtime::overlay::CloseReason::Requested);
    }
    #[cfg(test)]
    {
        let receipt = format!(
            "pass={} context_clicked={} options_pressed={} options_clicked={} body={body_layer:?} sdk_id={:?} opening={opening} active={active} interactive={interactive} captured={:?} target={:?}",
            ui.ctx().cumulative_pass_nr(),
            row.secondary_clicked(),
            more.is_pointer_button_down_on(),
            more.clicked(),
            shown.output.response.id,
            captured.key(),
            target.key()
        );
        ui.data_mut(|d| d.insert_temp(egui::Id::unique(("mask-component-opener-diagnostic", mask, k)), receipt));
    }

    // A closing/fading body may still paint. Only CURRENT interactable real layers publish
    // automation or app effects; query after the menu has updated its AreaState.
    for (name, response) in targets {
        if interactive && egui::AreaState::load(ui.ctx(), response.layer_id.id).is_some_and(|state| state.interactable) {
            crate::widgets::register_response(name, response.rect, &response);
        }
    }
    if let Some((action, layer)) = pending
        && ui.is_enabled()
        && interactive
        && !opening
        && captured.live(app)
        && egui::AreaState::load(ui.ctx(), layer.id).is_some_and(|state| state.interactable)
    {
        match action {
            ComponentRowAction::Command(p) => {
                let _ = app.run("mask.component", p);
            }
            ComponentRowAction::Rename => {
                app.ui.renaming_component = Some((mask, k, label.to_owned()));
            }
        }
    }
}

fn component_action(ui: &mut egui::Ui, target: ComponentMenuTarget, key: &str, text: &str, targets: &mut Vec<(String, egui::Response)>) -> bool {
    let (mask, k) = (target.mask, target.component);
    use craft::ui::contract::{Props as _, Show as _};
    let out = craft::ui::menu::MenuItem::new(menu_label(text).to_owned())
        .id_salt(("mask-component-action", target.key(), key))
        .enabled(ui.is_enabled())
        .show(ui);
    if ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx()) {
        return false;
    }
    let ran = ui.is_enabled() && out.ran;
    targets.push((format!("maskComponent:{mask}:{k}:{key}"), out.response));
    ran
}

/// The right-click / "…" action body. The host owns lifetime, target identity and dispatch.
fn component_row_menu(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    target: ComponentMenuTarget,
    label: &str,
    count: usize,
    targets: &mut Vec<(String, egui::Response)>,
) -> Option<(ComponentRowAction, egui::LayerId)> {
    use craft::ui::display::Divider;
    let (mask, k) = (target.mask, target.component);
    let mut action = None;
    for (key, text) in
        [("invert", crate::i18n::tr("Invert").to_owned()), ("duplicate", crate::i18n::tr_format!("Duplicate \"{label}\"", label = label))]
    {
        if component_action(ui, target, key, &text, targets) {
            action = Some((ComponentRowAction::Command(json!({"id":mask,"component":k,"action":key})), ui.layer_id()));
        }
    }
    if k > 0 {
        let head = Menu::submenu_row_enabled(ui, crate::i18n::tr("Mode"), ui.is_enabled(), |ui, _| {
            for (op, text) in [("add", "Add"), ("subtract", "Subtract"), ("intersect", "Intersect")] {
                if component_action(ui, target, op, text, targets) {
                    action = Some((ComponentRowAction::Command(json!({"id":mask,"component":k,"action":"op","op":op})), ui.layer_id()));
                }
            }
        });
        if !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx()) {
            targets.push((format!("maskComponent:{mask}:{k}:mode"), head.response));
        }
    }
    // Keep the existing component-creation menus and their model/download policy unchanged.
    for (label, op) in [("Intersect with", "intersect"), ("Subtract", "subtract")] {
        Menu::submenu_row_enabled(ui, crate::i18n::tr(label), ui.is_enabled(), |ui, _| {
            component_menu(app, ui, op, ("mask-component-row", op, target.key()))
        });
    }
    Divider::horizontal().show(ui);
    if component_action(ui, target, "rename", crate::i18n::tr("Rename…"), targets) {
        action = Some((ComponentRowAction::Rename, ui.layer_id()));
    }
    let del = if count == 1 {
        crate::i18n::tr_format!("Delete \"{label}\" (and the mask)", label = label)
    } else {
        crate::i18n::tr_format!("Delete \"{label}\"", label = label)
    };
    if component_action(ui, target, "delete", &del, targets) {
        action = Some((ComponentRowAction::Command(json!({"id":mask,"component":k,"action":"delete"})), ui.layer_id()));
    }
    action
}

/// Whether the SAM 3 model is missing in a build that could use it: then the download is
/// offered (with `then` to start afterwards) instead of starting an AI mask.
fn needs_model(app: &mut LightcraftApp, kind: &str, op: &str) -> bool {
    let seg = &app.session.segmenter;
    let missing = lightcraft_engine::segment::Segmenter::AVAILABLE && seg.remote_endpoint().is_none() && seg.dir.is_some() && !seg.installed();
    if missing {
        app.offer_sam_download(Some((kind, op)));
    }
    missing
}

/// Start an Object selection (SAM 3 clicks): a new mask, or a component of the selected one
/// combined by `op`; the photo is analyzed meanwhile (in the background).
pub(crate) fn start_object(app: &mut LightcraftApp, ctx: &egui::Context, op: &str) {
    if needs_model(app, "object", op) {
        return;
    }
    let r = if op == "new" {
        app.run_typed("mask.add", json!({"kind": "object"}))
    } else {
        app.run_typed("mask.addComponent", json!({"op": op, "kind": "object"}))
    };
    match r {
        Ok(_) => {
            app.ui.tool = "object".into();
            app.toast(ctx, crate::i18n::tr("Click or drag a rectangle around an object · ⌥-click to exclude"));
        }
        Err(e) => app.ai_error(ctx, e, Some(("object", op))),
    }
}

/// Start an AI mask of `kind` (object|prompt) combined by `op` (new|add|subtract|intersect),
/// after the model was installed.
pub(crate) fn begin_ai(app: &mut LightcraftApp, kind: &str, op: &str) -> Result<serde_json::Value, String> {
    match kind {
        "findPeople" => app.run("mask.findPeople", json!({})),
        "people" => {
            if op == "new" {
                app.run("mask.add", json!({"kind":"people"}))
            } else {
                app.run("mask.addComponent", json!({"kind":"people","op":op}))
            }
        }
        "object" => {
            let r = if op == "new" {
                app.run("mask.add", json!({"kind": "object"}))
            } else {
                app.run("mask.addComponent", json!({"op": op, "kind": "object"}))
            }?;
            app.ui.tool = "object".into();
            Ok(r)
        }
        _ => {
            app.ui.describe = Some((op.to_string(), String::new()));
            Ok(serde_json::Value::Null)
        }
    }
}

/// Open the Describe field (a new mask, or a component combined by `op`).
pub(crate) fn start_describe(app: &mut LightcraftApp, op: &str) {
    if needs_model(app, "prompt", op) {
        return;
    }
    app.ui.describe = Some((op.to_string(), String::new()));
}

/// The SAM model's download, `width` wide. The label is a percentage once the size is known and
/// just the model's name before, so the bar keeps its height and its accessible name.
pub(crate) fn sam_download_bar(ui: &mut egui::Ui, done: u64, total: u64, width: f32) -> egui::Response {
    let fraction = crate::progress::fraction_of(done, total);
    let label = match fraction {
        Some(f) => format!("SAM 3: {} %", crate::progress::percent(f)),
        None => "SAM 3".to_string(),
    };
    crate::progress::Progress::new(fraction).label(label).width(width).widget("maskSamProgress").show(ui)
}

/// Whether the segmenter has work (loading, analyzing, a request, a detail pass running or waiting
/// to start): nothing new starts then.
fn segmenter_working(analyzing: bool, busy: bool, detail_busy: bool, detail_due: bool) -> bool {
    analyzing || busy || detail_busy || detail_due
}

/// Enter in the Describe field is the Select button: it starts nothing while the segmenter works.
fn enter_submits(working: bool, lost_focus: bool, enter_pressed: bool) -> bool {
    !working && lost_focus && enter_pressed
}

/// The Describe field: type what to select ("sky", "the red car") and press Return.
fn describe_field(app: &mut LightcraftApp, ui: &mut egui::Ui, new_mask: bool) {
    use craft::ui::buttons::Button;
    let Some((op, mut text)) = app.ui.describe.clone() else { return };
    // a new mask's field sits under the tiles; one that combines, under the selected mask
    if (op == "new") != new_mask {
        return;
    }
    ui.add_space(8.0);
    let prompt = match op.as_str() {
        "subtract" => "Describe what to leave out",
        "intersect" => "Describe what to keep",
        _ => "Describe what to select",
    };
    ui.label(crate::i18n::tr(prompt));
    let mut submit = false;
    let mut cancelled = false;
    // the (translated) Select button is placed first, at the right; the field takes what is left
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 24.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let seg = &app.session.segmenter;
        let working = segmenter_working(seg.analyzing(), seg.busy(), seg.detail_busy(), app.ui.detail_due.is_some());
        let go = Button::new(crate::i18n::tr("Select").to_owned())
            .id(egui::Id::unique("button:maskDescribeGo"))
            .size(craft::theme::ControlSize::Sm)
            .loading(working)
            .show(ui);
        if !measuring(ui) {
            crate::widgets::register_response("button:maskDescribeGo", go.response.rect, &go.response);
            if ui.is_enabled() && go.clicked() {
                submit = true;
            }
        }
        let r = crate::text_field::TextField::singleline("maskDescribe", &mut text)
            .hint(crate::i18n::tr("e.g. sky · the red car · car, road"))
            .width(ui.available_width())
            .show(ui);
        if !r.editing && r.ending.is_none() && text.is_empty() {
            crate::text_field::focus_id(ui.ctx(), r.response.id);
        }
        // Enter is the Select button: nothing starts while the segmenter is working
        if enter_submits(working, r.ending.is_some(), r.ending == Some(crate::text_field::Ending::Return)) {
            submit = true;
        }
        cancelled = r.cancelled();
    });
    if cancelled || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.ui.describe = None;
        return;
    }
    app.ui.describe = Some((op.clone(), text.clone()));
    if submit && !text.trim().is_empty() {
        let r = if op == "new" {
            app.run_typed("mask.add", json!({"kind": "prompt", "text": text}))
        } else {
            app.run_typed("mask.addComponent", json!({"op": op, "kind": "prompt", "text": text}))
        };
        match r {
            // the mask appears when the model has found it (a detail pass follows)
            Ok(_) => app.ui.describe = None,
            Err(e) => app.ai_error(ui.ctx(), e, Some(("prompt", op.as_str()))),
        }
    }
}

fn start_people(app: &mut LightcraftApp, ui: &egui::Ui, op: &str) {
    let result = if op == "new" {
        app.run_typed("mask.add", json!({"kind":"people"}))
    } else {
        app.run_typed("mask.addComponent", json!({"kind":"people","op":op}))
    };
    if let Err(e) = result {
        app.ai_error(ui.ctx(), e, Some(("people", op)));
    }
}

fn add_component(app: &mut LightcraftApp, ui: &egui::Ui, op: &str, kind: &str) {
    match kind {
        "highlights" => return highlights::start(app, ui, op),
        "people" => return start_people(app, ui, op),
        "object" => return start_object(app, ui.ctx(), op),
        "prompt" => return start_describe(app, op),
        _ => {}
    }
    let result = if kind == "brush" { app.run("tool.brush", json!({"op":op})) } else { app.run("mask.addComponent", json!({"op":op,"kind":kind})) };
    if let Err(e) = result {
        app.toast_error(ui.ctx(), e);
    } else if app.ui.presentation().workspace_controls
        && let Some(d) = app.session.active().and_then(|id| app.session.develop_of(id))
        && let Some(m) = d.masks.iter().find(|m| Some(m.id) == app.session.active_mask)
        && let Some((i, c)) = m.components.iter().enumerate().next_back()
    {
        focus(app, m.id, i, &c.shape);
        if matches!(kind, "linear" | "radial") {
            app.ui.tool = kind.into();
        }
        if kind == "colorRange" {
            app.toast(ui.ctx(), crate::i18n::tr("Click the photo to pick a colour · ⇧-click adds more"));
        }
    }
}

fn opener_menu(
    ui: &mut egui::Ui,
    opener: &crate::widgets::TextButtonOutput,
    key: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    mut body: impl FnMut(&mut egui::Ui),
) {
    use craft::ui::contract::{Bind, Trigger};
    if measuring(ui) {
        return;
    }
    // The open state lives here, a pass at a time: a menu whose opener stops drawing closes.
    let pass = ui.ctx().cumulative_pass_nr();
    let open_id = opener.response.id.with("mask-opener-menu-open");
    let mut open = ui
        .data(|d| d.get_temp::<(u64, bool)>(open_id))
        .filter(|(last, _)| *last == pass || last.saturating_add(1) == pass)
        .is_some_and(|(_, open)| open);
    // Escape closes it while the keyboard is still on the button, outside the menu: a long press opens it there, and
    // the button has no use for the Escape the runtime hands it.
    let opener_id = opener.response.id;
    // The button's own activation (pointer, long release, keyboard) toggles it; Manual, as the presets menu does, so
    // the menu's pointer trigger does not toggle it a second time.
    if opener.clicked() {
        open = !open;
    }
    let layer_id = open_id.with("layer");
    let menu_layer = ui.data(|d| d.get_temp::<egui::LayerId>(layer_id));
    Menu::new(crate::i18n::tr(label).to_owned())
        .id_salt(("mask-opener-menu", key))
        .opened_by(&opener.response, Trigger::Manual)
        .open(Bind::bound(&mut open))
        .show(ui, |ui, _| {
            // the rows' layer, so a later Escape on a row is known to be this menu's
            if !measuring(ui) {
                ui.data_mut(|d| d.insert_temp(layer_id, ui.layer_id()));
            }
            body(ui)
        });
    // after the menu, which takes the Escape it handles itself: one left untaken closes it (next pass)
    if open && crate::shortcuts::opener_menu_escape(ui.ctx(), opener_id, menu_layer) {
        open = false;
    }
    ui.data_mut(|d| {
        if open {
            d.insert_temp(open_id, (pass, true));
        } else {
            d.remove::<(u64, bool)>(open_id);
        }
    });
}

/// The choices of a component menu: Object, Describe… and the shapes. `scope` tells this menu's
/// rows from those of the other menus with the same `op`.
fn component_menu(app: &mut LightcraftApp, ui: &mut egui::Ui, op: &str, scope: impl std::hash::Hash + std::fmt::Debug + Copy) {
    // (whether the row ran, and whether a primary pointer click ran it)
    let run = |ui: &mut egui::Ui, kind: &str, label: &str| -> (bool, bool) {
        let enabled = ui.is_enabled();
        let shown = MenuItem::new(label.to_owned()).id_salt(("mask-comp", scope, op, kind)).enabled(enabled).show(ui);
        if measuring(ui) {
            return (false, false);
        }
        // (a menu fading out after it closed publishes nothing)
        if crate::widgets::on_live_layer(&shown.response) {
            crate::widgets::register_response(format!("maskComp:{op}:{kind}"), shown.response.rect, &shown.response);
        }
        (enabled && shown.ran, crate::widgets::pointer_clicked(&shown.response))
    };
    if app.ui.presentation().workspace_controls {
        workbench::component_picker(app, ui, op);
        return;
    }
    let item = |ui: &mut egui::Ui, kind: &str, label: &str| run(ui, kind, label).0;
    if lightcraft_engine::segment::Segmenter::AVAILABLE && item(ui, "object", crate::i18n::tr("Object")) {
        start_object(app, ui.ctx(), op);
    }
    if lightcraft_engine::segment::Segmenter::AVAILABLE && item(ui, "prompt", crate::i18n::tr("Describe…")) {
        start_describe(app, op);
    }
    for (kind, label) in [
        ("brush", "Brush"),
        ("linear", "Linear Gradient"),
        ("radial", "Radial Gradient"),
        ("sky", "Sky"),
        ("subject", "Subject"),
        ("luminanceRange", "Luminance Range"),
        ("people", "People"),
        ("highlights", "Select Highlights"),
    ] {
        // painting only adds or erases
        if kind == "brush" && op == "intersect" {
            continue;
        }
        let (ran, by_pointer) = run(ui, kind, menu_label(label));
        if ran {
            if kind == "brush" {
                let _ = app.run("tool.brush", json!({"op": op}));
            } else if matches!(kind, "linear" | "radial") && by_pointer {
                // drawn by dragging on the photo, as from Create New Mask
                let _ = app.run(&format!("tool.{kind}"), json!({"op": op, "draw": true}));
            } else {
                // placed at once (from the keyboard): a gradient tool picked before is put down,
                // or the next drag on the photo would draw another component
                if crate::panels::detail::gradient_tool(&app.ui.tool).is_some() {
                    app.ui.tool.clear();
                }
                let _ = app.run("mask.addComponent", json!({"op": op, "kind": kind}));
            }
        }
    }
}

/// The brush's Add / Erase, Auto Mask, Pen Pressure and its Size, Feather, Flow and Density sliders.
fn brush_settings(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let Some(model) = adapter::brush(app, id) else { return };
    let text = adapter::words(ui.ctx());
    let shown = view::settings(ui, &model, &text);
    adapter::note_focus(ui.ctx(), shown.focus);
    if !measuring(ui) {
        adapter::apply_brush(app, ui.ctx(), shown.actions);
    }
}

/// Deletes mask `id` of the active photo (`None`: the active mask). A deleted mask's id is free for the next new
/// one, so whether O hid its overlay goes with it.
pub(crate) fn delete_mask(app: &mut LightcraftApp, id: Option<u32>) {
    let (photo, target) = (app.session.active(), id.or(app.session.active_mask));
    let params = id.map_or_else(|| json!({}), |id| json!({"id": id}));
    if app.run("mask.delete", params).is_ok()
        && let (Some(photo), Some(target)) = (photo, target)
    {
        app.ui.mask_overlay_hidden.retain(|k| *k != (photo, target));
    }
}

/// Forgets that O hid the overlay of a mask that no longer exists (undone, stepped back in the history, replaced by
/// pasted settings): its id goes to the next new mask, which must not start hidden.
pub(crate) fn forget_missing_overlays(app: &mut LightcraftApp) {
    let session = &app.session;
    app.ui.mask_overlay_hidden.retain(|(photo, id)| session.develop_of(*photo).is_some_and(|d| d.masks.iter().any(|m| m.id == *id)));
}

/// The ∩ in front of an intersecting mask component: two legs joined by a half circle, as tall as
/// a lowercase letter.
fn intersect_mark(painter: &egui::Painter, rect: Rect, color: egui::Color32) {
    let (c, r) = (rect.center(), 3.0);
    let mut points = vec![pos2(c.x - r, c.y + 4.0)];
    points.extend((0..=8).map(|i| {
        let a = std::f32::consts::PI * (1.0 + i as f32 / 8.0);
        pos2(c.x + r * a.cos(), c.y - 0.5 + r * a.sin())
    }));
    points.push(pos2(c.x + r, c.y + 4.0));
    painter.add(egui::Shape::line(points, Stroke::new(1.2, color)));
}

#[cfg(test)]
#[path = "mask_brush_settings_flow_tests.rs"]
mod mask_brush_settings_flow_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_detail_pass_counts_as_the_segmenter_working() {
        assert!(segmenter_working(false, false, true, false));
        assert!(segmenter_working(true, false, false, false));
        assert!(segmenter_working(false, true, false, false));
        assert!(!segmenter_working(false, false, false, false));
    }

    #[test]
    fn a_pending_detail_pass_counts_as_the_segmenter_working() {
        // a new prompt finishing before it starts would replace its target, and that mask never refines
        assert!(segmenter_working(false, false, false, true));
    }

    #[test]
    fn enter_in_the_describe_field_starts_nothing_while_the_segmenter_works() {
        assert!(enter_submits(false, true, true));
        assert!(!enter_submits(true, true, true));
        assert!(!enter_submits(false, false, true));
        assert!(!enter_submits(false, true, false));
    }

    /// The grid keeps four 52 pt tiles when the labels fit, and gives a long (translated) label
    /// room by dropping a column rather than drawing it past its tile.
    #[test]
    fn tile_labels_get_the_room_they_need() {
        let short = |size: f32| size * 4.0; // "Luminance"-ish: 42 pt at 10.5
        let long = |size: f32| size * 5.6; // "Background"/"Hintergrund": 59 pt at 10.5, 53 at 9.5
        assert_eq!(tile_layout(224.0, short), (4, 51.0, 10.5));
        // too wide for four at either size: three tiles, wider than 52 so the label fits
        let (n, w, size) = tile_layout(224.0, long);
        assert_eq!((n, size), (3, 10.5));
        assert!(w >= long(10.5) + 2.0 * TILE_PAD && w <= (224.0 - 2.0 * TILE_GAP) / 3.0, "{w}");
        // a smaller label keeps a column: 9.5 pt fits where 10.5 doesn't
        let mid = |size: f32| size * 4.6; // 48.3 at 10.5, 43.7 at 9.5
        assert_eq!(tile_layout(224.0, mid), (4, 51.0, 9.5));
        // a wide panel: tiles stay 52 pt (or as wide as the label)
        assert_eq!(tile_layout(474.0, short).0, 4);
        assert_eq!(tile_layout(474.0, short).1, TILE);
        // far too narrow for any label: two tiles (labels cut short), never a negative width
        let (n, w, _) = tile_layout(60.0, long);
        assert_eq!(n, 2);
        assert!(w >= 24.0);
        assert_eq!(tile_layout(f32::NAN, long).0, 2);
    }
}

#[cfg(test)]
#[path = "mask_component_actions_flow_tests.rs"]
mod mask_component_actions_flow_tests;

#[cfg(test)]
#[path = "mask_local_consumer_flow_tests.rs"]
mod mask_local_consumer_flow_tests;

fn workspace_component_row_menu(app: &mut LightcraftApp, ui: &mut egui::Ui, mask: u32, k: usize, label: &str, count: usize) {
    let mut run = |ui: &mut egui::Ui, text: &str, p: serde_json::Value| {
        if ui.button(menu_label(text)).clicked() {
            let mut p = p;
            p["id"] = json!(mask);
            p["component"] = json!(k);
            let _ = app.run("mask.component", p);
            ui.close();
        }
    };
    run(ui, "Invert", json!({"action": "invert"}));
    run(ui, &crate::i18n::tr_format!("Duplicate \"{label}\"", label = label), json!({"action": "duplicate"}));
    if k > 0 {
        crate::widgets::menu_button(ui, crate::i18n::tr("Mode"), |ui| {
            for (op, text) in [("add", "Add"), ("subtract", "Subtract"), ("intersect", "Intersect")] {
                run(ui, text, json!({"action": "op", "op": op}));
            }
        });
    }
    crate::widgets::menu_button(ui, crate::i18n::tr("Intersect with"), |ui| component_menu(app, ui, "intersect", ("intersect", mask, k)));
    crate::widgets::menu_button(ui, crate::i18n::tr("Subtract"), |ui| component_menu(app, ui, "subtract", ("subtract", mask, k)));
    ui.separator();
    if ui.button(crate::i18n::tr("Rename…")).clicked() {
        app.ui.renaming_component = Some((mask, k, label.to_string()));
        ui.close();
    }
    let del = if count == 1 {
        crate::i18n::tr_format!("Delete \"{label}\" (and the mask)", label = label)
    } else {
        crate::i18n::tr_format!("Delete \"{label}\"", label = label)
    };
    if ui.button(del).clicked() {
        let _ = app.run("mask.component", json!({"id": mask, "component": k, "action": "delete"}));
        ui.close();
    }
}
