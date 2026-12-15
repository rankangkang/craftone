//! Keyboard focus, temporary overlay and virtual horizontal filmstrip.
use super::Palette;
use egui::{Align2, Id, Rect, Sense, Stroke, Ui, pos2, vec2};
use lightcraft_workspace_api::{Order, Photo, PhotoRef};
/// A filmstrip cell's file-name label: names longer than 14 characters are cut to 13 and an
/// ellipsis. Counts characters, not bytes, so a CJK name is never cut inside a character (#266).
pub fn film_label(name: &str) -> String {
    if name.chars().nth(14).is_some() { format!("{}…", name.chars().take(13).collect::<String>()) } else { name.to_string() }
}

/// The strip and comparison tiles share one thumbnail slot per photo. They
/// must agree on the pixel bucket even on fractional and Retina displays.
pub fn film_thumb_edge(ppp: f32) -> usize {
    (256.0 * ppp.min(2.0) / 2.0) as usize * 2
}

fn opener() -> Id {
    Id::unique("workspace-film-opener")
}

pub fn remember_opener(ui: &Ui, id: Id) {
    ui.data_mut(|d| d.insert_temp(opener(), id));
}

#[derive(Clone, Debug, Default)]
pub struct Strip {
    pub peek: bool,
    pub manual_strip: bool,
    leave_edge: bool,
    focus_strip: bool,
    pub strip_had_focus: bool,
    last: Option<PhotoRef>,
}
impl Strip {
    pub fn toggle(&mut self, pinned: &mut bool) -> bool {
        self.manual_strip = !*pinned && !self.manual_strip;
        *pinned = false;
        self.peek = self.manual_strip;
        self.focus_strip = self.manual_strip;
        self.peek
    }
    pub fn dismiss(&mut self, ctx: &egui::Context) {
        self.manual_strip = false;
        self.leave_edge = true;
        self.peek = false;
        if let Some(opener) = ctx.data(|d| d.get_temp::<Id>(opener())) {
            ctx.memory_mut(|m| m.request_focus(opener));
        }
    }
    pub fn follow(&mut self, ctx: &egui::Context, active: Option<PhotoRef>) {
        if self.last != active
            && let Some(last) = self.last
            && ctx.memory(|m| m.has_focus(Id::unique(("film", last.id))))
        {
            self.focus_strip = true;
        }
        self.last = active;
    }
    pub fn overlay(&mut self, ui: &mut Ui, enabled: bool, height: f32, dragging: bool) -> Option<Rect> {
        if !enabled {
            self.peek = false;
            self.manual_strip = false;
            self.strip_had_focus = false;
            return None;
        }
        let canvas = ui.max_rect();
        let height = height.min(canvas.height());
        let strip = Rect::from_min_max(pos2(canvas.left(), canvas.bottom() - height), canvas.max);
        let trigger = Rect::from_min_max(pos2(canvas.left(), canvas.bottom() - 8.0), canvas.max);
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let at_edge = pointer.is_some_and(|p| trigger.contains(p));
        self.leave_edge &= at_edge;
        let focused = ui.memory(|m| m.focused());
        let retained_focus = focused.is_some() && focused == ui.data(|d| d.get_temp(Id::unique("workspace-film-focus")));
        self.strip_had_focus = retained_focus || self.focus_strip;
        let held = ui.input(|i| i.pointer.primary_down() || i.modifiers.shift || i.modifiers.command);
        self.peek = self.manual_strip
            || at_edge && !self.leave_edge
            || self.peek && (pointer.is_some_and(|p| strip.contains(p)) || retained_focus || held || dragging);
        if self.peek {
            let _shield = ui.interact(strip, ui.scope_id().with("film-background"), Sense::CLICK);
            Some(strip)
        } else {
            None
        }
    }
    /// The active thumbnail may enter the scrolled viewport a pass after the strip opens.
    /// Keep the request until the corresponding focusable response actually exists.
    pub fn focus(&mut self, response: &egui::Response, active: bool, visible: bool) {
        if active && visible && self.focus_strip {
            response.request_focus();
            self.focus_strip = false;
        }
        if response.has_focus() {
            // Photo navigation already moves the selection and requests its new
            // cell. Do not let directional focus move one extra widget at frame end.
            response.ctx.memory_mut(|m| {
                m.set_focus_lock_filter(response.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() })
            });
            self.strip_had_focus = true;
            response.ctx.data_mut(|d| d.insert_temp(Id::unique("workspace-film-focus"), response.id));
        }
    }
}
pub fn pinned(full: Rect, visible: bool, height: f32, compact: bool) -> Rect {
    // At high interface scales a full-size strip can take half the photo area.
    // Reserve room for thumbnail names and marks, then give space back to the photo.
    let max_height = if compact { (full.height() * 0.30).max(92.).min(full.height()) } else { full.height() };
    let height = if visible { height.min(max_height) } else { 0.0 };
    Rect::from_min_max(full.min, pos2(full.right(), full.bottom() - height))
}
pub fn background(ui: &Ui, r: Rect, t: &Palette, workspace: bool) {
    ui.painter().rect_filled(r, 0.0, if workspace { t.inset } else { t.canvas });
    ui.painter().rect_filled(
        Rect::from_min_size(r.min, vec2(r.width(), if workspace { 1. } else { 4. })),
        0.0,
        if workspace { t.divider } else { egui::Color32::from_gray(0x20) },
    );
}
pub fn scroll(scoped: bool) -> egui::ScrollArea {
    egui::ScrollArea::horizontal().id_salt(("filmstrip", scoped)).scroll_source(super::sheet::WHEEL_OFF).auto_shrink([false, false])
}
pub struct Window {
    pub range: std::ops::Range<usize>,
    area: Rect,
    viewport: Rect,
}
const WIDTH: f32 = 120.;
impl Window {
    pub fn cell(&self, i: usize) -> (Rect, bool) {
        let rect = Rect::from_min_size(pos2(self.area.left() + i as f32 * WIDTH, self.area.top()), vec2(WIDTH, self.area.height()));
        (rect, rect.translate(-self.area.min.to_vec2()).intersects(self.viewport))
    }
}
pub fn window(ui: &mut Ui, vp: Rect, r: Rect, order: Order, follow: bool, wheel: egui::Vec2) -> Window {
    let cell_w = WIDTH;
    if wheel != egui::Vec2::ZERO {
        ui.scroll_with_delta_animation(wheel, egui::style::ScrollAnimation::none());
    }
    let (area, _) = ui.allocate_exact_size(vec2(order.len as f32 * cell_w, r.height() - 16.0), Sense::hover());
    let cell = |i: usize| Rect::from_min_size(pos2(area.left() + i as f32 * cell_w, area.top()), vec2(cell_w, area.height()));
    if follow
        && let Some(i) = order.position
        && (i as f32 * cell_w < vp.left() || (i + 1) as f32 * cell_w > vp.right())
    {
        ui.scroll_to_rect(cell(i), Some(egui::Align::Center));
    }
    // Keep four thumbnails warm on each side, even in six-figure catalogs.
    let start = ((vp.left() / cell_w) as usize).saturating_sub(4);
    let end = ((vp.right() / cell_w).ceil() as usize + 4).min(order.len);

    Window { range: start..end, area, viewport: vp }
}
pub fn target(ui: &Ui, cr: Rect, row: Photo, caption: &str) -> egui::Response {
    let resp = ui.interact(cr, Id::unique(("film", row.key.id)), Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, resp.enabled(), row.selected, caption));
    resp
}
pub fn mount(ui: &Ui, t: &Palette, resp: &egui::Response, ph: Photo, names: bool, stock: Option<egui::Color32>) -> Rect {
    let cr = resp.rect;
    let p = ui.painter();
    let selected = ph.selected;
    if let Some(fill) = stock {
        p.rect_filled(cr, 0., fill);
    } else {
        let fill = if selected {
            t.cell_selected
        } else if resp.hovered() {
            t.hover
        } else {
            t.cell
        };
        p.rect_filled(cr.shrink2(vec2(0.5, 0.)), 0., fill);
        if ph.active || resp.has_focus() {
            p.rect_stroke(cr.shrink(1.), 0., Stroke::new(1.5, t.ring_active), egui::StrokeKind::Inside);
        }
    }
    if names {
        let name = ph.name.rsplit_once('.').map(|(n, _)| n).unwrap_or(ph.name);
        p.with_clip_rect(Rect::from_min_max(cr.min, pos2(cr.right() - 34., cr.bottom()))).text(
            pos2(cr.left() + 8.0, cr.top() + 10.0),
            Align2::LEFT_CENTER,
            film_label(name),
            t.font(10.0),
            t.text_dim,
        );
        p.text(pos2(cr.right() - 8.0, cr.top() + 10.0), Align2::RIGHT_CENTER, ph.format, t.semibold(8.5), t.text_dim);
    }
    if stock.is_none() {
        Rect::from_min_max(cr.min + vec2(6., if names { 21. } else { 6. }), cr.max - vec2(6., 21.))
    } else {
        Rect::from_min_max(cr.min + vec2(10.0, 22.0), cr.max - vec2(10.0, 8.0))
    }
}
