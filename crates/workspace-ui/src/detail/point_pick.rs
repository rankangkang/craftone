//! Point-picker canvas cursor painting and keyboard interaction.

use egui::{EventFilter, Id, Key, Modifiers, Pos2, Rect, Sense, Ui, vec2};
use lightcraft_workspace_api::{
    PhotoRef,
    detail::{
        Point,
        point_pick::{Intent, KEY_BIG_STEP, KEY_STEP, Picker, Space, initial_cursor, step_cursor, visible_bounds},
    },
};

use super::{Projection, api_rect};
use crate::{text::Text, theme::Tokens};

/// The stand-in's key on the canvas (`canvas_keys::id`).
pub const CURSOR_KEY: &str = "pick";
const PLACE_KEY: &str = "lc-point-pick-place";
const FOCUSED_KEY: &str = "lc-point-pick-focused";
const RETRY_KEY: &str = "lc-point-pick-retry";

fn place_key() -> Id {
    Id::unique(PLACE_KEY)
}

fn focused_key() -> Id {
    Id::unique(FOCUSED_KEY)
}

fn retry_key() -> Id {
    Id::unique(RETRY_KEY)
}

/// The egui id of the picker cursor stand-in.
pub fn cursor_id(key: &str) -> Id {
    Id::unique("lc-canvas-handle").with(key)
}

/// Whether `tool` is one of the five point pickers.
pub fn is_picker(tool: &str) -> bool {
    Picker::from_tool(tool).is_some()
}

/// The picker armed by `tool`.
pub fn picker_for_tool(tool: &str) -> Option<Picker> {
    Picker::from_tool(tool)
}

/// The screen point `at` in the picker's sampling space.
pub fn sample_point(picker: Picker, projection: &dyn Projection, at: Pos2) -> Point {
    match picker.space() {
        Space::Photo => projection.photo_point(at),
        Space::Corrected => projection.norm(at),
        Space::Mask => projection.mask_point(at),
    }
}

/// What one frame of keys did to the cursor stand-in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KeyInput {
    pub delta: Option<(f64, f64)>,
    pub activated: bool,
}

/// The host bridge for focusable canvas stand-ins.
pub trait Keys {
    fn id(&self, key: &str) -> Id;
    fn position_text(&self, x: f64, y: f64) -> String;
    fn read(&mut self, ui: &Ui, key: &str) -> KeyInput;
    fn show(&mut self, ui: &mut Ui, key: &str, name: &str, value: String, at: Pos2);
}

/// Standalone egui implementation of the focusable canvas cursor.
#[derive(Default)]
pub struct DefaultKeys;

impl Keys for DefaultKeys {
    fn id(&self, key: &str) -> Id {
        cursor_id(key)
    }

    fn position_text(&self, x: f64, y: f64) -> String {
        let pct = |v: f64| if v.is_finite() { (v * 100.0).round() as i64 } else { 0 };
        format!("x {}%, y {}%", pct(x), pct(y))
    }

    fn read(&mut self, ui: &Ui, key: &str) -> KeyInput {
        let id = cursor_id(key);
        if !ui.memory(|m| m.has_focus(id)) {
            return KeyInput::default();
        }
        let mut out = KeyInput::default();
        ui.input_mut(|i| {
            let shift = i.modifiers.shift;
            let modifiers = if shift { Modifiers::SHIFT } else { Modifiers::NONE };
            let step = if shift { KEY_BIG_STEP } else { KEY_STEP };
            let (mut dx, mut dy) = (0.0, 0.0);
            if i.consume_key(modifiers, Key::ArrowLeft) {
                dx -= step;
            }
            if i.consume_key(modifiers, Key::ArrowRight) {
                dx += step;
            }
            if i.consume_key(modifiers, Key::ArrowUp) {
                dy -= step;
            }
            if i.consume_key(modifiers, Key::ArrowDown) {
                dy += step;
            }
            if dx != 0.0 || dy != 0.0 {
                out.delta = Some((dx, dy));
            }
            out.activated = i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Space);
        });
        out
    }

    fn show(&mut self, ui: &mut Ui, key: &str, name: &str, value: String, at: Pos2) {
        let id = cursor_id(key);
        let rect = Rect::from_center_size(at, vec2(14.0, 14.0));
        let resp = ui.interact(rect, id, Sense::focusable_noninteractive());
        let label = name.to_string();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.clone()));
        ui.ctx().accesskit_node_builder(id, |node| {
            node.set_value(value);
        });
        crate::registry::register(ui, format!("canvasHandle:{key}"), rect);
        if resp.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(id, EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: false });
            });
            let accent = ui.visuals().selection.stroke.color;
            ui.painter().circle_stroke(at, 9.0, egui::Stroke::new(2.0, accent));
            ui.painter().circle_stroke(at, 11.0, egui::Stroke::new(1.0, egui::Color32::BLACK));
        }
    }
}

