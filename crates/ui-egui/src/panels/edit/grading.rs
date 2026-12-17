use craft::ui::buttons::IconButton;
use craft::ui::contract::{Props as _, Show as _};
use craft::ui::primitives::{Glyph, IconSpec};
use craft::ui::style::UiTokens;
#[cfg(test)]
use serde_json::json;

use super::sliders::control;
use super::{Align2, Color32, DevelopSettings, Icon, LightcraftApp, Mesh, PhotoId, Pos2, Rect, Sense, Stroke, Tokens, Vertex, paint, pos2, vec2};
use crate::workspace::editing;

// ------------------------------------------------------------------------------ colour grading

/// The colour grading tabs: key, tooltip, icon.
const GRADING_TABS: [(&str, &str, Icon); 4] = [
    ("3way", "3-Way", Icon::GradeAll),
    ("shadows", "Shadows", Icon::GradeShadows),
    ("midtones", "Midtones", Icon::GradeMidtones),
    ("highlights", "Highlights", Icon::GradeHighlights),
];

/// The wheels, in the order of `UiState::grading_hidden`.
const GRADING_WHEELS: [(&str, &str); 3] = [("shadows", "Shadows"), ("midtones", "Midtones"), ("highlights", "Highlights")];

fn eye_measuring(ui: &egui::Ui) -> bool {
    ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx())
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
        // Keep the always-mounted Tab stop quiet at rest, but reveal its eye in
        // the very pass keyboard focus arrives, without needing a prior hover.
        if self.visible || painter.ctx().memory(|memory| memory.has_focus(self.id)) {
            paint(painter, Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), if self.hidden { Icon::EyeOff } else { Icon::Eye }, color);
        }
    }
}

/// Keep an eye-origin press out of the overlapping native wheel, including its
/// release frame (egui clears press_origin on release) and cancellation frames.
fn eye_owns_pointer(ui: &egui::Ui, key: &str, eye: Rect) -> bool {
    if eye_measuring(ui) {
        return false;
    }
    let id = egui::Id::unique(("wheelEyePress", key));
    let began = ui.input(|input| {
        input.events.iter().any(|event| {
            matches!(event,
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, .. } if eye.contains(*pos)
            )
        })
    });
    let owned = began || ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    let down = ui.input(|input| input.pointer.primary_down());
    ui.data_mut(|data| data.insert_temp(id, owned && down));
    owned
}

fn wheel_eye(app: &mut LightcraftApp, ui: &mut egui::Ui, photo: PhotoId, i: usize, key: &str, eye: Rect, visible: bool) {
    let hidden = app.ui.grading_hidden_for(photo).get(i).copied().unwrap_or(false);
    // A press started for one photo must not activate an eye after switching photos.
    let id = egui::Id::unique(("wheelEye", photo.0, key));
    let glyph = WheelEyeGlyph { id, visible: visible || hidden, hidden };
    let tooltip = crate::i18n::tr(if hidden { "Show this wheel's effect" } else { "Hide this wheel's effect" });
    let shown = IconButton::new(IconSpec::glyph(&glyph))
        .id(id)
        .label(crate::i18n::tr("Show / hide"))
        .description(format!("{}: {}", crate::i18n::tr(GRADING_WHEELS[i].1), tooltip))
        .tooltip(tooltip)
        .selected(hidden)
        .enabled(ui.is_enabled())
        .show_at(ui, eye);
    if eye_measuring(ui) {
        return;
    }
    crate::widgets::register_response(format!("wheelEye:{key}"), eye, &shown.response);
    if ui.is_enabled() && shown.clicked() {
        app.ui.set_grading_hidden(photo, i, !hidden);
    }
}

