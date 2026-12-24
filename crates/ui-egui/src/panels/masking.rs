//! The Masking panel host: adapters, registered-command dispatch and compatibility helpers.
//!
//! The Masking views live in `lightcraft-workspace-ui`; the models and command mapping live in
//! `lightcraft-workspace-api` and `lightcraft-workspace-runtime`. This module keeps the installed
//! app's state, preview textures, model download dialog and existing entry points.

use egui::Rect;
use lightcraft_catalog::PhotoId;
use lightcraft_develop::{ControlSpec, LocalAdjustments, MaskShape, Section, Track};
use lightcraft_workspace_api::masking::{AdjustmentAction, Combine, DescribeDraft, RangeUi};
use lightcraft_workspace_ui::masking as view;
use serde_json::json;

use crate::LightcraftApp;
use crate::widgets::divider;

#[path = "mask_controls.rs"]
pub(in crate::panels) mod controls;
use controls::measuring;

impl LightcraftApp {
    pub(crate) fn mask_preview_photo(&self) -> Option<&lightcraft_catalog::Photo> {
        if self.ui.view != crate::state::ViewMode::Detail || self.ui.right != crate::state::RightPanel::Masking || self.ui.fullscreen {
            return None;
        }
        self.runtime().session().catalog.photo(self.runtime().active_photo_id()?).filter(|photo| !photo.develop.masks.is_empty()).map(AsRef::as_ref)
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

/// Overlay colours offered as swatches (the colour of the selected one is used for the tint).
pub use lightcraft_workspace_api::masking::{OVERLAY_COLOR_NAMES, OVERLAY_COLORS};

#[cfg(test)]
const TILE: f32 = view::TILE;
#[cfg(test)]
const TILE_GAP: f32 = view::TILE_GAP;
/// Room left and right of a tile's label.
#[cfg(test)]
const TILE_PAD: f32 = view::TILE_PAD;

#[cfg(test)]
fn tile_layout(width: f32, label: impl Fn(f32) -> f32) -> (usize, f32, f32) {
    view::tile_layout(width, label)
}

/// Whether the segmenter has work (loading, analyzing, a request, a detail pass running or waiting
/// to start): nothing new starts then.
#[cfg(test)]
fn segmenter_working(analyzing: bool, busy: bool, detail_busy: bool, detail_due: bool) -> bool {
    view::segmenter_working(analyzing, busy, detail_busy, detail_due)
}

/// Enter in the Describe field is the Select button: it starts nothing while the segmenter works.
#[cfg(test)]
fn enter_submits(working: bool, lost_focus: bool, enter_pressed: bool) -> bool {
    view::enter_submits(working, lost_focus, enter_pressed)
}

/// Translate fixed action labels, but never mutate or translate user-entered mask names.
#[cfg(test)]
fn menu_label(source: &str) -> &str {
    crate::i18n::tr(source)
}

mod highlights;
pub(crate) use highlights::{reviewing_highlights, sampled};
mod adapter;
mod people;
mod workbench;

/// Whether Escape belongs to an open Masking creation, people or highlight surface before it
/// closes the panel.
pub(crate) fn pending_overlay_escape(app: &LightcraftApp, ctx: &egui::Context) -> bool {
    (app.ui.describe.is_some() || reviewing_highlights(ctx) || app.runtime().session().people_candidates().is_some())
        && view::overlay_escape_pending(ctx)
}

/// Focus only belongs to the current photo and mask. With no explicit selection the
/// engine keeps its normal last-brush and first-colour-range behaviour.
pub(crate) fn focused(app: &LightcraftApp) -> Option<usize> {
    let (photo, mid, i) = app.ui.mask_focus?;
    (Some(photo) == app.runtime().active_photo_id() && Some(mid) == app.runtime().session().active_mask).then_some(i)
}

fn focus_shape(app: &mut LightcraftApp, mid: u32, index: usize, shape: &MaskShape) {
    app.ui.mask_focus = app.runtime().active_photo_id().map(|photo| (photo, mid, index));
    app.ui.tool = match shape {
        MaskShape::Brush { .. } => "brush",
        MaskShape::ColorRange { .. } => "colorRange",
        _ => "",
    }
    .into();
}

pub(super) fn take_draft(app: &mut LightcraftApp) -> Option<DescribeDraft> {
    app.ui.describe.take().map(|(op, text)| DescribeDraft { op: Combine::parse(&op).unwrap_or(Combine::New), text })
}

pub(super) fn put_draft(app: &mut LightcraftApp, draft: Option<DescribeDraft>) {
    app.ui.describe = draft.map(|draft| (draft.op.key().to_owned(), draft.text));
}

pub(crate) fn browser(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    workbench::browser(app, ui, id, true);
}

/// Draw the tools on a standalone surface without the dock's scroll area.
pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let panel = ui.max_rect();
    show_in_panel(app, ui, id, panel);
}

/// The Classic mask stack and creation controls.
struct ClassicHost<'a> {
    app: &'a mut LightcraftApp,
}

