//! Masking parameter surfaces: local adjustments, the mask header, Lens Blur, overlay options,
//! brush preferences and component range controls.
//!
//! These views take display models from `lightcraft-workspace-api`, show controls on the
//! framework pipeline, and return typed actions. The host adapter runs them and owns view state.
use craft::behavior::{EditEvent as SliderEdit, NumberCodec, Proposal, Reader};
use craft::ui::contract::{Bind, Props as _, Show as _};
use craft::ui::form::SliderField;
use craft::ui::runtime::env::{WheelScope, with_env};
use craft::ui::runtime::keys::{ScalarKeyPolicy, ScalarKeyTrigger};
use craft::ui::text::NumberField;
use craft::ui::value_drag::{DragModifier, DragModifiers, Slider};
use egui::{Align2, Rect, Sense, Ui, pos2, vec2};
use lightcraft_workspace_api::{
    edit::{Input, Motion, Parameter},
    masking::{
        AdjustmentAction, AdjustmentEdit, AdjustmentField, Adjustments, EditEvent, EditTarget, Header, LensBlurBlock, LensBlurField, LocalField,
        LocalSpec, MaskTitle,
    },
};

use crate::{
    basic::{self, Scope},
    form::measuring,
    icon_button,
    icons::Icon,
    labels::Labels,
    mask_hit::Hit,
    panel,
    registry::{register_geometry, register_response},
    sections,
    theme::Tokens,
    tools::MASK_SECTIONS,
};

mod brush;
mod components;
mod creation;
mod highlights;
mod overlay;
mod people;
mod range;
mod stack;

pub use brush::*;
pub use components::*;
pub use creation::*;
pub use highlights::*;
pub use overlay::*;
pub use people::*;
pub use range::*;
pub use stack::*;

/// User-facing strings owned by the Masking control views.
pub const KEYS: &[&str] = &[
    "Mask Adjustment",
    "Mask",
    "Masking",
    "Masks",
    "Invert",
    "Delete mask",
    "Lens Blur",
    "Show / hide",
    "Blur",
    "Selection",
    "Outside",
    "Amount",
    "Boost",
    "Transition",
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
    "Refine Edges",
    "Light",
    "Color",
    "Effects",
    "Detail",
    "Luminance Range",
    "Select Luminance Range",
    "Smoothness",
    "Refine",
    "Edge",
    "Feather",
    "Low",
    "High",
    "Low Feather",
    "High Feather",
    "Show Luminance Map",
    "Show Depth Map",
    "Depth Range",
    "Select Depth Range",
    "Depth maps aren't available yet.",
    "Object rectangle",
    "Left",
    "Top",
    "Right",
    "Bottom",
    "Reset",
    "Redraw",
    "Select object",
    "Pick",
    "Clear",
    "Click the photo to pick a colour; ⇧-click adds more (up to 5)",
    "− harder border · + softer border",
    "{} sample{}",
    "Brush",
    "Add",
    "Erase",
    "Auto Mask",
    "Paint only areas like the one under the brush",
    "Pen Pressure",
    "A pen's pressure sets the size and flow of the brush",
    "Size",
    "Flow",
    "Density",
    "Overlay",
    "Show Overlay",
    "Color Overlay",
    "Color Overlay on B&W",
    "Image on Black",
    "Image on White",
    "White on Black",
    "Overlay color",
    "Opacity",
    "Show Pins",
    "Show overlay (O)",
    "Show all overlays",
    "Click to type a value, drag to change it",
    "{name} value",
    "{name} — double-click to reset it",
    "Reset {name}",
    "Enter a number from {min} to {max}. Esc cancels.",
    "Create New Mask",
    "Select Highlights",
    "Select",
    "Details",
    "e.g. sky · the red car · car, road",
    "Describe what to leave out",
    "Describe what to keep",
    "Describe what to select",
    "Analyzing the photo for AI masks…",
    "Selecting…",
    "Refining the mask's detail…",
    "Object",
    "Describe",
    "Describe…",
    "Subject",
    "Sky",
    "Background",
    "Linear",
    "Radial",
    "Luminance",
    "Linear Gradient",
    "Radial Gradient",
    "Color Range",
    "All people",
    "Find People",
    "People",
    "Landscape",
    "Component options",
    "Mask options",
    "Mode",
    "Subtract",
    "Intersect",
    "Intersect with",
    "Intersect with part",
    "Rename…",
    "All",
    " (inverted)",
    "Duplicate \"{label}\"",
    "Delete \"{label}\"",
    "Delete \"{label}\" (and the mask)",
    "{n} components",
    "Hide mask",
    "Show mask",
    "Add to this mask",
    "Subtract from this mask",
    "No masks yet. Choose a mask type above.",
    "Show mask adjustments",
    "Duplicate Mask",
    "Duplicate and Invert Mask",
    "Invert Mask",
    "Hide Mask",
    "Show Mask",
    "Move Up",
    "Move Down",
    "Delete Mask",
    "Delete All Masks",
    "Choose people",
    "Person",
    "Part",
    "Whole person",
    "Separate masks",
    "Create",
    "Cancel",
    "Skin",
    "Face",
    "Face skin",
    "Body skin",
    "Hair",
    "Clothing",
    "Eyes",
    "Eyebrows",
    "Nose",
    "Lips",
    "Teeth",
    "Glasses",
    "Preview Highlights",
    "Lower limit",
    "Highlight coverage in this crop",
    "Estimated coverage {percent}%",
    "Apply",
];

/// Actions emitted by a view during one pass, plus slider focus roots the host adopts.
pub struct Emitted<A> {
    pub actions: Vec<A>,
    pub focus: Vec<egui::Id>,
}

fn overlay_escape_available(ctx: &egui::Context) -> bool {
    !crate::registry::escape_taken(ctx)
        && !egui::Popup::is_any_open(ctx)
        && !craft::ui::runtime::overlay::any_open(ctx, craft::ui::runtime::overlay::OpenFilter::Keys)
}