pub(super) fn grading(app: &mut LightcraftApp, ui: &mut egui::Ui, d: &DevelopSettings, photo: PhotoId) {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let mode = GRADING_TABS.iter().find(|(k, ..)| *k == app.ui.grading_mode).map_or("3way", |(k, ..)| *k);
    egui::Frame::NONE.inner_margin(crate::widgets::panel_row(ui)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap.inline;
            for (key, tip, icon) in GRADING_TABS {
                if crate::widgets::icon_button(ui, &format!("grading-{key}"), icon, vec2(28.0, 28.0), key == mode, true, crate::i18n::tr(tip))
                    .clicked()
                {
                    app.ui.grading_mode = key.to_string();
                }
            }
        });
    });
    let w = ui.available_width();
    if mode == "3way" {
        // three wheels of one size: midtones on top, shadows and highlights below
        let rad = 40.0;
        let (area, _) = ui.allocate_exact_size(vec2(w, 276.0), Sense::hover());
        let at = [
            pos2(area.left() + w * 0.28, area.top() + 196.0),
            pos2(area.center().x, area.top() + 70.0),
            pos2(area.left() + w * 0.72, area.top() + 196.0),
        ];
        for (i, c) in at.into_iter().enumerate() {
            grading_wheel(app, ui, d, photo, i, c, rad, true);
        }
        for c in ["grading.shadows.lum", "grading.midtones.lum", "grading.highlights.lum"] {
            control(app, ui, d, c, true);
        }
    } else {
        let i = GRADING_WHEELS.iter().position(|(k, _)| *k == mode).unwrap_or(1);
        let rad = (w * 0.3).clamp(40.0, 80.0);
        let (area, _) = ui.allocate_exact_size(vec2(w, rad * 2.0 + 40.0), Sense::hover());
        grading_wheel(app, ui, d, photo, i, pos2(area.center().x, area.top() + rad + 10.0), rad, false);
        for part in ["hue", "sat", "lum"] {
            control(app, ui, d, &format!("grading.{mode}.{part}"), true);
        }
    }
    for c in ["grading.blending", "grading.balance"] {
        control(app, ui, d, c, true);
    }
}