/// Draw the keyboard cursor for the armed picker, clamp it to the visible photo, move it by
/// arrows and report a pick when Return or Space activates it.
pub fn cursor(
    ui: &mut Ui,
    photo: PhotoRef,
    picker: Picker,
    projection: &dyn Projection,
    visible: Rect,
    keys: &mut dyn Keys,
    text: &dyn Text,
) -> Option<Intent> {
    if crate::form::measuring(ui) {
        return None;
    }
    let shown = projection.rect();
    let bounds = visible_bounds(api_rect(shown), api_rect(visible))?;
    let tool = picker.tool();
    let mut point = match ui.data(|d| d.get_temp::<(String, f64, f64)>(place_key())) {
        Some((stored, x, y)) if stored == tool => Point::new(x, y),
        _ => initial_cursor(api_rect(shown), api_rect(visible))?,
    };
    point = bounds.clamp(point);
    let input = keys.read(ui, CURSOR_KEY);
    let moved = input.delta.is_some();
    if let Some((dx, dy)) = input.delta {
        point = step_cursor(point, (dx, dy), bounds);
    }
    let at = egui::pos2(shown.left() + point.x as f32 * shown.width(), shown.top() + point.y as f32 * shown.height());
    keys.show(ui, CURSOR_KEY, text.label(picker.cursor()), keys.position_text(point.x, point.y), at);
    ui.data_mut(|d| d.insert_temp(place_key(), (tool.to_string(), point.x, point.y)));
    let id = keys.id(CURSOR_KEY);
    if ui.memory(|m| m.has_focus(id)) {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(id, EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: false });
        });
        let stroke = egui::Stroke::new(1.5, Tokens::get(ui.ctx()).accent);
        for d in [vec2(16.0, 0.0), vec2(0.0, 16.0)] {
            ui.painter().line_segment([at - d, at + d], stroke);
        }
        ui.data_mut(|d| d.insert_temp(focused_key(), tool.to_string()));
    } else {
        ui.data_mut(|d| d.remove_temp::<String>(focused_key()));
    }
    if input.activated {
        Some(Intent::Confirm { photo, picker, point: sample_point(picker, projection, at) })
    } else if moved {
        Some(Intent::Move { photo, picker, point: sample_point(picker, projection, at) })
    } else {
        None
    }
}

/// Explicitly cancel the armed picker and put its focus back when the picker ends.
pub fn cancel(ui: &Ui, photo: PhotoRef, picker: Picker) -> Intent {
    if !crate::form::measuring(ui) {
        ui.data_mut(|d| {
            d.remove_temp::<(String, f64, f64)>(place_key());
            d.remove_temp::<String>(focused_key());
        });
    }
    Intent::Cancel { photo, picker }
}

/// Forget the cursor place and focus, for a picker ended under another tool's overlay.
pub fn forget_focus(ui: &Ui) {
    if crate::form::measuring(ui) {
        return;
    }
    ui.data_mut(|d| {
        d.remove_temp::<(String, f64, f64)>(place_key());
        d.remove_temp::<String>(focused_key());
    });
}

/// Host focus hooks for restoring keyboard focus to the button that armed the picker.
pub trait FocusHost {
    fn button_id(&self, picker: Picker) -> Option<Id>;
    fn request_focus(&self, ctx: &egui::Context, id: Id);
}

/// After the picker whose cursor held the focus has ended, focus goes back to the button that
/// armed it. The request is retried for a few passes because a pick can relayout that button.
pub fn restore_focus(ui: &Ui, host: &dyn FocusHost) {
    if crate::form::measuring(ui) {
        return;
    }
    ui.data_mut(|d| d.remove_temp::<(String, f64, f64)>(place_key()));
    const TRIES: u8 = 3;
    let (tool, left) = match ui.data_mut(|d| d.remove_temp::<String>(focused_key())) {
        Some(tool) => (tool, TRIES),
        None => match ui.data_mut(|d| d.get_temp::<(String, u8)>(retry_key())) {
            Some((tool, left)) if left > 0 => (tool, left),
            _ => return,
        },
    };
    ui.data_mut(|d| d.remove_temp::<(String, u8)>(retry_key()));
    let focused = ui.memory(|m| m.focused());
    if focused.is_some_and(|f| f != cursor_id(CURSOR_KEY)) {
        return;
    }
    let Some(hit) = Picker::from_tool(&tool).and_then(|picker| host.button_id(picker)) else {
        return;
    };
    if focused == Some(hit) {
        return;
    }
    if ui.input(|i| i.key_down(Key::Enter) || i.key_down(Key::Space)) {
        ui.data_mut(|d| d.insert_temp(retry_key(), (tool, left)));
        return;
    }
    host.request_focus(ui.ctx(), hit);
    ui.data_mut(|d| d.insert_temp(retry_key(), (tool, left - 1)));
}