fn has_overlay_cancel(ctx: &egui::Context) -> bool {
    use craft::ui::runtime::keys::{Intent, intents_of};
    if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
        return true;
    }
    if craft::ui::runtime::measure::active(ctx) {
        return false;
    }
    if let Some(rec) = craft::ui::runtime::focus::focused_rec(ctx) {
        let mut intents = intents_of(ctx, Some(rec.stop.id), false);
        if intents.take(Intent::Cancel) {
            return true;
        }
    }
    let mut window = intents_of(ctx, None, false);
    window.take(Intent::Cancel)
}

/// Whether this pass's Escape belongs to an open Masking overlay, so the app shortcuts must
/// let the view take it before `view.back` closes the panel.
pub fn overlay_escape_pending(ctx: &egui::Context) -> bool {
    overlay_escape_available(ctx) && has_overlay_cancel(ctx)
}

/// Take Escape from raw egui input or the focused/window framework `Cancel` intent.
pub fn take_overlay_escape(ctx: &egui::Context) -> bool {
    if !overlay_escape_available(ctx) {
        return false;
    }
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        crate::registry::take_escape(ctx);
        return true;
    }
    if craft::ui::runtime::measure::active(ctx) {
        return false;
    }
    use craft::ui::runtime::keys::{Intent, intents_of, settle};
    if let Some(rec) = craft::ui::runtime::focus::focused_rec(ctx) {
        let mut intents = intents_of(ctx, Some(rec.stop.id), false);
        if intents.take(Intent::Cancel) {
            settle(ctx, Some(rec.stop.id), &intents);
            crate::registry::take_escape(ctx);
            return true;
        }
    }
    let mut window = intents_of(ctx, None, false);
    if window.take(Intent::Cancel) {
        settle(ctx, None, &window);
        crate::registry::take_escape(ctx);
        return true;
    }
    false
}

impl<A> Default for Emitted<A> {
    fn default() -> Self {
        Self { actions: Vec::new(), focus: Vec::new() }
    }
}

/// A host hook for a queued keyboard nudge (the Masking workspace shares the host's input queue).
pub type Nudge<'a> = &'a mut dyn FnMut(&mut Ui, &str, bool, &mut Input);

/// The identity of the mask whose controls a row belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Owner {
    pub library: u64,
    pub photo: u64,
    pub mask: u32,
}

impl Owner {
    pub(crate) fn new(photo: lightcraft_workspace_api::PhotoRef, mask: u32) -> Self {
        Self { library: photo.library, photo: photo.id, mask }
    }

    pub(crate) fn photo_ref(self) -> lightcraft_workspace_api::PhotoRef {
        lightcraft_workspace_api::PhotoRef { library: self.library, id: self.photo }
    }
}

/// The element id and held interaction a row keeps while its owner, revision or visibility holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Visit {
    pub owner: Owner,
    pub revision: u64,
    pub epoch: u64,
    pub pass: u64,
    pub enabled: bool,
    pub editing: bool,
    pub origin: Option<f64>,
    pub pending: Option<f64>,
}

impl Visit {
    pub(crate) fn fresh(owner: Owner, revision: u64, pass: u64, enabled: bool) -> Self {
        Self { owner, revision, epoch: 0, pass, enabled, editing: false, origin: None, pending: None }
    }
}

/// Whether this pass draws live controls; sizing and external measurement passes publish nothing.
pub(crate) fn real(ui: &Ui) -> bool {
    !measuring(ui)
}

/// Reconcile a row visit with the current model. Returns the previous document and whether a
/// still-held interaction (if any) should be cancelled rather than ended.
pub(crate) fn sync_visit(visit: &mut Visit, owner: Owner, revision: u64, pass: u64, enabled: bool, current: f64) -> Option<(Owner, bool)> {
    let owner_changed = visit.owner != owner;
    let enabled_changed = visit.enabled != enabled;
    let retired = visit.pass != pass && visit.pass.checked_add(1) != Some(pass);
    let mut foreign_revision = false;
    if visit.revision != revision {
        let own = !owner_changed && visit.pending.is_some_and(|value| (value - current).abs() <= 1e-6);
        if own {
            visit.revision = revision;
            if !visit.editing {
                visit.pending = None;
            }
        } else {
            foreign_revision = true;
        }
    } else if !visit.editing {
        visit.pending = None;
    }
    if owner_changed || foreign_revision || retired || enabled_changed {
        let old = *visit;
        let cancel = !owner_changed && !foreign_revision;
        *visit = Visit { owner, revision, epoch: old.epoch.wrapping_add(1), pass, enabled, editing: false, origin: None, pending: None };
        return old.editing.then_some((old.owner, cancel));
    }
    visit.pass = pass;
    None
}

pub(crate) fn edit_action(owner: Owner, target: EditTarget, control: String, event: EditEvent, live: bool) -> AdjustmentAction {
    AdjustmentAction::Edit(AdjustmentEdit { photo: owner.photo_ref(), mask: owner.mask, target, control, event, live, interaction: None })
}

/// The value a typed number resolves to on a linear control: on its steps and clamped.
pub(crate) fn typed_value(spec: &LocalSpec, text: &str) -> Option<f64> {
    let value = crate::number::numeric_input(text)?;
    let step = spec.step.max(1e-9);
    Some(((value / step).round() * step).clamp(spec.min, spec.max))
}

/// Resolve a linear presentation motion to a model value.
pub(crate) fn resolve_linear(parameter: Parameter, motion: Motion) -> f64 {
    let step = parameter.step.max(1e-9);
    let unit = ((parameter.max - parameter.min) / 200.0 / step).round().max(1.0) * step;
    let raw = match motion {
        Motion::Reset => parameter.default,
        Motion::Position(position) => parameter.min + position.clamp(0.0, 1.0) * (parameter.max - parameter.min),
        Motion::Nudge(steps) => parameter.value + steps * unit,
        Motion::Typed(value) => value,
    };
    ((raw / step).round() * step).clamp(parameter.min, parameter.max)
}