/// One colour grading wheel (`i` into [`GRADING_WHEELS`]) centred on `c`: drag to pick hue and
/// saturation, double-click to reset, and an eye at its bottom-left corner that hides its effect
/// on the photo for viewing. `readout`: show hue and saturation centred above the wheel while
/// hovered (3-Way); otherwise the wheel is the large one and gets saturation guide rings.
#[allow(clippy::too_many_arguments)]
fn grading_wheel(app: &mut LightcraftApp, ui: &mut egui::Ui, d: &DevelopSettings, photo: PhotoId, i: usize, c: Pos2, rad: f32, readout: bool) {
    let t = Tokens::get(ui.ctx());
    let Some(&(key, label)) = GRADING_WHEELS.get(i) else { return };
    let wh = match key {
        "shadows" => d.grading.shadows,
        "midtones" => d.grading.midtones,
        _ => d.grading.highlights,
    };
    let hidden = app.ui.grading_hidden_for(photo).get(i).copied().unwrap_or(false);
    let r = Rect::from_center_size(c, vec2(rad * 2.0, rad * 2.0));
    // the corners (eye, readout) count as the wheel for hovering
    let zone = r.expand(10.0);
    let eye = Rect::from_center_size(r.left_bottom() + vec2(2.0, -2.0), vec2(16.0, 16.0));
    let wheel_input = !eye_measuring(ui) && ui.is_enabled() && !eye_owns_pointer(ui, key, eye);
    let hovering = ui.rect_contains_pointer(zone);
    // The panel paints the wheel; the framework senses it (press, drag, double-click, its node and tooltip). A
    // measuring run senses nothing.
    let target = crate::panels::detail::host::live(ui).then(|| {
        crate::panels::detail::host::target(
            ui,
            ("wheel", key),
            r,
            crate::panels::detail::host::Target::new(format!("{} {key}", crate::i18n::tr("Color wheel")))
                .tooltip(crate::i18n::tr(
                    "Drag to set hue and saturation. Hold Shift to keep the hue, Cmd/Ctrl to keep the saturation, Alt/Option to fine-adjust. Double-click to reset.",
                ))
                .drag(),
        )
    });
    let resp = target.as_ref().map_or_else(|| ui.response(), |target| target.response.clone());
    let double_clicked = target.as_ref().is_some_and(crate::panels::detail::host::HostOutput::double_clicked);
    // the release of a drag (the framework's response reports no drag_stopped on that pass)
    let drag_ended = resp.drag_stopped() || target.as_ref().is_some_and(crate::panels::detail::host::HostOutput::drag_ended);
    if let Some(target) = &target {
        crate::widgets::register_response(format!("wheel:{key}"), r, &target.response);
    }
    paint_wheel(ui.painter(), c, rad);
    if hidden {
        ui.painter().circle_filled(c, rad, Color32::from_black_alpha(150));
    }
    // the large single wheel: dashed rings at 25 / 50 / 75 % saturation to judge strength by eye
    if !readout {
        for f in [0.25f32, 0.5, 0.75] {
            let ring_rad = rad * f;
            let n = (ring_rad * std::f32::consts::TAU / 2.0).max(8.0) as usize;
            let ring: Vec<Pos2> = (0..=n).map(|k| c + egui::Vec2::angled(k as f32 / n as f32 * std::f32::consts::TAU) * ring_rad).collect();
            ui.painter().extend(egui::Shape::dashed_line(&ring, Stroke::new(0.8, Color32::from_white_alpha(45)), 4.0, 3.5));
        }
    }
    let a = (wh.hue as f32).to_radians();
    let dot = c + vec2(a.cos(), -a.sin()) * rad * (wh.sat as f32 / 100.0);
    // Modifiers (as in Lightroom): Shift keeps the hue, Cmd/Ctrl keeps the saturation, Alt moves
    // the puck a tenth as far as the pointer. Pressing or releasing one mid-drag re-grabs the
    // puck as it is at that moment.
    let grab_id = egui::Id::unique(("wheelGrab", app.session.library_generation(), photo, key));
    let mods = ui.input(|i| WheelMods::from_modifiers(i.modifiers));
    let pointer = if wheel_input { wheel_pointer(ui, &resp) } else { None };
    let grab = match pointer {
        Some(q) if resp.dragged() || resp.clicked() => {
            let held = ui.data(|m| m.get_temp::<WheelGrab>(grab_id)).filter(|g| g.mods == mods && !resp.drag_started());
            Some(held.unwrap_or_else(|| {
                // a fine drag counts the pointer's travel from the press, not from the frame
                // egui first called it a drag
                let origin = if resp.drag_started() { ui.input(|i| i.pointer.press_origin()).unwrap_or(q) } else { q };
                let g = WheelGrab::new(mods, wh.hue as f32, wh.sat as f32, origin - c, rad);
                ui.data_mut(|m| m.insert_temp(grab_id, g));
                g
            }))
        }
        _ => {
            // (a measuring run of the wheel senses nothing: it leaves the grab of a drag under way alone)
            if target.is_some() {
                ui.data_mut(|m| m.remove::<WheelGrab>(grab_id));
            }
            None
        }
    };
    use lightcraft_workspace_ui::develop::{Wheel, guides};
    guides(ui, &crate::workspace::sheet::palette(ui, &t), Wheel { center: c, dot, radius: rad, hidden, grab }, crate::i18n::tr(label));
    if wheel_input && resp.drag_started() {
        editing::begin(app, key, &crate::i18n::tr_format!("{label} Grading", label = label), lightcraft_workspace_api::edit::Object::Global);
    }
    let held = editing::live(app, key);
    if wheel_input
        && !double_clicked
        && ((resp.dragged() && held) || resp.clicked())
        && let Some(q) = pointer
    {
        let (hue, sat) = grab.map_or_else(|| wheel_pick(q - c, rad, None), |g| g.pick(q - c, rad));
        let (cmd, p) = lightcraft_workspace_runtime::edit::grading(key, hue, sat);
        let _ = app.run(cmd, p);
    }
    if drag_ended && held {
        editing::close(app, key, ui.input(|i| i.key_pressed(egui::Key::Escape)));
    }
    // released, or Esc (egui ends a drag on it)
    if drag_ended
        && let Some(held) = ui.ctx().data_mut(|m| m.remove_temp::<WheelCapture>(egui::Id::unique(WHEEL_CAPTURE)))
        && !held.dropped
    {
        give_pointer_back(ui.ctx(), held.origin);
    }
    if wheel_input && double_clicked {
        let (cmd, p) = lightcraft_workspace_runtime::edit::grading(key, 0., 0.);
        let _ = app.run(cmd, p);
    }
    // hue and saturation readout: centred above the wheel, shown like the eye (no fade)
    if readout && (hovering || resp.dragged()) {
        // set a little below the gap's midpoint: the eye reads it as centred there
        ui.painter().text(
            pos2(c.x, r.top() - 13.0),
            Align2::CENTER_CENTER,
            format!("H {}°  S {}", wh.hue.round() as i64, wh.sat.round() as i64),
            t.font(11.0),
            t.text_label,
        );
    }
    // Always mounted for natural Tab reach; the glyph reveals on hover, hidden
    // preview state, or focus. No native eye click owner remains underneath it.
    wheel_eye(app, ui, photo, i, key, eye, hovering);
}

#[cfg(test)]
pub(crate) use lightcraft_workspace_ui::develop::WheelLock;
pub(crate) use lightcraft_workspace_ui::develop::{WheelGrab, WheelMods, wheel_pick};

