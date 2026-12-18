//! Standalone Color Grading view: three-way and single wheels, eyes and typed actions.
use craft::ui::buttons::IconButton;
use craft::ui::contract::{Props as _, Show as _};
use craft::ui::primitives::{Glyph, IconSpec};
use craft::ui::style::UiTokens;
use egui::epaint::{Mesh, Vertex};
use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use lightcraft_workspace_api::{
    PhotoRef,
    grading::{Action, Grading, Mode, Wheel, WheelState},
};

use crate::{
    basic::{self, Placed, Scope},
    develop::{Wheel as WheelGuide, WheelGrab, WheelMods, guides, wheel_pick},
    form::measuring,
    icons::{Icon, paint},
    labels::Labels,
    registry::register_response,
    target,
    theme::Tokens,
};

pub const WHEELS: [(&str, &str); 3] = [("shadows", "Shadows"), ("midtones", "Midtones"), ("highlights", "Highlights")];

pub const KEYS: &[&str] = &[
    "3-Way",
    "Color wheel",
    "Drag to set hue and saturation. Hold Shift to keep the hue, Cmd/Ctrl to keep the saturation, Alt/Option to fine-adjust. Double-click to reset.",
    "Hide this wheel's effect",
    "Highlights",
    "Midtones",
    "Shadows",
    "Show / hide",
    "Show this wheel's effect",
];

const PANEL_LEFT: f32 = 24.0;
const PANEL_RIGHT: f32 = 22.0;
const WHEEL_CAPTURE: &str = "wheelCapture";

fn panel_margin(top: f32, bottom: f32) -> egui::Margin {
    egui::Margin { left: PANEL_LEFT as i8, right: PANEL_RIGHT as i8, top: top as i8, bottom: bottom as i8 }
}

fn panel_row(ui: &Ui) -> egui::Margin {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    panel_margin(gap.row, gap.row)
}

fn mode_icon(mode: Mode) -> Icon {
    match mode {
        Mode::ThreeWay => Icon::GradeAll,
        Mode::Shadows => Icon::GradeShadows,
        Mode::Midtones => Icon::GradeMidtones,
        Mode::Highlights => Icon::GradeHighlights,
    }
}

/// One rendered grading section: actions and scalar rows for the host adapter.
pub struct Shown {
    pub actions: Vec<Action>,
    pub rows: Vec<Placed>,
}

/// Complete Color Grading section, preserving the original layout, ids and pointer behavior.
pub fn show(ui: &mut Ui, model: &Grading, scope: Scope, text: &Labels, options: crate::text_field::Options<'_>) -> Shown {
    let mut shown = Shown { actions: Vec::new(), rows: Vec::new() };
    ui.push_id(("grading", model.photo), |ui| {
        let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
        egui::Frame::NONE.inner_margin(panel_row(ui)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap.inline;
                for mode in Mode::ALL {
                    let button = crate::icon_button::show(
                        ui,
                        &format!("grading-{}", mode.key()),
                        mode_icon(mode),
                        vec2(28.0, 28.0),
                        model.mode == mode,
                        ui.is_enabled(),
                        text.text(mode.label()),
                    );
                    if button.clicked() {
                        shown.actions.push(Action::SetMode { photo: model.photo, mode });
                    }
                }
            });
        });
        let w = ui.available_width();
        if model.mode == Mode::ThreeWay {
            let rad = 40.0;
            let (area, _) = ui.allocate_exact_size(vec2(w, 276.0), Sense::hover());
            let at = [
                pos2(area.left() + w * 0.28, area.top() + 196.0),
                pos2(area.center().x, area.top() + 70.0),
                pos2(area.left() + w * 0.72, area.top() + 196.0),
            ];
            for (i, center) in at.into_iter().enumerate() {
                if let Some(wheel) = Wheel::ALL.get(i) {
                    wheel_view(
                        ui,
                        WheelSpec { photo: model.photo, wheel: *wheel, state: model.wheels[i], center, radius: rad, readout: true, text },
                        &mut shown.actions,
                    );
                }
            }
        } else {
            let wheel = model.mode.wheel().unwrap_or(Wheel::Midtones);
            let i = wheel.index();
            let rad = (w * 0.3).clamp(40.0, 80.0);
            let (area, _) = ui.allocate_exact_size(vec2(w, rad * 2.0 + 40.0), Sense::hover());
            wheel_view(
                ui,
                WheelSpec {
                    photo: model.photo,
                    wheel,
                    state: model.wheels[i],
                    center: pos2(area.center().x, area.top() + rad + 10.0),
                    radius: rad,
                    readout: false,
                    text,
                },
                &mut shown.actions,
            );
        }
        for (index, scalar) in model.scalars.iter().enumerate() {
            shown.rows.push(basic::scalar(ui, scalar, index, scope, text, options));
        }
    });
    shown
}