fn shown_parameter(mut parameter: Parameter, value: f64) -> Parameter {
    parameter.value = value.clamp(parameter.min, parameter.max);
    let span = (parameter.max - parameter.min).max(1e-12);
    parameter.position = ((parameter.value - parameter.min) / span).clamp(0.0, 1.0);
    parameter
}

/// The translated reset/spoken names shared by the slider rows.
pub(crate) struct Words {
    pub value_name: String,
    pub reset: String,
    pub reset_name: String,
}

pub(crate) fn words(text: &Labels, label: &str) -> Words {
    let caption = text.text(label).to_owned();
    Words {
        value_name: text.format("{name} value", &[("name", caption.clone())]),
        reset: text.format("{name} — double-click to reset it", &[("name", caption.clone())]),
        reset_name: text.format("Reset {name}", &[("name", caption)]),
    }
}

/// A display-only SDK track face matching the LightCraft palette.
mod mask_local_track {
    use craft::behavior::{Input, Metrics, Sense};
    use craft::theme::Contrast;
    use craft::ui::contract::{Common, Component, Cx, MeasureCx, PaintUi, Role, Styled as _};
    use craft::ui::primitives::PaintShape;
    use craft::ui::style::{ComponentStyle, DataColor, StyleCx, TrackLook};
    use egui::{Color32, CornerRadius, Rect, Response, Vec2, pos2};
    use lightcraft_workspace_api::edit::Ramp;

    fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
        let t = t.clamp(0., 1.);
        let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
        Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
    }

    pub(crate) fn face(ramp: Ramp) -> Option<craft::ui::value_drag::TrackFace<'static>> {
        crate::number::track_stops(&ramp).map(|stops| craft::ui::value_drag::TrackFace::new(Face { common: Common::new(), stops }))
    }

    #[derive(Clone, Debug, PartialEq, ComponentStyle)]
    pub(crate) struct FaceStyle {
        #[style(metrics)]
        metrics: Metrics,
        track: TrackLook,
        high_contrast: bool,
    }

    #[derive(Clone, Component)]
    #[component(unregistered)]
    struct Face {
        #[common]
        common: Common,
        stops: Vec<Color32>,
    }

    impl Component for Face {
        const ROLE: Role = Role::None;
        const INPUT: Input = Input::Display;
        const PARTS: bool = false;
        const STOPS: bool = false;
        const OVERLAYS: bool = false;
        const SHOWS_LABEL: bool = false;
        type Style = FaceStyle;
        type Output = Response;

        fn style(cx: &StyleCx<'_>, _: FaceStyleKey) -> FaceStyle {
            FaceStyle { metrics: Metrics::new(), track: cx.track(), high_contrast: cx.contrast() == Contrast::High }
        }

        fn measure(&mut self, cx: &MeasureCx<'_, Self>) -> Vec2 {
            Vec2::splat(cx.style.track.thickness)
        }

        fn sense(&self) -> Sense {
            Sense::empty()
        }

        fn paint(&mut self, ui: &mut PaintUi<'_>, cx: &Cx<'_, Self>) {
            let track = &cx.style.track;
            let rect = track.groove(cx.rect);
            let draw = ui.draw();
            if cx.style.high_contrast || cx.state().is_disabled() {
                draw.fill(&PaintShape::Rect(rect, CornerRadius::same((track.thickness / 2.0).round() as u8)), cx.resolve(&track.unfilled));
                return;
            }
            let segments = self.stops.len().saturating_sub(1);
            if segments == 0 {
                return;
            }
            for i in 0..48 {
                let a = i as f32 / 48.0;
                let b = (i + 1) as f32 / 48.0;
                let position = if cx.flow.is_rtl() { 1.0 - a } else { a };
                let along = position * segments as f32;
                let index = (along.floor() as usize).min(segments.saturating_sub(1));
                if let (Some(from), Some(to)) = (self.stops.get(index), self.stops.get(index + 1)) {
                    let color = lerp(*from, *to, along - index as f32);
                    let strip =
                        Rect::from_min_max(pos2(rect.left() + rect.width() * a, rect.top()), pos2(rect.left() + rect.width() * b, rect.bottom()));
                    draw.data_fill(&PaintShape::Rect(strip, CornerRadius::ZERO), DataColor::new(color));
                }
            }
        }

        fn finish(self, cx: Cx<'_, Self>) -> Response {
            cx.response.clone()
        }
    }
}

const MASK_ROW_LEFT: i8 = 24;
const MASK_ROW_RIGHT: i8 = 22;

fn mask_local_field(spec: &LocalSpec, current: f64, id: egui::Id, text: &Labels) -> SliderField<'static> {
    let number_spec = *spec;
    let mut field = SliderField::new(text.text(spec.label).to_owned(), Bind::given(current).reset(spec.default), spec.min..=spec.max)
        .id(id)
        .step(spec.step)
        .fill(false)
        .number_codec(NumberCodec::new(Reader::new(), usize::from(spec.decimals)).parse_with(move |text| typed_value(&number_spec, text)));
    if let Some(face) = mask_local_track::face(spec.ramp) {
        field = field.track_face(face);
    }
    field
}