impl view::ComponentHost for ClassicHost<'_> {
    fn preview_component(&mut self, mask: u32, index: usize, name: &str) {
        self.app.ui.component_preview = self.app.runtime().active_photo_id().map(|photo| (photo, mask, index, name.to_owned()));
    }

    fn hover_mask(&mut self, mask: u32) {
        self.app.ui.mask_hover = self.app.runtime().active_photo_id().map(|photo| (photo, mask));
    }
}

impl view::MaskingHost for ClassicHost<'_> {
    fn pins_extra(&mut self, ui: &mut egui::Ui) {
        super::right::tool_overlay_options(self.app, ui);
    }
}

fn overlay_all_tip(app: &LightcraftApp, ui: &egui::Ui) -> String {
    let all_mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
    let all_base = crate::i18n::tr("Show all overlays");
    match crate::shortcuts::shortcut_of(&app.ui.settings.keymap, "view.maskOverlayAll") {
        Some(sc) => format!("{all_base} ({})", crate::menubar::shortcut_text(sc, all_mac)),
        None => all_base.to_string(),
    }
}

pub(super) fn show_in_panel(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, panel: Rect) {
    if app.ui.presentation().workspace_controls {
        return self::panel(app, ui, id, false);
    }
    let Some(stack) = adapter::stack(app, id) else { return };
    let Some(creation) = adapter::creation(app, id, false) else { return };
    let adjustments = app.runtime().session().active_mask.and_then(|mask| adapter::adjustments(app, id, Some(mask)));
    let overlay = adapter::overlay(app, id);
    let parts = lightcraft_workspace_runtime::masking::person_parts();
    let text = adapter::words(ui.ctx());
    let effects_shown = !app.mask_effects_hidden();
    let effects_enabled = app.mask_preview_photo().is_some();
    let overlay_all_tip = overlay_all_tip(app, ui);
    let selected_gradient = crate::panels::detail::gradient_tool(&app.ui.tool).is_some();
    let mut describe = take_draft(app);
    let mut renaming_mask = app.ui.renaming_mask.take();
    let mut renaming_component = app.ui.renaming_component.take();
    let created = {
        let mut extra = |ui: &mut egui::Ui, emitted: &mut view::Emitted<lightcraft_workspace_api::masking::CreateAction>| {
            emitted.actions.extend(people::picker(app, ui, &text));
            emitted.actions.extend(highlights::show(app, ui, &text));
        };
        view::classic_creation(ui, panel, &creation, &text, selected_gradient, &mut describe, &mut extra)
    };
    divider(ui);
    let range = RangeUi {
        color_picking: app.ui.tool == "colorRange",
        luminance_map: app.ui.mask_overlay && app.ui.mask_overlay_mode == "colorOnBw",
        depth_map: false,
        workspace: false,
    };
    let brush_active = app.ui.tool == "brush";
    let brush = brush_active.then(|| adapter::brush(app, id)).flatten();
    let overlay_shown = app.ui.mask_overlay;
    let overlay_all = app.ui.mask_overlay_all;
    let out = {
        let mut host = ClassicHost { app };
        view::classic_stack(
            ui,
            view::ClassicStack {
                stack: &stack,
                creation: &creation,
                adjustments: adjustments.as_deref(),
                overlay: overlay.as_deref(),
                brush: brush.as_deref(),
                parts: &parts,
                effects_shown,
                effects_enabled,
                overlay_shown,
                overlay_all,
                overlay_all_tip: &overlay_all_tip,
                brush_active,
                range,
                renaming_mask: &mut renaming_mask,
                renaming_component: &mut renaming_component,
                describe: &mut describe,
                host: &mut host,
            },
            &text,
        )
    };
    put_draft(app, describe);
    app.ui.renaming_mask = renaming_mask;
    app.ui.renaming_component = renaming_component;
    adapter::note_focus(ui.ctx(), created.focus.into_iter().chain(out.focus).collect::<Vec<_>>());
    let mut create = created.actions;
    create.extend(out.create);
    adapter::apply_create(app, ui.ctx(), create);
    adapter::apply_stack(app, ui.ctx(), out.stack);
    adapter::apply_overlay(app, ui.ctx(), out.overlay);
    adapter::apply_adjustments(app, ui.ctx(), out.adjustments);
    adapter::apply_brush(app, ui.ctx(), out.brush);
    let Some(mid) = app.runtime().session().active_mask else { return };
    let Some(m) = app.runtime().session().develop_of(id).and_then(|d| d.masks.iter().find(|m| m.id == mid).cloned()) else { return };
    divider(ui);
    super::mask_effects::effect_row(app, ui, &m);
    if let Some(model) = adapter::adjustments(app, id, Some(m.id)) {
        let text = adapter::words(ui.ctx());
        let open = !app.ui.section_folded("maskLensBlur");
        let mut light = |ui: &mut egui::Ui| super::edit::mask_light(app, ui, &m);
        let shown = view::classic_adjustments(ui, &model, open, false, &text, &mut light);
        show_adjustments(app, ui, shown);
    }
}