fn eye_measuring(ui: &Ui) -> bool {
    measuring(ui)
}

/// Only the original drawing is local. The public IconButton owns sensing, Tab,
/// focus indication, primary-release activation, cancellation and accessibility.
#[derive(craft::ui::contract::MemoProps)]
struct WheelEyeGlyph {
    id: egui::Id,
    visible: bool,
    hidden: bool,
}

impl Glyph for WheelEyeGlyph {
    fn paint(&self, painter: &egui::Painter, _: &UiTokens, rect: Rect, color: Color32, _: bool) {
        if self.visible || painter.ctx().memory(|memory| memory.has_focus(self.id)) {
            paint(painter, Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), if self.hidden { Icon::EyeOff } else { Icon::Eye }, color);
        }
    }
}

/// Keep an eye-origin press out of the overlapping native wheel, including its
/// release frame and cancellation frames.
fn eye_owns_pointer(ui: &Ui, photo: PhotoRef, key: &str, eye: Rect) -> bool {
    if eye_measuring(ui) {
        return false;
    }
    let id = egui::Id::unique(("wheelEyePress", photo, key));
    let began = ui.input(|input| {
        input.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, .. } if eye.contains(*pos)
            )
        })
    });
    let owned = began || ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    let down = ui.input(|input| input.pointer.primary_down());
    ui.data_mut(|data| data.insert_temp(id, owned && down));
    owned
}

fn wheel_eye(ui: &mut Ui, spec: WheelSpec<'_>, eye: Rect, visible: bool, actions: &mut Vec<Action>) {
    if eye_measuring(ui) {
        return;
    }
    let hidden = spec.state.hidden;
    let id = egui::Id::unique(("wheelEye", spec.photo, spec.wheel.key()));
    let glyph = WheelEyeGlyph { id, visible: visible || hidden, hidden };
    let tooltip = spec.text.text(if hidden { "Show this wheel's effect" } else { "Hide this wheel's effect" }).to_owned();
    let shown = IconButton::new(IconSpec::glyph(&glyph))
        .id(id)
        .label(spec.text.text("Show / hide").to_owned())
        .description(format!("{}: {tooltip}", spec.text.text(spec.wheel.label())))
        .tooltip(tooltip)
        .selected(hidden)
        .enabled(ui.is_enabled())
        .show_at(ui, eye);
    register_response(format!("wheelEye:{}", spec.wheel.key()), eye, &shown.response);
    if ui.is_enabled() && shown.clicked() {
        actions.push(Action::ToggleHidden { photo: spec.photo, wheel: spec.wheel });
    }
}

struct WheelSpec<'a> {
    photo: PhotoRef,
    wheel: Wheel,
    state: WheelState,
    center: Pos2,
    radius: f32,
    readout: bool,
    text: &'a Labels,
}