fn mask_local_row_height(ui: &Ui, spec: &LocalSpec, current: f64, text: &Labels) -> f32 {
    let inset = f32::from(MASK_ROW_LEFT) + f32::from(MASK_ROW_RIGHT);
    let width = ui.available_width() - inset;
    let fallback = Tokens::get(ui.ctx()).slider_row_h;
    if !width.is_finite() || width < 1.0 {
        return fallback;
    }
    let label = text.text(spec.label);
    let key = ui.scope_id().with(("mask-local-height", spec.id));
    if let Some((cached_label, cached_width, height)) = ui.data(|data| data.get_temp::<(String, u32, f32)>(key))
        && cached_label == label
        && cached_width == width.to_bits()
    {
        return height;
    }
    let mut field = mask_local_field(spec, current, ui.scope_id().with(("mask-local-measure", spec.id)), text);
    let height = field.measure_in(ui, Proposal::Width(width)).y;
    let height = if height.is_finite() && height > 0.0 { height } else { fallback };
    ui.data_mut(|data| data.insert_temp(key, (label.to_owned(), width.to_bits(), height)));
    height
}

/// One full-row local adjustment, mask Amount or Refine Edges control. It preserves the
/// `maskLocal` aliases, directional wheel policy and per-owner interaction ownership.
pub fn local_scalar(ui: &mut Ui, model: &Adjustments, field: AdjustmentField, text: &Labels) -> Emitted<AdjustmentAction> {
    let mut emitted = Emitted::default();
    let Some(scalar) = model.scalar(field) else { return emitted };
    let spec = field.spec();
    let current = scalar.value;
    let Some(mask) = model.header.mask_id() else {
        let height = mask_local_row_height(ui, spec, current, text);
        ui.allocate_space(vec2(ui.available_width(), height));
        return emitted;
    };
    if !real(ui) {
        let height = mask_local_row_height(ui, spec, current, text);
        ui.allocate_space(vec2(ui.available_width(), height));
        return emitted;
    }

    let owner = Owner::new(model.header.photo, mask);
    let pass = ui.ctx().cumulative_pass_nr();
    let enabled = ui.is_enabled();
    let key = ui.scope_id().with(("mask-local-visit", spec.id));
    let marker = format!("mask-local:{}", spec.id);
    let mut visit = ui.data(|data| data.get_temp::<Visit>(key)).unwrap_or_else(|| Visit::fresh(owner, model.revision, pass, enabled));
    if let Some((old_owner, cancel)) = sync_visit(&mut visit, owner, model.revision, pass, enabled, current) {
        emitted.actions.push(edit_action(old_owner, EditTarget::Adjustment(field), marker.clone(), EditEvent::Retire { cancel }, true));
    }

    let id = ui.scope_id().with(("mask-local", owner, spec.id, visit.epoch));
    let nudge = spec.nudge_unit();
    let policy = ScalarKeyPolicy::new(nudge).model_step(spec.step).shift_factor(5.0).trigger(ScalarKeyTrigger::HoveredOrFocused);
    let control = mask_local_field(spec, current, id, text)
        .wheel_step(nudge)
        .key_policy(policy)
        .pointer_model_step(spec.step)
        .pointer_modifiers(DragModifiers::new(Some(DragModifier::Shift), None))
        .enabled(enabled);
    let (out, record) = craft::ui::runtime::inspect::record(ui, id.with("record"), |ui| {
        egui::Frame::NONE
            .inner_margin(egui::Margin { left: MASK_ROW_LEFT, right: MASK_ROW_RIGHT, top: 0, bottom: 0 })
            .show(ui, |ui| with_env(ui, |env| env.wheel = Some(WheelScope::Directional), |ui| control.show(ui)))
            .inner
    });
    if let Some(record) = record {
        let focused = craft::ui::runtime::focus::focused_rec(ui.ctx());
        for (index, element) in record.elements.iter().enumerate() {
            let Some(facts) = &element.facts else { continue };
            if element.component == "MenuItem" {
                continue;
            }
            let prefixes: &[&str] = match facts.role.as_str() {
                "Slider" => &["slider"],
                "SpinButton" => &["sliderValue", "sliderField"],
                _ => continue,
            };
            let rect = record.stop_rect(index).unwrap_or(element.rect);
            let response = ui.ctx().read_response(element.id).unwrap_or_else(|| {
                let mut response = out.response.clone();
                response.id = element.id;
                response.rect = rect;
                response.interact_rect = rect.intersect(ui.clip_rect());
                response
            });
            if prefixes[0] == "slider"
                && let Some(focus) = focused.as_ref().filter(|focus| focus.stop.id == element.id && !focus.stop.text)
            {
                emitted.focus.push(focus.stop.root);
            }
            for prefix in prefixes {
                register_response(format!("{prefix}:{}", spec.id), rect, &response);
                register_response(format!("{prefix}:maskLocal:{}", spec.id), rect, &response);
            }
        }
    }
    register_geometry(ui.ctx(), format!("sliderRow:maskLocal:{}", spec.id), out.response.rect);
    let live = ui.input(|input| input.pointer.primary_down() || input.events.iter().any(|event| matches!(event, egui::Event::MouseWheel { .. })));
    if enabled {
        let mut pending: Option<f64> = None;
        for event in &out.events {
            match event {
                SliderEdit::Begin { .. } if live => {
                    visit.origin = Some(current);
                    visit.editing = true;
                    emitted.actions.push(edit_action(
                        owner,
                        EditTarget::Adjustment(field),
                        marker.clone(),
                        EditEvent::Begin { label: spec.label },
                        true,
                    ));
                }
                SliderEdit::Update { value, .. } if visit.editing && value.is_finite() => {
                    visit.pending = Some(*value);
                    emitted.actions.push(edit_action(owner, EditTarget::Adjustment(field), marker.clone(), EditEvent::Live { value: *value }, true));
                }
                SliderEdit::Commit { after, .. } | SliderEdit::Set { after, .. } if after.is_finite() && !visit.editing => {
                    pending = Some(*after);
                }
                SliderEdit::Commit { after, .. } | SliderEdit::Set { after, .. } if after.is_finite() => {
                    emitted.actions.push(edit_action(
                        owner,
                        EditTarget::Adjustment(field),
                        marker.clone(),
                        EditEvent::Commit { value: *after },
                        true,
                    ));
                    emitted.actions.push(edit_action(owner, EditTarget::Adjustment(field), marker.clone(), EditEvent::End, true));
                    visit.pending = Some(*after);
                    visit.editing = false;
                }
                SliderEdit::Cancel { .. } if visit.editing => {
                    emitted.actions.push(edit_action(owner, EditTarget::Adjustment(field), marker.clone(), EditEvent::Cancel, true));
                    visit.pending = visit.origin;
                    visit.editing = false;
                }
                _ => {}
            }
        }
        if let Some(value) = pending {
            emitted.actions.push(edit_action(owner, EditTarget::Adjustment(field), marker, EditEvent::Commit { value }, false));
            visit.pending = Some(value);
        }
    } else if visit.editing {
        emitted.actions.push(edit_action(owner, EditTarget::Adjustment(field), marker, EditEvent::Cancel, true));
        visit.pending = visit.origin;
        visit.editing = false;
    }
    ui.data_mut(|data| data.insert_temp(key, visit));
    emitted
}

