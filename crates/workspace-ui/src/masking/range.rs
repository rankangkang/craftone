//! Component range bars, object bounds and radial feather controls.
use craft::behavior::Proposal;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Props as _, Show as _};
use egui::{Pos2, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

use lightcraft_workspace_api::masking::{
    AdjustmentAction, Adjustments, ComponentField, ComponentShape, EditTarget, RADIAL_FEATHER_SPEC, RangeEdit, RangeEvent, RangeUi,
};

use super::{Emitted, EngineScalar, Owner, engine_scalar, real};
use crate::{form::measuring, labels::Labels, mask_hit::Hit, registry::register_response, text_button, theme::Tokens};

const BAR_HANDLE_GAP: f64 = 0.01;

#[derive(Clone, Copy)]
struct Ctx<'a> {
    owner: Owner,
    component: usize,
    text: &'a Labels,
}

#[derive(Clone, Copy)]
struct BarSpec<'a> {
    id: &'a str,
    current: (f64, f64, f64),
    luminance: bool,
}

#[derive(Clone, Copy)]
struct DepthShape {
    lo: f64,
    hi: f64,
    feather: f64,
    available: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct BarVisit {
    owner: Owner,
    revision: u64,
    component: usize,
    pass: u64,
    epoch: u64,
    active: bool,
    low: bool,
    origin: (f64, f64, f64),
    pending: Option<(f64, f64, f64)>,
}

impl BarVisit {
    fn fresh(owner: Owner, revision: u64, component: usize, pass: u64) -> Self {
        Self { owner, revision, component, pass, epoch: 0, active: false, low: true, origin: (0.0, 1.0, 0.0), pending: None }
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6
}

fn range_edit(owner: Owner, component: usize, control: String, event: RangeEvent) -> AdjustmentAction {
    AdjustmentAction::Range(RangeEdit { photo: owner.photo_ref(), mask: owner.mask, component, control, event, interaction: None })
}

fn sync_bar(
    visit: &mut BarVisit,
    ctx: Ctx<'_>,
    revision: u64,
    pass: u64,
    current: (f64, f64, f64),
    control: &str,
    emitted: &mut Emitted<AdjustmentAction>,
) {
    let owner_changed = visit.owner != ctx.owner || visit.component != ctx.component;
    let retired = visit.pass != pass && visit.pass.checked_add(1) != Some(pass);
    let mut foreign_revision = false;
    if visit.revision != revision {
        let own = !owner_changed
            && visit.pending.is_some_and(|(lo, hi, feather)| close(lo, current.0) && close(hi, current.1) && close(feather, current.2));
        if own {
            visit.revision = revision;
            if !visit.active {
                visit.pending = None;
            }
        } else {
            foreign_revision = true;
        }
    } else if !visit.active {
        visit.pending = None;
    }
    if owner_changed || foreign_revision || retired {
        if visit.active {
            let old = *visit;
            let cancel = !owner_changed && !foreign_revision;
            let event = if cancel { RangeEvent::Cancel } else { RangeEvent::End };
            emitted.actions.push(range_edit(old.owner, old.component, control.to_owned(), event));
        }
        *visit = BarVisit { epoch: visit.epoch.wrapping_add(1), ..BarVisit::fresh(ctx.owner, revision, ctx.component, pass) };
    } else {
        visit.pass = pass;
        visit.revision = revision;
    }
}

fn paint_range_bar(ui: &mut Ui, rect: Rect, lo: f64, hi: f64, enabled: bool, label: &str, ctx: Ctx<'_>) -> crate::mask_hit::HitOutput {
    let t = Tokens::get(ui.ctx());
    let out = Hit::new(label, ctx.text.text(if label.starts_with("lumRange") { "Select Luminance Range" } else { "Select Depth Range" }))
        .id(ui.scope_id().with(("mask-range-hit", ctx.owner, ctx.component, label)))
        .drag(true)
        .enabled(enabled)
        .show_at(ui, rect);
    let p = ui.painter();
    let n = 24;
    for k in 0..n {
        let a = k as f32 / n as f32;
        let strip = Rect::from_min_max(
            pos2(rect.left() + a * rect.width(), rect.top() + 4.0),
            pos2(rect.left() + (a + 1.0 / n as f32) * rect.width() + 0.5, rect.bottom() - 4.0),
        );
        p.rect_filled(strip, 0.0, egui::Color32::from_gray(((a * 255.0) as u8).max(24)));
    }
    let x = |v: f64| rect.left() + v.clamp(0.0, 1.0) as f32 * rect.width();
    p.rect_stroke(
        Rect::from_min_max(pos2(x(lo), rect.top() + 2.0), pos2(x(hi), rect.bottom() - 2.0)),
        2.0,
        Stroke::new(1.5, if enabled { t.accent } else { t.text_disabled }),
        egui::StrokeKind::Middle,
    );
    for v in [lo, hi] {
        let color = if enabled { egui::Color32::WHITE } else { t.text_disabled };
        p.circle_filled(pos2(x(v), rect.center().y), 5.0, color);
        p.circle_stroke(pos2(x(v), rect.center().y), 5.0, Stroke::new(1.0, egui::Color32::from_gray(40)));
    }
    out
}

fn value_at(rect: Rect, pos: Pos2) -> f64 {
    if rect.width() <= 0.0 { 0.0 } else { (((pos.x - rect.left()) / rect.width()) as f64).clamp(0.0, 1.0) }
}

fn nearer_low(rect: Rect, pos: Pos2, lo: f64, hi: f64) -> bool {
    let at = rect.left() + lo.clamp(0.0, 1.0) as f32 * rect.width();
    let other = rect.left() + hi.clamp(0.0, 1.0) as f32 * rect.width();
    (pos.x - at).abs() <= (pos.x - other).abs()
}

fn bar_endpoints(rect: Rect, pos: Pos2, low: bool, current: (f64, f64, f64)) -> (f64, f64) {
    let value = value_at(rect, pos);
    if low { (value.min((current.1 - BAR_HANDLE_GAP).max(0.0)), current.1) } else { (current.0, value.max((current.0 + BAR_HANDLE_GAP).min(1.0))) }
}

fn drag_bar(ui: &mut Ui, ctx: Ctx<'_>, revision: u64, rect: Rect, bar: BarSpec<'_>, enabled: bool, emitted: &mut Emitted<AdjustmentAction>) {
    let out = paint_range_bar(ui, rect, bar.current.0, bar.current.1, enabled, bar.id, ctx);
    if !real(ui) || !enabled {
        return;
    }
    let pass = ui.ctx().cumulative_pass_nr();
    let key = ui.scope_id().with(("mask-range-bar", bar.id));
    let mut visit = ui.data(|data| data.get_temp::<BarVisit>(key)).unwrap_or_else(|| BarVisit::fresh(ctx.owner, revision, ctx.component, pass));
    let control = format!("mask-range:{}:{}", ctx.component, if bar.luminance { "luminance" } else { "depth" });
    sync_bar(&mut visit, ctx, revision, pass, bar.current, &control, emitted);
    let label = if bar.luminance { "Luminance Range" } else { "Depth Range" };
    let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
    if let Some(pos) = out.drag_pos() {
        if !visit.active {
            let origin = ui.input(|input| input.pointer.press_origin()).unwrap_or(pos);
            visit.active = true;
            visit.origin = bar.current;
            visit.low = nearer_low(rect, origin, bar.current.0, bar.current.1);
            emitted.actions.push(range_edit(ctx.owner, ctx.component, control.clone(), RangeEvent::Begin { label }));
        }
        let (lo, hi) = bar_endpoints(rect, pos, visit.low, bar.current);
        if !close(lo, bar.current.0) || !close(hi, bar.current.1) {
            let event = if bar.luminance { RangeEvent::SetLuminance { lo, hi } } else { RangeEvent::SetDepth { lo, hi, feather: bar.current.2 } };
            emitted.actions.push(range_edit(ctx.owner, ctx.component, control.clone(), event));
            visit.pending = Some((lo, hi, bar.current.2));
        }
    }
    if out.drag_ended() && visit.active {
        if escape {
            emitted.actions.push(range_edit(ctx.owner, ctx.component, control, RangeEvent::Cancel));
            visit.pending = Some(visit.origin);
        } else {
            emitted.actions.push(range_edit(ctx.owner, ctx.component, control, RangeEvent::End));
        }
        visit.active = false;
    } else if out.clicked() && !visit.active {
        let pos = out.response.interact_pointer_pos().or_else(|| ui.input(|input| input.pointer.interact_pos()));
        if let Some(pos) = pos {
            let low = nearer_low(rect, pos, bar.current.0, bar.current.1);
            let (lo, hi) = bar_endpoints(rect, pos, low, bar.current);
            if !close(lo, bar.current.0) || !close(hi, bar.current.1) {
                emitted.actions.push(range_edit(ctx.owner, ctx.component, control.clone(), RangeEvent::Begin { label }));
                let event = if bar.luminance { RangeEvent::SetLuminance { lo, hi } } else { RangeEvent::SetDepth { lo, hi, feather: bar.current.2 } };
                emitted.actions.push(range_edit(ctx.owner, ctx.component, control.clone(), event));
                visit.pending = Some((lo, hi, bar.current.2));
                emitted.actions.push(range_edit(ctx.owner, ctx.component, control, RangeEvent::End));
            }
        }
    }
    ui.data_mut(|data| data.insert_temp(key, visit));
}

fn checkbox(ui: &mut Ui, ctx: Ctx<'_>, id: &str, label: &str, value: bool, enabled: bool) -> Option<bool> {
    let live = real(ui);
    let interactive = live && enabled && ui.is_enabled();
    let control = || {
        Checkbox::new(Bind::given(value))
            .id_salt(("mask-range-check", ctx.owner, ctx.component, id))
            .label(ctx.text.text(label).to_owned())
            .enabled(interactive)
    };
    if measuring(ui) {
        let size = control().measure_in(ui, Proposal::Ideal);
        ui.allocate_space(size);
        return None;
    }
    let out = control().show(ui);
    register_response(id, out.response.interact_rect, &out.response);
    if interactive
        && let Some(next) = out.events.committed().copied()
        && next != value
    {
        Some(next)
    } else {
        None
    }
}

fn component_scalar(ui: &mut Ui, model: &Adjustments, ctx: Ctx<'_>, field: ComponentField, allowed: bool, emitted: &mut Emitted<AdjustmentAction>) {
    let Some(item) = model.components.get(ctx.component) else { return };
    let Some(scalar) = item.scalar(field) else { return };
    let spec = scalar.spec();
    let out = engine_scalar(
        ui,
        EngineScalar {
            spec,
            current: scalar.value,
            owner: ctx.owner,
            revision: model.revision,
            component: Some(ctx.component),
            target: EditTarget::ComponentScalar { component: ctx.component, field },
            allowed,
            text: ctx.text,
        },
    );
    emitted.actions.extend(out.actions);
    emitted.focus.extend(out.focus);
}

fn luminance_controls(ui: &mut Ui, model: &Adjustments, ctx: Ctx<'_>, lo: f64, hi: f64, range: RangeUi, emitted: &mut Emitted<AdjustmentAction>) {
    let t = Tokens::get(ui.ctx());
    let id = format!("lumRange:{}", ctx.component);
    ui.label(RichText::new(ctx.text.text("Select Luminance Range")).color(t.text_dim).size(11.5));
    let w = ui.available_width().min(240.0);
    let (_, rect) = ui.allocate_space(vec2(w, 18.0));
    drag_bar(ui, ctx, model.revision, rect, BarSpec { id: &id, current: (lo, hi, 0.0), luminance: true }, ui.is_enabled(), emitted);
    if let Some(next) = checkbox(ui, ctx, &format!("check:lumMap{}", ctx.component), "Show Luminance Map", range.luminance_map, true) {
        emitted.actions.push(AdjustmentAction::SetLuminanceMap { photo: ctx.owner.photo_ref(), on: next });
    }
    if checkbox(ui, ctx, &format!("check:invert{}", ctx.component), "Invert", model.components[ctx.component].invert, true).is_some() {
        emitted.actions.push(range_edit(ctx.owner, ctx.component, format!("invert:{}", ctx.component), RangeEvent::Invert));
    }
    for field in [ComponentField::Low, ComponentField::High, ComponentField::LowFeather, ComponentField::HighFeather, ComponentField::Smoothness] {
        component_scalar(ui, model, ctx, field, true, emitted);
    }
}

fn depth_controls(ui: &mut Ui, model: &Adjustments, ctx: Ctx<'_>, depth: DepthShape, range: RangeUi, emitted: &mut Emitted<AdjustmentAction>) {
    let t = Tokens::get(ui.ctx());
    let enabled = depth.available && ui.is_enabled();
    let id = format!("depthRange:{}", ctx.component);
    ui.label(RichText::new(ctx.text.text("Select Depth Range")).color(t.text_dim).size(11.5));
    let w = ui.available_width().min(240.0);
    let (_, rect) = ui.allocate_space(vec2(w, 18.0));
    drag_bar(ui, ctx, model.revision, rect, BarSpec { id: &id, current: (depth.lo, depth.hi, depth.feather), luminance: false }, enabled, emitted);
    if !depth.available {
        ui.label(RichText::new(ctx.text.text("Depth maps aren't available yet.")).color(t.text_dim).size(11.0));
    }
    if let Some(next) = checkbox(ui, ctx, &format!("check:depthMap{}", ctx.component), "Show Depth Map", range.depth_map, depth.available) {
        emitted.actions.push(AdjustmentAction::SetDepthMap { photo: ctx.owner.photo_ref(), on: next });
    }
    if checkbox(ui, ctx, &format!("check:invert{}", ctx.component), "Invert", model.components[ctx.component].invert, depth.available).is_some() {
        emitted.actions.push(range_edit(ctx.owner, ctx.component, format!("invert:{}", ctx.component), RangeEvent::Invert));
    }
    for field in [ComponentField::Low, ComponentField::High, ComponentField::Feather, ComponentField::Smoothness] {
        component_scalar(ui, model, ctx, field, depth.available, emitted);
    }
}

fn color_controls(
    ui: &mut Ui,
    model: &Adjustments,
    ctx: Ctx<'_>,
    samples: &[[u8; 3]],
    sample_count: usize,
    range: RangeUi,
    emitted: &mut Emitted<AdjustmentAction>,
) {
    let t = Tokens::get(ui.ctx());
    let live = real(ui) && ui.is_enabled();
    let suffix = if sample_count == 1 { "" } else { "s" };
    let count = ctx.text.format("{} sample{}", &[("", sample_count.to_string()), ("", suffix.to_owned())]);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(ctx.text.text("Sample Area")).color(t.text_dim).size(11.5));
        ui.label(RichText::new(count).color(t.text_dim).size(11.5));
        ui.spacing_mut().item_spacing.x = 4.0;
        for &[r, g, b] in samples {
            let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            ui.painter().rect_filled(rect, 2.0, egui::Color32::from_rgb(r, g, b));
            ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.0, t.text_dim), egui::StrokeKind::Inside);
        }
        ui.spacing_mut().item_spacing.x = 6.0;
        let pick_id = format!("colorPick{}", ctx.component);
        let pick = text_button::show_owned(
            ui,
            &pick_id,
            ctx.text.text("Pick"),
            range.color_picking,
            egui::Id::unique(("mask-color-pick", ctx.owner, ctx.component)),
        )
        .on_hover_text(ctx.text.text("Click the photo to pick a colour; ⇧-click adds more (up to 5)"));
        if live && pick.clicked() {
            emitted.actions.push(AdjustmentAction::SetColorPicking {
                photo: ctx.owner.photo_ref(),
                mask: ctx.owner.mask,
                component: ctx.component,
                on: !range.color_picking,
            });
        }
        ui.add_enabled_ui(live && sample_count > 0, |ui| {
            let clear_id = format!("colorClear{}", ctx.component);
            let clear = text_button::show_owned(
                ui,
                &clear_id,
                ctx.text.text("Clear"),
                false,
                egui::Id::unique(("mask-color-clear", ctx.owner, ctx.component)),
            );
            if live && sample_count > 0 && clear.clicked() {
                emitted.actions.push(range_edit(ctx.owner, ctx.component, format!("colorClear:{}", ctx.component), RangeEvent::ClearColorSamples));
            }
        });
    });
    component_scalar(ui, model, ctx, ComponentField::Refine, true, emitted);
}