fn wheel_view(ui: &mut Ui, spec: WheelSpec<'_>, actions: &mut Vec<Action>) {
    let t = Tokens::get(ui.ctx());
    let WheelSpec { photo, wheel, state, center: c, radius: rad, readout, text } = spec;
    let key = wheel.key();
    let label = text.text(wheel.label());
    let real = target::live(ui);
    let r = Rect::from_center_size(c, vec2(rad * 2.0, rad * 2.0));
    let zone = r.expand(10.0);
    let eye = Rect::from_center_size(r.left_bottom() + vec2(2.0, -2.0), vec2(16.0, 16.0));
    let hovering = real && ui.rect_contains_pointer(zone);
    let target = real.then(|| {
        target::target(
            ui,
            ("wheel", photo, key),
            r,
            target::Target::new(format!("{} {key}", text.text("Color wheel")))
                .tooltip(text.text(
                    "Drag to set hue and saturation. Hold Shift to keep the hue, Cmd/Ctrl to keep the saturation, Alt/Option to fine-adjust. Double-click to reset.",
                ))
                .drag(),
        )
    });
    let resp = target.as_ref().map_or_else(|| ui.response(), |target| target.response.clone());
    let double_clicked = target.as_ref().is_some_and(target::HostOutput::double_clicked);
    let drag_ended = resp.drag_stopped() || target.as_ref().is_some_and(target::HostOutput::drag_ended);
    let cancelled = target.as_ref().is_some_and(target::HostOutput::cancelled) || ui.input(|i| i.key_pressed(egui::Key::Escape));
    if let Some(target) = &target {
        register_response(format!("wheel:{key}"), r, &target.response);
    }
    paint_wheel(ui.painter(), c, rad);
    if state.hidden {
        ui.painter().circle_filled(c, rad, Color32::from_black_alpha(150));
    }
    if !readout {
        for f in [0.25f32, 0.5, 0.75] {
            let ring_rad = rad * f;
            let n = (ring_rad * std::f32::consts::TAU / 2.0).max(8.0) as usize;
            let ring: Vec<Pos2> = (0..=n).map(|k| c + egui::Vec2::angled(k as f32 / n as f32 * std::f32::consts::TAU) * ring_rad).collect();
            ui.painter().extend(egui::Shape::dashed_line(&ring, Stroke::new(0.8, Color32::from_white_alpha(45)), 4.0, 3.5));
        }
    }
    let a = state.hue.to_radians();
    let dot = c + vec2(a.cos(), -a.sin()) * rad * (state.sat / 100.0);
    let grab_id = egui::Id::unique(("wheelGrab", photo, key));
    let mods = ui.input(|i| WheelMods::from_modifiers(i.modifiers));
    let wheel_input = real && ui.is_enabled() && !eye_owns_pointer(ui, photo, key, eye);
    let pointer = if wheel_input { wheel_pointer(ui, &resp, photo, key) } else { None };
    let grab = if real {
        match pointer {
            Some(q) if resp.dragged() || resp.clicked() => {
                let held = ui.data(|m| m.get_temp::<WheelGrab>(grab_id)).filter(|g| g.mods == mods && !resp.drag_started());
                Some(held.unwrap_or_else(|| {
                    let origin = if resp.drag_started() { ui.input(|i| i.pointer.press_origin()).unwrap_or(q) } else { q };
                    let g = WheelGrab::new(mods, state.hue, state.sat, origin - c, rad);
                    ui.data_mut(|m| m.insert_temp(grab_id, g));
                    g
                }))
            }
            _ => {
                // A measuring run senses nothing and leaves a drag under way alone.
                ui.data_mut(|m| m.remove::<WheelGrab>(grab_id));
                None
            }
        }
    } else {
        None
    };
    guides(ui, &crate::theme::palette(ui, &t), WheelGuide { center: c, dot, radius: rad, hidden: state.hidden, grab }, label);
    if wheel_input && resp.drag_started() {
        actions.push(Action::BeginDrag { photo, wheel });
    }
    if wheel_input
        && !double_clicked
        && ((resp.dragged() && grab.is_some()) || resp.clicked())
        && let Some(q) = pointer
    {
        let (hue, sat) = grab.map_or_else(|| wheel_pick(q - c, rad, None), |g| g.pick(q - c, rad));
        actions.push(Action::UpdateDrag { photo, wheel, hue, sat });
    }
    if real && drag_ended {
        let id = egui::Id::unique(WHEEL_CAPTURE);
        let held = ui.ctx().data_mut(|m| {
            let held = m.get_temp::<WheelCapture>(id).filter(|cap| cap.owner == photo && cap.wheel == key)?;
            m.remove::<WheelCapture>(id);
            Some(held)
        });
        if let Some(held) = held
            && !held.dropped
        {
            give_pointer_back(ui.ctx(), held.origin);
        }
        if wheel_input {
            actions.push(if cancelled { Action::CancelDrag { photo, wheel } } else { Action::EndDrag { photo, wheel } });
        }
    }
    if wheel_input && double_clicked {
        actions.push(Action::Reset { photo, wheel });
    }
    if readout && (hovering || resp.dragged()) {
        ui.painter().text(
            pos2(c.x, r.top() - 13.0),
            Align2::CENTER_CENTER,
            format!("H {}°  S {}", state.hue.round() as i64, state.sat.round() as i64),
            t.font(11.0),
            t.text_label,
        );
    }
    wheel_eye(ui, WheelSpec { photo, wheel, state, center: c, radius: rad, readout, text }, eye, hovering, actions);
}

/// A wheel drag holds the pointer, as in Lightroom: hidden for the drag, the puck follows the mouse's
/// own travel, and on release the pointer is back where the button went down. On macOS the pointer is
/// locked; elsewhere it moves unseen and is put back. The browser only shows it again.
#[derive(Clone, Copy, Debug, PartialEq)]
struct WheelCapture {
    owner: PhotoRef,
    wheel: &'static str,
    origin: Pos2,
    pos: Pos2,
    dropped: bool,
    pass: u64,
}