/// A wheel drag holds the pointer, as in Lightroom (issue #1899): it is hidden for the drag, the
/// puck follows the mouse's own travel, and on release the pointer is back where the button went
/// down, so a long (Alt) drag doesn't leave it far from the wheels. On macOS the pointer is locked
/// in place for the drag; elsewhere it moves unseen and is put back. The browser can't move it
/// (eframe's web host ignores the command), so there it only shows again where the drag ended.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct WheelCapture {
    /// Where the button went down: the pointer goes back there.
    origin: Pos2,
    /// Where the pointer would be had it been free: where the drag began plus the travel since.
    pos: Pos2,
    /// Let go early (the window lost focus): the rest of this drag leaves the wheel alone.
    dropped: bool,
    /// The pass that last drew the dragged wheel.
    pass: u64,
}

/// One wheel is dragged at a time, so one capture for them all.
const WHEEL_CAPTURE: &str = "wheelCapture";

/// The mouse's travel this frame: the pointer's, or, while the pointer stands still (locked, or
/// against a screen edge), the raw motion the host reports.
fn wheel_travel(delta: egui::Vec2, motion: Option<egui::Vec2>) -> egui::Vec2 {
    if delta != egui::Vec2::ZERO {
        return delta;
    }
    motion.filter(|m| m.x.is_finite() && m.y.is_finite()).unwrap_or(egui::Vec2::ZERO)
}

/// Where the wheel `resp` reads the pointer this frame: where it clicked, or for a drag the held
/// pointer ([`WheelCapture`]), `None` once a lost focus let go of it (Esc ends the drag itself:
/// egui stops a drag on Esc).
fn wheel_pointer(ui: &egui::Ui, resp: &egui::Response) -> Option<Pos2> {
    let q = resp.interact_pointer_pos()?;
    if !resp.dragged() {
        return Some(q);
    }
    let ctx = ui.ctx();
    let id = egui::Id::unique(WHEEL_CAPTURE);
    let held = ctx.data(|m| m.get_temp::<WheelCapture>(id)).filter(|_| !resp.drag_started());
    let mut cap = held.unwrap_or_else(|| {
        if cfg!(target_os = "macos") {
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(egui::CursorGrab::Locked));
        }
        WheelCapture { origin: ui.input(|i| i.pointer.press_origin()).unwrap_or(q), pos: q, ..Default::default() }
    });
    cap.pass = ctx.cumulative_pass_nr();
    if !cap.dropped {
        let (travel, unfocused) = ui.input(|i| {
            // the event, not `focused`: a click that activates the window may land before its focus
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

/// Unlock and show the pointer a wheel drag held, back at `origin`.
fn give_pointer_back(ctx: &egui::Context, origin: Pos2) {
    if cfg!(target_os = "macos") {
        ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(egui::CursorGrab::None));
    }
    if cfg!(not(target_arch = "wasm32")) {
        ctx.send_viewport_cmd(egui::ViewportCommand::CursorPosition(origin));
    }
}

/// Once a frame, after the panels: a held pointer stays hidden over whatever set its own cursor,
/// and is given back if no wheel drew this pass (the flyout closed or the view changed under the
/// drag), so it is never left locked or hidden.
pub(crate) fn wheel_pointer_frame_end(ctx: &egui::Context) {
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

/// The picture of a grading wheel: a hue disc whose rim is fully saturated display sRGB at full
/// brightness, fading to a neutral grey at the centre. It is built from concentric rings so the
/// saturation ramps evenly with the radius instead of one fan of triangles blending each hue
/// straight into grey (which made the whole disc look muddy, issue #77). Only the drawing:
/// what a position means for the edit is [`wheel_pick`].
pub(crate) fn wheel_mesh(c: Pos2, rad: f32) -> Mesh {
    const SEGMENTS: u32 = 72;
    const RINGS: u32 = 12;
    /// Brightness (HSV value) at the centre; the rim is 1.0.
    const CENTRE_V: f32 = 0.6;
    let colour = |hue_deg: f32, t: f32| {
        let rgb = lightcraft_color::perceptual::hsv_to_rgb(hue_deg, t, CENTRE_V + (1.0 - CENTRE_V) * t);
        let u = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        Color32::from_rgb(u(rgb[0]), u(rgb[1]), u(rgb[2]))
    };
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex { pos: c, uv: Pos2::ZERO, color: colour(0.0, 0.0) });
    // ring k (1..=RINGS) holds SEGMENTS + 1 vertices starting at index 1 + (k - 1) * (SEGMENTS + 1)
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

#[cfg(test)]
#[path = "grading_wheel_eye_port_tests.rs"]
mod grading_wheel_eye_port_tests;