pub(super) fn panel(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, secondary: bool) {
    if !secondary {
        workbench::browser(app, ui, id, false);
        divider(ui);
    }
    workbench::title(app, ui, id);
    let Some(mid) = app.runtime().session().active_mask else { return };
    let Some(m) = app.runtime().session().develop_of(id).and_then(|d| d.masks.iter().find(|m| m.id == mid).cloned()) else { return };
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

fn show_adjustments(app: &mut LightcraftApp, ui: &egui::Ui, shown: view::Emitted<AdjustmentAction>) {
    adapter::note_focus(ui.ctx(), shown.focus);
    if !measuring(ui) {
        adapter::apply_adjustments(app, ui.ctx(), shown.actions);
    }
}

/// The SAM model's download, `width` wide. The label is a percentage once the size is known and
/// just the model's name before, so the bar keeps its height and its accessible name.
#[cfg(test)]
pub(crate) fn sam_download_bar(ui: &mut egui::Ui, done: u64, total: u64, width: f32) -> egui::Response {
    view::sam_download_bar(ui, done, total, width)
}

/// Whether the SAM 3 model is missing in a build that could use it: then the download is
/// offered (with `then` to start afterwards) instead of starting an AI mask.
fn needs_model(app: &mut LightcraftApp, kind: &str, op: &str) -> bool {
    let seg = &app.runtime().session().segmenter;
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

/// Deletes mask `id` of the active photo (`None`: the active mask). A deleted mask's id is free for the next new
/// one, so whether O hid its overlay goes with it.
pub(crate) fn delete_mask(app: &mut LightcraftApp, id: Option<u32>) {
    let (photo, target) = (app.runtime().active_photo_id(), id.or(app.runtime().session().active_mask));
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
    let mut hidden = std::mem::take(&mut app.ui.mask_overlay_hidden);
    hidden.retain(|(photo, id)| app.runtime().session().develop_of(*photo).is_some_and(|d| d.masks.iter().any(|m| m.id == *id)));
    app.ui.mask_overlay_hidden = hidden;
}

#[cfg(test)]
#[path = "mask_overlay_options_flow_tests.rs"]
mod mask_overlay_options_flow_tests;

#[cfg(test)]
#[path = "mask_range_controls_flow_tests.rs"]
mod mask_range_controls_flow_tests;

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