/// One row in a grouped workbench section: which adjustment and its display index.
#[derive(Clone, Copy)]
struct BenchRow {
    field: AdjustmentField,
    index: usize,
}

/// One compact Craftone scalar row (grouped local adjustments, mask Amount and workspace Lens Blur).
fn workbench_local_scalar(
    ui: &mut Ui,
    model: &Adjustments,
    row: BenchRow,
    text: &Labels,
    options: crate::text_field::Options<'_>,
    nudge: Nudge<'_>,
    emitted: &mut Emitted<AdjustmentAction>,
) {
    let Some(scalar) = model.scalar(row.field) else { return };
    let spec = row.field.spec();
    let mut s = scalar.edit_scalar();
    let live_pass = real(ui);
    if !live_pass {
        s.parameter.enabled = false;
        let scope = Scope { epoch: 0, salt: egui::Id::NULL };
        let placed = basic::scalar(ui, &s, row.index, scope, text, options);
        basic::paint(ui, &placed, &s, s.parameter, &s.shown, text);
        return;
    }
    let Some(mask) = model.header.mask_id() else {
        s.parameter.enabled = false;
        let scope = Scope { epoch: 0, salt: egui::Id::NULL };
        let placed = basic::scalar(ui, &s, row.index, scope, text, options);
        basic::paint(ui, &placed, &s, s.parameter, &s.shown, text);
        return;
    };
    let owner = Owner::new(model.header.photo, mask);
    let pass = ui.ctx().cumulative_pass_nr();
    let enabled = ui.is_enabled();
    s.parameter.enabled = enabled;
    let key = ui.scope_id().with(("mask-workbench-visit", spec.id));
    let mut visit = ui.data(|data| data.get_temp::<Visit>(key)).unwrap_or_else(|| Visit::fresh(owner, model.revision, pass, enabled));
    if let Some((old_owner, cancel)) = sync_visit(&mut visit, owner, model.revision, pass, enabled, scalar.value) {
        emitted.actions.push(edit_action(old_owner, EditTarget::Adjustment(row.field), spec.id.to_owned(), EditEvent::Retire { cancel }, true));
    }
    let scope = Scope { epoch: visit.epoch, salt: egui::Id::NULL };
    let placed = basic::scalar(ui, &s, row.index, scope, text, options);
    if placed.entry.focused {
        emitted.focus.push(placed.row.id);
    }
    let mut input = placed.entry.input;
    if enabled {
        nudge(ui, spec.id, placed.row.track.enabled(), &mut input);
    }
    let motion_value = input.motion.map(|motion| resolve_linear(s.parameter, motion));
    let next = motion_value.map_or(s.parameter, |value| shown_parameter(s.parameter, value));
    let shown = motion_value.map_or_else(|| s.shown.clone(), |value| spec.shown(value));
    basic::paint(ui, &placed, &s, next, &shown, text);

    if enabled && !placed.entry.invalid {
        let control = spec.id.to_owned();
        let target = EditTarget::Adjustment(row.field);
        let mut send = |event: EditEvent, live: bool| {
            emitted.actions.push(edit_action(owner, target, control.clone(), event, live));
        };
        if input.cancel {
            if visit.editing {
                send(EditEvent::Cancel, true);
                visit.pending = visit.origin;
                visit.editing = false;
            }
        } else if input.begin && input.end {
            if let Some(value) = motion_value {
                if (value - scalar.value).abs() > 1e-9 || matches!(input.motion, Some(Motion::Reset)) {
                    if visit.editing {
                        send(EditEvent::Commit { value }, true);
                        send(EditEvent::End, true);
                        visit.editing = false;
                    } else {
                        send(EditEvent::Commit { value }, false);
                    }
                    visit.pending = Some(value);
                }
            } else if visit.editing {
                send(EditEvent::End, true);
                visit.pending = Some(scalar.value);
                visit.editing = false;
            }
        } else {
            if input.begin {
                if !visit.editing {
                    visit.origin = Some(scalar.value);
                    visit.editing = true;
                }
                send(EditEvent::Begin { label: spec.label }, true);
            }
            if let Some(value) = motion_value {
                if visit.editing {
                    send(EditEvent::Live { value }, true);
                    visit.pending = Some(value);
                } else if (value - scalar.value).abs() > 1e-9 || matches!(input.motion, Some(Motion::Reset)) {
                    send(EditEvent::Commit { value }, false);
                    visit.pending = Some(value);
                }
            }
            if input.end && visit.editing {
                send(EditEvent::End, true);
                visit.editing = false;
                visit.pending.get_or_insert(scalar.value);
            }
        }
    }
    ui.data_mut(|data| data.insert_temp(key, visit));
}