fn wheel_travel(delta: egui::Vec2, motion: Option<egui::Vec2>) -> egui::Vec2 {
    if delta != egui::Vec2::ZERO {
        return delta;
    }
    motion.filter(|m| m.x.is_finite() && m.y.is_finite()).unwrap_or(egui::Vec2::ZERO)
}

fn wheel_pointer(ui: &Ui, resp: &egui::Response, owner: PhotoRef, wheel: &'static str) -> Option<Pos2> {
    let q = resp.interact_pointer_pos()?;
    if !resp.dragged() {
        return Some(q);
    }
    let ctx = ui.ctx();
    let id = egui::Id::unique(WHEEL_CAPTURE);
    let old = ctx.data(|m| m.get_temp::<WheelCapture>(id));
    let held = old.filter(|cap| cap.owner == owner && cap.wheel == wheel && !resp.drag_started());
    let mut cap = held.unwrap_or_else(|| {
        if let Some(old) = old
            && !old.dropped
        {
            give_pointer_back(ctx, old.origin);
        }
        if cfg!(target_os = "macos") {
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(egui::CursorGrab::Locked));
        }
        WheelCapture { owner, wheel, origin: ui.input(|i| i.pointer.press_origin()).unwrap_or(q), pos: q, dropped: false, pass: 0 }
    });
    cap.pass = ctx.cumulative_pass_nr();
    if !cap.dropped {
        let (travel, unfocused) = ui.input(|i| {
            let unfocused = i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(false)));
            (wheel_travel(i.pointer.delta(), i.pointer.motion()), unfocused)
        });
        if !resp.drag_started() {
            cap.pos += travel;
        }
        if unfocused {
            give_pointer_back(ctx, cap.origin);
            cap.dropped = true;
        } else {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
    }
    ctx.data_mut(|m| m.insert_temp(id, cap));
    (!cap.dropped).then_some(cap.pos)
}

fn give_pointer_back(ctx: &egui::Context, origin: Pos2) {
    if cfg!(target_os = "macos") {
        ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(egui::CursorGrab::None));
    }
    if cfg!(not(target_arch = "wasm32")) {
        ctx.send_viewport_cmd(egui::ViewportCommand::CursorPosition(origin));
    }
}

/// Once a frame, after the panels: a held pointer stays hidden over whatever set its own cursor,
/// and is given back if no wheel drew this pass, so it is never left locked or hidden.
pub fn wheel_pointer_frame_end(ctx: &egui::Context) {
    let id = egui::Id::unique(WHEEL_CAPTURE);
    let Some(cap) = ctx.data(|m| m.get_temp::<WheelCapture>(id)) else { return };
    if cap.pass != ctx.cumulative_pass_nr() {
        ctx.data_mut(|m| m.remove::<WheelCapture>(id));
        if !cap.dropped {
            give_pointer_back(ctx, cap.origin);
        }
    } else if !cap.dropped {
        ctx.set_cursor_icon(egui::CursorIcon::None);
    }
}

fn paint_wheel(p: &egui::Painter, c: Pos2, rad: f32) {
    p.add(wheel_mesh(c, rad));
    p.circle_stroke(c, rad, Stroke::new(1.0, Color32::from_gray(40)));
}

/// The hue disc: a pure-math HSV to display-sRGB mesh, built from concentric rings.
pub fn wheel_mesh(c: Pos2, rad: f32) -> Mesh {
    const SEGMENTS: u32 = 72;
    const RINGS: u32 = 12;
    const CENTRE_V: f32 = 0.6;
    let colour = |hue_deg: f32, t: f32| {
        let rgb = hsv_to_rgb(hue_deg, t, CENTRE_V + (1.0 - CENTRE_V) * t);
        let u = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        Color32::from_rgb(u(rgb[0]), u(rgb[1]), u(rgb[2]))
    };
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex { pos: c, uv: Pos2::ZERO, color: colour(0.0, 0.0) });
    let row = SEGMENTS + 1;
    for k in 1..=RINGS {
        let t = k as f32 / RINGS as f32;
        for i in 0..=SEGMENTS {
            let a = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
            mesh.vertices.push(Vertex { pos: c + vec2(a.cos(), -a.sin()) * rad * t, uv: Pos2::ZERO, color: colour(a.to_degrees(), t) });
        }
    }
    for i in 0..SEGMENTS {
        mesh.indices.extend([0, 1 + i, 2 + i]);
    }
    for k in 1..RINGS {
        let inner = 1 + (k - 1) * row;
        let outer = inner + row;
        for i in 0..SEGMENTS {
            mesh.indices.extend([inner + i, outer + i, outer + i + 1, inner + i, outer + i + 1, inner + i + 1]);
        }
    }
    mesh
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let c = v * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r + m, g + m, b + m]
}