fn object_controls(ui: &mut Ui, model: &Adjustments, ctx: Ctx<'_>, bounds: Option<[f64; 4]>, emitted: &mut Emitted<AdjustmentAction>) {
    let live = real(ui) && ui.is_enabled();
    let key = ui.make_persistent_id(("box-input", ctx.owner, ctx.component, bounds.map(|b| b.map(f64::to_bits))));
    if !real(ui) {
        let (_, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    } else {
        let mut rect = ui.data(|data| data.get_temp::<[f64; 4]>(key)).or(bounds).unwrap_or([0.25, 0.25, 0.75, 0.75]);
        egui::CollapsingHeader::new(ctx.text.text("Object rectangle"))
            .id_salt(("mask-object-rect", ctx.owner, ctx.component, bounds.map(|b| b.map(f64::to_bits))))
            .show(ui, |ui| {
                for (index, (value, label)) in rect.iter_mut().zip(["Left", "Top", "Right", "Bottom"]).enumerate() {
                    let slider = egui::Slider::new(value, 0.0..=1.0).fixed_decimals(3).text(ctx.text.text(label).to_owned());
                    let response = ui.add_enabled(live, slider);
                    let id = format!("slider:objectBounds:{}:{}", ctx.component, label.to_ascii_lowercase());
                    register_response(id, response.rect, &response);
                    let _ = index;
                }
                ui.data_mut(|data| data.insert_temp(key, rect));
                let valid = rect[0] < rect[2] && rect[1] < rect[3];
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled_ui(live && valid, |ui| {
                        let select = text_button::show_owned(
                            ui,
                            &format!("objectSelect{}", ctx.component),
                            ctx.text.text("Select object"),
                            false,
                            egui::Id::unique(("mask-object-select", ctx.owner, ctx.component)),
                        );
                        if live && valid && select.clicked() {
                            emitted.actions.push(range_edit(
                                ctx.owner,
                                ctx.component,
                                format!("objectSelect:{}", ctx.component),
                                RangeEvent::SetObjectBounds { bounds: rect },
                            ));
                        }
                    });
                    ui.add_enabled_ui(live && bounds.is_some(), |ui| {
                        let reset = text_button::show_owned(
                            ui,
                            &format!("objectReset{}", ctx.component),
                            ctx.text.text("Reset"),
                            false,
                            egui::Id::unique(("mask-object-reset", ctx.owner, ctx.component)),
                        );
                        if live && bounds.is_some() && reset.clicked() {
                            emitted.actions.push(range_edit(
                                ctx.owner,
                                ctx.component,
                                format!("objectReset:{}", ctx.component),
                                RangeEvent::ClearObjectBounds,
                            ));
                        }
                    });
                    ui.add_enabled_ui(live && valid, |ui| {
                        let redraw = text_button::show_owned(
                            ui,
                            &format!("objectRedraw{}", ctx.component),
                            ctx.text.text("Redraw"),
                            false,
                            egui::Id::unique(("mask-object-redraw", ctx.owner, ctx.component)),
                        );
                        if live && valid && redraw.clicked() {
                            emitted.actions.push(range_edit(
                                ctx.owner,
                                ctx.component,
                                format!("objectRedraw:{}", ctx.component),
                                RangeEvent::SetObjectBounds { bounds: rect },
                            ));
                        }
                    });
                });
            });
    }
    component_scalar(ui, model, ctx, ComponentField::Edge, true, emitted);
    ui.label(RichText::new(ctx.text.text("− harder border · + softer border")).color(Tokens::get(ui.ctx()).text_dim).size(11.0));
}