fn mask_title(mask: &MaskTitle, text: &Labels) -> String {
    if mask.name == format!("Mask {}", mask.id) {
        let label = if text.text("Masking") == text.text("Masks") { text.text("Masks") } else { text.text("Mask") };
        format!("{label} {}", mask.id)
    } else {
        mask.name.clone()
    }
}

/// The workbench header: "Mask Adjustment", the mask name, Invert and Delete.
pub struct HeaderShown {
    pub actions: Vec<AdjustmentAction>,
    /// No mask is selected, so the caller draws the disabled grouped preview below.
    pub empty: bool,
}

pub fn workbench_header(ui: &mut Ui, header: &Header, text: &Labels) -> HeaderShown {
    let t = Tokens::get(ui.ctx());
    let mut actions = Vec::new();
    let live = real(ui);
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(12, 5)).show(ui, |ui| {
        ui.push_id(("mask-header", header.photo, header.mask_id()), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                ui.add(egui::Label::new(egui::RichText::new(text.text("Mask Adjustment")).font(t.semibold(13.)).color(t.text)));
                if let Some(mask) = &header.mask {
                    let room = (ui.available_width() - 68.).max(4.);
                    let label = mask_title(mask, text);
                    ui.add_sized(vec2(room, 23.), egui::Label::new(egui::RichText::new(&label).font(t.font(12.)).color(t.text_label)).truncate())
                        .on_hover_text(label);
                    ui.add_space(5.);
                    let enabled = ui.is_enabled();
                    let invert = icon_button::show(ui, "maskInvert", Icon::Invert, vec2(27., 26.), mask.invert, enabled, text.text("Invert"));
                    if live {
                        register_response("button:maskInvert", invert.rect, &invert.response);
                    }
                    if live && enabled && invert.clicked() {
                        actions.push(AdjustmentAction::InvertMask { photo: header.photo, mask: mask.id });
                    }
                    let delete = icon_button::show(ui, "maskDelete", Icon::Trash, vec2(27., 26.), false, enabled, text.text("Delete mask"));
                    if live && enabled && delete.clicked() {
                        actions.push(AdjustmentAction::DeleteMask { photo: header.photo, mask: mask.id });
                    }
                }
            });
        });
    });
    panel::divider(ui);
    HeaderShown { actions, empty: header.mask.is_none() }
}

/// The grouped Craftone sections (Light, Color, Effects, Detail), with the host's mask curve and
/// exposure zones attached to the Light section.
pub fn workbench_sections(
    ui: &mut Ui,
    model: &Adjustments,
    text: &Labels,
    options: crate::text_field::Options<'_>,
    workspace: bool,
    nudge: Nudge<'_>,
    light: &mut dyn FnMut(&mut Ui),
) -> Emitted<AdjustmentAction> {
    let mut emitted = Emitted::default();
    for &(title, keys) in MASK_SECTIONS {
        let key = format!("mask-{title}");
        let id = ui.make_persistent_id(&key);
        let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(true);
        panel::divider(ui);
        let header = ui
            .push_id(("mask-section", model.header.photo, model.header.mask_id(), &key), |ui| {
                sections::header(
                    ui,
                    &sections::State { owner: Some(model.header.photo), id: &key, open, enabled: None, single: false, workspace },
                    &sections::Text { title: text.text(title), eye: "", solo: "" },
                )
            })
            .inner;
        if !measuring(ui) && ui.is_enabled() && header.0.clicked() {
            open = !open;
            ui.data_mut(|d| d.insert_temp(id, open));
        }
        if open {
            for (index, &key) in keys.iter().enumerate() {
                if let Some(field) = LocalField::parse(key) {
                    workbench_local_scalar(ui, model, BenchRow { field: AdjustmentField::Local(field), index }, text, options, nudge, &mut emitted);
                }
            }
            if title == "Light" {
                light(ui);
            }
            ui.add_space(4.);
        }
    }
    panel::divider(ui);
    emitted
}

/// The workbench mask Amount row (compact parameter surface).
pub fn workbench_amount(
    ui: &mut Ui,
    model: &Adjustments,
    text: &Labels,
    options: crate::text_field::Options<'_>,
    nudge: Nudge<'_>,
) -> Emitted<AdjustmentAction> {
    let mut emitted = Emitted::default();
    workbench_local_scalar(ui, model, BenchRow { field: AdjustmentField::Amount, index: 0 }, text, options, nudge, &mut emitted);
    emitted
}

/// The workbench Refine Edges row, drawn with the compact `maskLocal` identity.
/// Feather and Edge sit beside it: mask-level smoothing and transition shaping.
pub fn workbench_refine(ui: &mut Ui, model: &Adjustments, text: &Labels) -> Emitted<AdjustmentAction> {
    let mut emitted = local_scalar(ui, model, AdjustmentField::Refine, text);
    for field in [AdjustmentField::Feather, AdjustmentField::Edge] {
        let out = local_scalar(ui, model, field, text);
        emitted.actions.extend(out.actions);
        emitted.focus.extend(out.focus);
    }
    emitted
}

struct EventRow {
    owner: Owner,
    target: EditTarget,
    control: &'static str,
    label: &'static str,
    current: f64,
}

fn apply_track_event(visit: &mut Visit, emitted: &mut Emitted<AdjustmentAction>, row: &EventRow, event: &SliderEdit<f64>, live_begin: bool) {
    let mut push = |event: EditEvent, live: bool| {
        emitted.actions.push(edit_action(row.owner, row.target, row.control.to_owned(), event, live));
    };
    match event {
        SliderEdit::Begin { .. } if live_begin => {
            if !visit.editing {
                visit.origin = Some(row.current);
                visit.editing = true;
            }
            push(EditEvent::Begin { label: row.label }, true);
        }
        SliderEdit::Update { value, .. } if visit.editing && value.is_finite() => {
            visit.pending = Some(*value);
            push(EditEvent::Live { value: *value }, true);
        }
        SliderEdit::Commit { after, .. } | SliderEdit::Set { after, .. } if after.is_finite() => {
            if visit.editing {
                push(EditEvent::Commit { value: *after }, true);
                push(EditEvent::End, true);
                visit.editing = false;
            } else {
                push(EditEvent::Commit { value: *after }, false);
            }
            visit.pending = Some(*after);
        }
        SliderEdit::Cancel { .. } if visit.editing => {
            push(EditEvent::Cancel, true);
            visit.pending = visit.origin;
            visit.editing = false;
        }
        _ => {}
    }
}

