//! Pin rendering, focus and activation. A pin may have several screen
//! copies but only one keyboard target. The host supplies the translated name.
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

pub struct Ink {
    pub map_badge: Color32,
    pub map_edge: Color32,
    pub map_edge_hover: Color32,
    pub map_mark_text: Color32,
    pub map_mark_text_on_light: Color32,
    pub map_pin: Color32,
    pub map_pin_selected: Color32,
    pub map_selected_bubble: Color32,
}
#[derive(Default)]
pub struct Hit {
    pub focus: Option<egui::Id>,
    pub direction: Option<egui::Vec2>,
    pub select: Option<egui::Modifiers>,
}
/// The egui id of the pin (or cluster) whose first photo is `first`: pins take the keyboard focus
/// (Tab reaches them, the arrow keys move between them), never the pointer, which the canvas keeps.
pub fn pin_focus_id(first: u64) -> egui::Id {
    egui::Id::unique(("map-pin", first))
}

pub fn target(ui: &egui::Ui, painter: &Painter, first: u64, at: Pos2, label: (&str, usize), busy: bool, accent: Color32) -> Hit {
    let mut result = Hit::default();
    let (name, n_selected) = label;
    let focus =
        ui.interact(Rect::from_center_size(pos2(at.x, at.y - 10.0), vec2(28.0, 28.0)), pin_focus_id(first), Sense::focusable_noninteractive());

    focus.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, n_selected > 0, name));
    // a screen reader's Click selects the pin, as Return does
    ui.ctx().accesskit_node_builder(focus.id, |node| node.add_action(egui::accesskit::Action::Click));
    if !busy && ui.input(|inp| inp.has_accesskit_action_request(focus.id, egui::accesskit::Action::Click)) {
        result.select = Some(egui::Modifiers::NONE);
    }
    if focus.has_focus() && !busy {
        // the app's shortcuts leave this pin its arrows, Return and Space
        result.focus = Some(focus.id);
        painter.circle_stroke(pos2(at.x, at.y - 12.0), 13.0, Stroke::new(2.0, accent));

        // the arrow keys move between pins (not to whatever widget is nearest)
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(focus.id, egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: false });
        });
        let arrow = ui.input_mut(|inp| {
            [
                (egui::Key::ArrowLeft, vec2(-1.0, 0.0)),
                (egui::Key::ArrowRight, vec2(1.0, 0.0)),
                (egui::Key::ArrowUp, vec2(0.0, -1.0)),
                (egui::Key::ArrowDown, vec2(0.0, 1.0)),
            ]
            .into_iter()
            .find(|(k, _)| inp.consume_key(egui::Modifiers::NONE, *k))
            .map(|(_, d)| d)
        });
        if let Some(d) = arrow {
            // egui may have picked a neighbour to focus from the same key: cancel that
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            result.direction = Some(d);
        }
        let enter = ui.input_mut(|inp| {
            let m = inp.modifiers;
            (inp.consume_key(m, egui::Key::Enter) || inp.consume_key(egui::Modifiers::NONE, egui::Key::Space)).then_some(m)
        });
        if let Some(m) = enter {
            result.select = Some(m);
        }
    }

    result
}

pub fn move_focus(ui: &egui::Ui, focusable: &[(u64, Pos2)], movement: Option<(Pos2, egui::Vec2)>) {
    // the nearest pin that way (straight ahead counts more than off to the side)
    if let Some((from, d)) = movement {
        let next = focusable
            .iter()
            .filter_map(|&(first, at)| {
                let v = at - from;
                let ahead = v.x * d.x + v.y * d.y;
                let side = (v.x * d.y - v.y * d.x).abs();
                (ahead > 1.0).then_some((ahead + 2.0 * side, first))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, first)| first);
        if let Some(first) = next {
            ui.memory_mut(|m| m.request_focus(pin_focus_id(first)));
        }
    }
}
pub fn render_single_pin(p: &Painter, t: &Ink, pos: Pos2, selected: bool, hovered: bool) {
    let pin_color = if selected { t.map_pin_selected } else { t.map_pin };
    let border_color = if hovered { t.map_edge_hover } else { t.map_edge };

    // Pin head circle
    let head_center = pos2(pos.x, pos.y - 12.0);
    p.circle_filled(head_center, 7.0, pin_color);
    p.circle_stroke(head_center, 7.0, Stroke::new(1.5, border_color));

    // Center dot
    p.circle_filled(head_center, 2.5, t.map_mark_text);

    // Pin point
    p.line_segment([pos2(pos.x, pos.y - 5.0), pos], Stroke::new(2.0, pin_color));
}

/// A cluster's badge: its photo count, yellow when some of them are selected, and then a small
/// bubble at its top right with how many are selected.
pub fn render_cluster_badge(p: &Painter, t: &Ink, pos: Pos2, count: usize, selected_count: usize, hovered: bool) {
    let selected = selected_count > 0;
    let badge_color = if selected { t.map_pin_selected } else { t.map_badge };
    // (dark on the light yellow, white on the orange)
    let text_color = if selected { t.map_mark_text_on_light } else { t.map_mark_text };
    let border_stroke = Stroke::new(if hovered { 2.0 } else { 1.2 }, if hovered { t.map_edge_hover } else { t.map_edge });

    let label = count.to_string();
    let badge_w = (label.len() as f32 * 8.0 + 16.0).max(28.0);
    let badge_rect = Rect::from_center_size(pos, vec2(badge_w, 22.0));

    p.rect_filled(badge_rect, 11.0, badge_color);
    p.rect_stroke(badge_rect, 11.0, border_stroke, StrokeKind::Inside);
    p.text(pos, Align2::CENTER_CENTER, label, FontId::proportional(12.0), text_color);
    if selected {
        let text = selected_count.to_string();
        let w = (text.len() as f32 * 6.5 + 8.0).max(16.0);
        let bubble = Rect::from_center_size(pos2(badge_rect.right() - 2.0, badge_rect.top() - 2.0), vec2(w, 16.0));
        p.rect_filled(bubble, 8.0, t.map_selected_bubble);
        p.rect_stroke(bubble, 8.0, Stroke::new(1.0, t.map_edge_hover), StrokeKind::Inside);
        p.text(bubble.center(), Align2::CENTER_CENTER, text, FontId::proportional(10.0), t.map_mark_text);
    }
}