/// Controls for one component's shape: luminance/depth range, colour range, object bounds or prompt edge.
pub fn range_controls(ui: &mut Ui, model: &Adjustments, component: usize, range: RangeUi, text: &Labels) -> Emitted<AdjustmentAction> {
    let mut emitted = Emitted::default();
    let Some(mask) = model.header.mask_id() else { return emitted };
    let Some(item) = model.components.get(component) else { return emitted };
    let ctx = Ctx { owner: Owner::new(model.header.photo, mask), component, text };
    let _ = range.workspace;
    match &item.shape {
        ComponentShape::Luminance { lo, hi, .. } => {
            luminance_controls(ui, model, ctx, *lo, *hi, range, &mut emitted);
        }
        ComponentShape::Depth { lo, hi, feather, available } => {
            depth_controls(ui, model, ctx, DepthShape { lo: *lo, hi: *hi, feather: *feather, available: *available }, range, &mut emitted);
        }
        ComponentShape::ColorRange { samples, sample_count, .. } => {
            color_controls(ui, model, ctx, samples, *sample_count, range, &mut emitted);
        }
        ComponentShape::Object { bounds, .. } => {
            object_controls(ui, model, ctx, *bounds, &mut emitted);
        }
        ComponentShape::Prompt { edge } => {
            let spec = ComponentField::Edge.spec();
            let out = engine_scalar(
                ui,
                EngineScalar {
                    spec,
                    current: *edge,
                    owner: ctx.owner,
                    revision: model.revision,
                    component: Some(component),
                    target: EditTarget::ComponentScalar { component, field: ComponentField::Edge },
                    allowed: true,
                    text,
                },
            );
            emitted.actions.extend(out.actions);
            emitted.focus.extend(out.focus);
            ui.label(RichText::new(text.text("− harder border · + softer border")).color(Tokens::get(ui.ctx()).text_dim).size(11.0));
        }
        _ => {}
    }
    if measuring(ui) {
        emitted.actions.clear();
        emitted.focus.clear();
    }
    emitted
}

/// The radial gradient's feather slider.
pub fn radial_feather(ui: &mut Ui, model: &Adjustments, component: usize, text: &Labels) -> Emitted<AdjustmentAction> {
    let mut emitted = Emitted::default();
    let Some(mask) = model.header.mask_id() else { return emitted };
    let Some(ComponentShape::Radial { feather }) = model.components.get(component).map(|c| &c.shape) else {
        return emitted;
    };
    let owner = Owner::new(model.header.photo, mask);
    let out = engine_scalar(
        ui,
        EngineScalar {
            spec: RADIAL_FEATHER_SPEC,
            current: *feather,
            owner,
            revision: model.revision,
            component: None,
            target: EditTarget::RadialFeather { component },
            allowed: true,
            text,
        },
    );
    emitted.actions.extend(out.actions);
    emitted.focus.extend(out.focus);
    if measuring(ui) {
        emitted.actions.clear();
        emitted.focus.clear();
    }
    emitted
}