fn apply_field_event(visit: &mut Visit, emitted: &mut Emitted<AdjustmentAction>, row: &EventRow, event: &SliderEdit<Option<f64>>, live_begin: bool) {
    let mut push = |event: EditEvent, live: bool| {
        emitted.actions.push(edit_action(row.owner, row.target, row.control.to_owned(), event, live));
    };
    match event {
        SliderEdit::Begin { .. } if live_begin => {
            if !visit.editing {
                visit.origin = Some(row.current);
                visit.editing = true;
            }
            push(EditEvent::Begin { label: row.label }, true);
        }
        SliderEdit::Update { value: Some(value), .. } if visit.editing && value.is_finite() => {
            visit.pending = Some(*value);
            push(EditEvent::Live { value: *value }, true);
        }
        SliderEdit::Commit { after, .. } | SliderEdit::Set { after, .. } => {
            let after = after.filter(|value| value.is_finite());
            if visit.editing {
                if let Some(value) = after {
                    push(EditEvent::Commit { value }, true);
                    push(EditEvent::End, true);
                    visit.pending = Some(value);
                } else {
                    push(EditEvent::Cancel, true);
                    visit.pending = visit.origin;
                }
                visit.editing = false;
            } else if let Some(value) = after {
                push(EditEvent::Commit { value }, false);
                visit.pending = Some(value);
            }
        }
        SliderEdit::Cancel { .. } if visit.editing => {
            push(EditEvent::Cancel, true);
            visit.pending = visit.origin;
            visit.editing = false;
        }
        _ => {}
    }
}

/// One row's identity and current value for the engine-backed mask scalar view.
#[derive(Clone, Copy)]
pub(crate) struct EngineScalar<'a> {
    pub spec: LocalSpec,
    pub current: f64,
    pub owner: Owner,
    pub revision: u64,
    pub component: Option<usize>,
    pub target: EditTarget,
    pub allowed: bool,
    pub text: &'a Labels,
}

/// One engine-backed full row (range fields, Lens Blur Amount/Boost/Transition, radial feather).
pub(crate) fn engine_scalar(ui: &mut Ui, call: EngineScalar<'_>) -> Emitted<AdjustmentAction> {
    let EngineScalar { spec, current, owner, revision, component, target, allowed, text } = call;
    let mut emitted = Emitted::default();
    let t = Tokens::get(ui.ctx());
    let width = ui.available_width();
    if !real(ui) {
        ui.allocate_exact_size(vec2(width, t.slider_row_h), Sense::hover());
        return emitted;
    }
    let enabled = allowed && ui.is_enabled();
    let pass = ui.ctx().cumulative_pass_nr();
    let key = ui.scope_id().with(("mask-engine-visit", component, spec.id));
    let mut visit = ui.data(|data| data.get_temp::<Visit>(key)).unwrap_or_else(|| Visit::fresh(owner, revision, pass, enabled));
    if let Some((old_owner, cancel)) = sync_visit(&mut visit, owner, revision, pass, enabled, current) {
        emitted.actions.push(edit_action(old_owner, target, spec.id.to_owned(), EditEvent::Retire { cancel }, true));
    }

    let id = ui.scope_id().with(("mask-engine", owner, component, spec.id, visit.epoch));
    let (row, _) = ui.allocate_exact_size(vec2(width, t.slider_row_h), Sense::hover());
    let label_rect = Rect::from_min_size(pos2(row.left() + 24.0, row.top() + 4.0), vec2((width - 46.0).max(1.0), 18.0));
    let track_rect = Rect::from_min_max(pos2(row.left() + 24.0, row.top() + 22.0), pos2(row.right() - 22.0, row.top() + 40.0));
    let value_rect = Rect::from_min_max(pos2(label_rect.right() - 64.0, label_rect.top()), label_rect.max);
    let label_hit = Rect::from_min_max(label_rect.min, pos2((value_rect.left() - 4.0).max(label_rect.left()), label_rect.bottom()));
    let caption = text.text(spec.label);
    let words = words(text, spec.label);
    let label_widget = match component {
        Some(comp) => format!("maskRangeLabel:{comp}:{}", spec.id),
        None => format!("maskEngineLabel:{}", spec.id),
    };
    let label = Hit::new(&label_widget, words.reset_name.clone()).id(id.with("label")).enabled(enabled).show_at(ui, label_hit);
    let label = if enabled { label.on_hover_text(words.reset.clone()) } else { label };
    ui.painter().text(label_rect.left_center(), Align2::LEFT_CENTER, caption, t.font(12.5), if enabled { t.text_label } else { t.text_disabled });
    let track = Slider::new(Bind::given(current).reset(spec.default), spec.min..=spec.max)
        .id(id)
        .label(caption.to_owned())
        .step(spec.step)
        .enabled(enabled)
        .show_at(ui, track_rect);
    if let Some(focus) = craft::ui::runtime::focus::focused_rec(ui.ctx())
        && focus.stop.id == track.response.id
        && !focus.stop.text
    {
        emitted.focus.push(focus.stop.root);
    }
    let number_spec = spec;
    let field = NumberField::new(words.value_name.clone(), Bind::given(Some(current)).reset(Some(spec.default)))
        .id(id.with("value"))
        .range(spec.min..=spec.max)
        .step(spec.step)
        .codec(NumberCodec::new(Reader::new(), usize::from(spec.decimals)).parse_with(move |text| typed_value(&number_spec, text)))
        .snap_typed(true)
        .fixed_decimals(usize::from(spec.decimals))
        .commit_decimals(usize::from(spec.decimals))
        .enabled(enabled)
        .show_at(ui, value_rect);

    for (prefix, response) in
        [("slider", &track.response), ("sliderValue", &field.response), ("sliderField", &field.response), ("sliderLabel", &label.response)]
    {
        register_response(format!("{prefix}:{}", spec.id), response.rect, response);
        if let Some(comp) = component {
            register_response(format!("{prefix}:maskRange:{comp}:{}", spec.id), response.rect, response);
        }
    }

    let row = EventRow { owner, target, control: spec.id, label: spec.label, current };
    if enabled {
        for event in &track.events {
            apply_track_event(&mut visit, &mut emitted, &row, event, true);
        }
        let live_number =
            ui.input(|input| input.pointer.primary_down() || input.events.iter().any(|event| matches!(event, egui::Event::MouseWheel { .. })));
        for event in &field.events {
            apply_field_event(&mut visit, &mut emitted, &row, event, live_number);
        }
        if label.double_clicked() {
            let mut push = |event: EditEvent, live: bool| {
                emitted.actions.push(edit_action(owner, target, spec.id.to_owned(), event, live));
            };
            if visit.editing {
                push(EditEvent::Commit { value: spec.default }, true);
                push(EditEvent::End, true);
                visit.editing = false;
            } else {
                push(EditEvent::Commit { value: spec.default }, false);
            }
            visit.pending = Some(spec.default);
        }
    }
    ui.data_mut(|data| data.insert_temp(key, visit));
    emitted
}

/// The mask's Lens Blur block: fold header, eye, side selector and Amount / Boost / Transition.
pub fn lens_blur_block(ui: &mut Ui, model: &Adjustments, open: bool, workspace: bool, text: &Labels) -> Emitted<AdjustmentAction> {
    let mut emitted = Emitted::default();
    let Some(mask) = model.header.mask_id() else { return emitted };
    let owner = Owner::new(model.header.photo, mask);
    let block: &LensBlurBlock = &model.lens_blur;
    let live = real(ui);
    let (resp, toggled) = ui
        .push_id(("mask-lens-blur-header", owner.photo, owner.mask), |ui| {
            sections::header(
                ui,
                &sections::State {
                    owner: Some(model.header.photo),
                    id: "maskLensBlur",
                    open,
                    enabled: Some(block.enabled),
                    single: false,
                    workspace,
                },
                &sections::Text { title: text.text("Lens Blur"), eye: text.text("Show / hide"), solo: "" },
            )
        })
        .inner;
    if let Some(on) = toggled {
        if live && ui.is_enabled() {
            emitted.actions.push(AdjustmentAction::SetLensBlurEnabled { photo: model.header.photo, mask, on });
        }
    } else if resp.clicked() && live && ui.is_enabled() {
        emitted.actions.push(AdjustmentAction::ToggleLensBlurFolded { photo: model.header.photo, mask });
    }
    if !open {
        return emitted;
    }
    ui.add_enabled_ui(block.enabled, |ui| {
        egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 22, top: 0, bottom: 6 }).show(ui, |ui| {
            let t = Tokens::get(ui.ctx());
            ui.add(egui::Label::new(egui::RichText::new(text.text("Blur")).color(t.text_dim).size(11.5)));
            let items = [(text.text("Selection"), "inside"), (text.text("Outside"), "outside")];
            let side = usize::from(block.outside);
            let picked = ui
                .push_id(("mask-lens-blur-side", owner.photo, owner.mask), |ui| {
                    panel::segmented(ui, "maskLensBlurSide", &items, Some(side), 2, workspace)
                })
                .inner;
            if let Some(index) = picked
                && index != side
                && live
                && ui.is_enabled()
            {
                emitted.actions.push(AdjustmentAction::SetLensBlurOutside { photo: model.header.photo, mask, outside: index == 1 });
            }
        });
        for field in LensBlurField::ALL {
            let spec = field.spec();
            let current = block.rows.iter().find(|row| row.field == AdjustmentField::LensBlur(field)).map_or(spec.default, |row| row.value);
            let out = engine_scalar(
                ui,
                EngineScalar {
                    spec: *spec,
                    current,
                    owner,
                    revision: model.revision,
                    component: None,
                    target: EditTarget::Adjustment(AdjustmentField::LensBlur(field)),
                    allowed: block.enabled,
                    text,
                },
            );
            emitted.actions.extend(out.actions);
            emitted.focus.extend(out.focus);
        }
    });
    emitted
}

/// The Classic flat adjustment stack and Lens Blur block, followed by the host-owned mask curve
/// and Exposure Zones via `light`.
pub fn classic_adjustments(
    ui: &mut Ui,
    model: &Adjustments,
    lens_blur_open: bool,
    workspace: bool,
    text: &Labels,
    light: &mut dyn FnMut(&mut Ui),
) -> Emitted<AdjustmentAction> {
    let mut emitted = Emitted::default();
    for &field in LocalField::ALL.iter() {
        let out = local_scalar(ui, model, AdjustmentField::Local(field), text);
        emitted.actions.extend(out.actions);
        emitted.focus.extend(out.focus);
    }
    for field in [AdjustmentField::Amount, AdjustmentField::Refine, AdjustmentField::Feather, AdjustmentField::Edge] {
        let out = local_scalar(ui, model, field, text);
        emitted.actions.extend(out.actions);
        emitted.focus.extend(out.focus);
    }
    panel::divider(ui);
    let out = lens_blur_block(ui, model, lens_blur_open, workspace, text);
    emitted.actions.extend(out.actions);
    emitted.focus.extend(out.focus);
    light(ui);
    ui.add_space(30.0);
    emitted
}
