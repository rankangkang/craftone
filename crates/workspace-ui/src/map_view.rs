//! Complete map surfaces over geographic presentation snapshots. The host resolves projection
//! and tile queries between input and paint phases; no callback can expose an engine object.
use crate::{
    form::{measuring, register},
    icons::{self, Icon},
    labels::Labels,
    places, registry,
    text_field::{self, Ending, TextField},
    theme::Tokens,
};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use lightcraft_workspace_api::{PhotoRef, geometry::Rect as ApiRect, map as v};
pub const TOOLBAR_H: f32 = v::TOOLBAR_H;
pub const FILTER_BAR_H: f32 = v::FILTER_BAR_H;
pub const NAVIGATOR_W: f32 = 220.;
pub const MIN_MAP_W: f32 = 240.;

fn api_rect(rect: Rect) -> ApiRect {
    ApiRect::new(rect.min.x, rect.min.y, rect.max.x, rect.max.y)
}

fn egui_rect(rect: ApiRect) -> Rect {
    Rect::from_min_max(pos2(rect.min_x, rect.min_y), pos2(rect.max_x, rect.max_y))
}

fn api_point(point: Pos2) -> v::Point {
    v::Point { x: f64::from(point.x), y: f64::from(point.y) }
}

fn egui_point(point: v::Point) -> Pos2 {
    pos2(point.x as f32, point.y as f32)
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinDrag {
    pub library: u64,
    pub id: u64,
    pub grab: egui::Vec2,
    pub at: Pos2,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocationDrag {
    pub library: u64,
    pub revision: u64,
    pub id: u64,
    pub handle: v::Handle,
    pub at: Pos2,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Gestures {
    pub pin: Option<PinDrag>,
    pub location: Option<LocationDrag>,
}
pub struct Canvas {
    pub rect: Rect,
    pub zone: Rect,
    pub response: egui::Response,
}
pub fn canvas(ui: &mut egui::Ui, rect: Rect, filter: bool) -> Canvas {
    let sense = if measuring(ui) { Sense::hover() } else { Sense::click_and_drag() };
    let response = ui.allocate_rect(rect, sense);
    register(ui, "map:canvas", rect);
    let top = if filter { rect.top() + crate::map::heights(rect.width())[0] } else { rect.top() };
    let zone = Rect::from_min_max(pos2(rect.left(), top), pos2(rect.right(), (rect.bottom() - crate::map::heights(rect.width())[1]).max(top)));
    Canvas { rect, zone, response }
}
fn local(at: Pos2, rect: Rect) -> v::Point {
    v::Point { x: f64::from(at.x - rect.left()), y: f64::from(at.y - rect.top()) }
}
fn screen(at: v::Point, rect: Rect) -> Pos2 {
    rect.min + vec2(at.x as f32, at.y as f32)
}
fn hit(pins: &[v::Pin], at: v::Point) -> Option<usize> {
    let mut best = None;
    for (i, p) in pins.iter().enumerate() {
        let d = (p.center.x - at.x).hypot(p.center.y - at.y);
        if d <= 16. && best.is_none_or(|(old, _)| d <= old) {
            best = Some((d, i))
        }
    }
    best.map(|(_, i)| i)
}
pub struct NavigationInput {
    pub movement: Vec<v::Navigation>,
    pub operation: Option<v::Request>,
    pub intents: Vec<v::CanvasIntent>,
}
pub struct NavigationModel<'a> {
    pub pins: &'a v::Pins,
    pub circles: &'a v::Circles,
    pub view: v::View,
    pub max_zoom: f64,
    pub locked: bool,
    pub carrying: bool,
    /// A hover card or other overlay over the map that takes the pointer.
    pub blocked: Option<Rect>,
    /// The wheel is over the canvas (including through a toast painted over it).
    pub wheel_over: bool,
}
pub fn navigate(ui: &egui::Ui, canvas: &Canvas, model: NavigationModel<'_>, state: &mut Gestures) -> NavigationInput {
    let mut out = NavigationInput { movement: Vec::new(), operation: None, intents: Vec::new() };
    if measuring(ui) {
        return out;
    }
    let NavigationModel { pins, circles, view, max_zoom, locked, carrying, blocked, wheel_over } = model;
    let resp = &canvas.response;
    let pointer = ui.input(|i| i.pointer.latest_pos());
    let blocked = blocked.is_some_and(|r| pointer.is_some_and(|p| r.contains(p)));
    if state.pin.is_some_and(|d| d.library != pins.library) {
        state.pin = None
    }
    if state.location.is_some_and(|d| d.library != circles.library || d.revision != circles.revision) {
        state.location = None
    }
    if !blocked && resp.drag_started() {
        state.location = None;
        state.pin = None;
        if !locked && let Some(origin) = ui.input(|i| i.pointer.press_origin()) {
            if let Some(c) = circles.rows.iter().find(|c| c.active) {
                let center = screen(c.center, canvas.rect);
                let radius = center + vec2(c.radius, 0.);
                let handle = if origin.distance(radius) <= 9. {
                    Some((v::Handle::Radius, radius))
                } else if origin.distance(center) <= 9. {
                    Some((v::Handle::Centre, center))
                } else {
                    None
                };
                if let Some((handle, at)) = handle {
                    state.location = Some(LocationDrag { library: circles.library, revision: circles.revision, id: c.id, handle, at })
                }
            }
            if state.location.is_none()
                && !carrying
                && let Some(i) = hit(&pins.rows, local(origin, canvas.rect))
                && let [id] = pins.rows[i].ids[..]
            {
                let at = screen(pins.rows[i].center, canvas.rect);
                state.pin = Some(PinDrag { library: pins.library, id, grab: at - origin, at });
            }
        }
    } else if !resp.dragged() && !resp.drag_stopped() {
        state.pin = None;
        state.location = None;
    }
    if let Some(d) = state.location.as_mut()
        && let Some(at) = pointer
    {
        d.at = at;
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing)
    }
    if let Some(d) = state.pin.as_mut()
        && let Some(at) = pointer
    {
        d.at = at + d.grab;
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing)
    }
    let busy = state.location.is_some();
    if !blocked && resp.dragged() && !resp.drag_started() && state.pin.is_none() && !busy {
        let d = resp.drag_delta();
        let delta = v::Point { x: f64::from(d.x), y: f64::from(d.y) };
        out.movement.push(v::Navigation::Pan(delta));
        out.intents.push(v::CanvasIntent::Pan { delta });
    }
    let hovered = (!blocked).then(|| pointer.filter(|p| canvas.rect.contains(*p)).and_then(|p| hit(&pins.rows, local(p, canvas.rect)))).flatten();
    if !blocked && (resp.hovered() || wheel_over) {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        let dz = if resp.double_clicked() && hovered.is_none() {
            1.
        } else if scroll.abs() > 0.5 {
            f64::from(scroll) * 0.005
        } else {
            0.
        };
        if dz != 0. {
            let zoom = (view.zoom + dz).clamp(v::min_zoom(max_zoom), max_zoom);
            let anchor = pointer
                .filter(|p| canvas.rect.contains(*p))
                .map_or(v::Point { x: view.size[0] / 2., y: view.size[1] / 2. }, |p| local(p, canvas.rect));
            out.movement.push(v::Navigation::Zoom { anchor, zoom });
            if resp.double_clicked() && hovered.is_none() {
                out.intents.push(v::CanvasIntent::DoubleClick { photo: None });
            } else {
                out.intents.push(v::CanvasIntent::Wheel { anchor, delta: dz });
            }
        }
    }
    if resp.drag_stopped() {
        if let Some(d) = state.location.take() {
            if pointer.is_some_and(|p| canvas.zone.contains(p)) {
                out.operation = Some(v::Request {
                    library: d.library,
                    operation: v::Operation::MoveLocation {
                        revision: d.revision,
                        movement: v::LocationMove { id: d.id, handle: d.handle, at: local(d.at, canvas.rect) },
                        view,
                    },
                })
            }
        } else if let Some(d) = state.pin.take()
            && pointer.is_some_and(|p| canvas.zone.contains(p))
        {
            let at = local(d.at, canvas.rect);
            out.intents.push(v::CanvasIntent::MovePin { library: d.library, id: d.id, view, at });
            out.operation = Some(v::Request { library: d.library, operation: v::Operation::Place { ids: std::sync::Arc::from([d.id]), view, at } })
        }
    }
    out
}
pub struct PinInput {
    pub clicked: Option<(std::sync::Arc<[u64]>, egui::Modifiers)>,
    pub double_clicked_photo: Option<u64>,
    pub zoom_target: Option<([f64; 2], f64)>,
    pub hovered: Option<usize>,
    pub focused: Option<(usize, Pos2)>,
    pub card_step: i64,
    pub intents: Vec<v::CanvasIntent>,
    move_from: Option<(Pos2, egui::Vec2)>,
    pub drawn: Vec<(usize, Pos2)>,
}
pub struct PinOptions {
    pub busy: bool,
    pub moving: Option<u64>,
    pub locked: bool,
    pub zoom: f64,
    /// A hover card or other overlay over the map that takes the pointer.
    pub blocked: Option<Rect>,
}
pub fn pins(ui: &egui::Ui, painter: &Painter, model: &v::Pins, canvas: &Canvas, options: PinOptions, labels: &Labels) -> PinInput {
    let clusters = &model.rows;
    let mut input = PinInput {
        clicked: None,
        double_clicked_photo: None,
        zoom_target: None,
        hovered: None,
        focused: None,
        card_step: 0,
        intents: Vec::new(),
        move_from: None,
        drawn: Vec::new(),
    };
    if measuring(ui) {
        return input;
    }
    let pointer = canvas.response.hover_pos().filter(|p| !options.blocked.is_some_and(|r| r.contains(*p)));
    let t = Tokens::get(ui.ctx());
    let busy = options.busy;
    let hovered = if busy { None } else { pointer.filter(|p| canvas.rect.contains(*p)).and_then(|p| hit(clusters, local(p, canvas.rect))) };
    let mut focusable = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (i, c) in clusters.iter().enumerate() {
        let at = screen(c.center, canvas.rect);
        let selected = model.selected[i];
        input.drawn.push((i, at));
        if let Some(first) = c.ids.first() {
            register(ui, format!("map:pin:{first}"), Rect::from_center_size(at, vec2(32., 32.)));
        }
        let hover = hovered == Some(i);
        if let Some(&first) = c.ids.first()
            && canvas.rect.contains(at)
            && seen.insert(first)
        {
            focusable.push((first, at));
            // Shift+← / → step a focused group's hover card; a single pin has no card to step
            let mut step = 0;
            if c.ids.len() > 1 && ui.memory(|m| m.has_focus(places::pin_focus_id(first))) {
                step = ui.input_mut(|inp| {
                    i64::from(inp.consume_key(egui::Modifiers::SHIFT, egui::Key::ArrowRight))
                        - i64::from(inp.consume_key(egui::Modifiers::SHIFT, egui::Key::ArrowLeft))
                });
            }
            let name = match c.ids.len() {
                1 if selected > 0 => labels.text("Photo pin, selected").to_string(),
                1 => labels.text("Photo pin").to_string(),
                n => labels.format("Group of {n} photos, {selected} selected", &[("n", n.to_string()), ("selected", selected.to_string())]),
            };
            let h = places::target(ui, painter, first, at, (&name, selected), busy, t.accent);
            if h.focus.is_some() {
                input.focused = Some((i, at));
                if c.ids.len() > 1 {
                    input.card_step = step;
                }
                if let Some(dir) = h.direction {
                    input.move_from = Some((at, dir))
                }
            }
            if let Some(m) = h.select {
                input.clicked = Some((c.ids.clone(), m));
                input.intents.push(v::CanvasIntent::Select { library: model.library, ids: c.ids.clone(), add: m.command });
            }
        }
        if let [id] = c.ids[..] {
            if options.moving == Some(id) {
                painter.circle_stroke(pos2(at.x, at.y - 12.), 7., Stroke::new(1.5, t.map_edge_hover.gamma_multiply(0.5)));
                continue;
            }
            places::render_single_pin(painter, &ink(&t), at, selected > 0, hover)
        } else {
            places::render_cluster_badge(painter, &ink(&t), at, c.ids.len(), selected, hover)
        }
        if !hover {
            continue;
        }
        input.hovered = Some(i);
        ui.ctx().set_cursor_icon(if c.ids.len() == 1 && !options.locked { egui::CursorIcon::Grab } else { egui::CursorIcon::PointingHand });
        if canvas.response.double_clicked() {
            match c.ids[..] {
                [id] => {
                    input.double_clicked_photo = Some(id);
                    input.intents.push(v::CanvasIntent::DoubleClick { photo: Some(id) });
                }
                _ => {
                    let zoom = options.zoom.round() + 2.;
                    input.zoom_target = Some((c.position, zoom));
                    input.intents.push(v::CanvasIntent::ZoomTo { position: c.position, zoom });
                }
            }
        }
        if canvas.response.clicked() && !canvas.response.double_clicked() {
            let modifiers = ui.input(|i| i.modifiers);
            input.clicked = Some((c.ids.clone(), modifiers));
            input.intents.push(v::CanvasIntent::Select { library: model.library, ids: c.ids.clone(), add: modifiers.command });
        }
    }
    places::move_focus(ui, &focusable, input.move_from);
    input
}

pub fn ink(t: &Tokens) -> places::Ink {
    places::Ink {
        map_badge: t.map_badge,
        map_edge: t.map_edge,
        map_edge_hover: t.map_edge_hover,
        map_mark_text: t.map_mark_text,
        map_mark_text_on_light: t.map_mark_text_on_light,
        map_pin: t.map_pin,
        map_pin_selected: t.map_pin_selected,
        map_selected_bubble: t.map_selected_bubble,
    }
}
pub fn legend(ui: &mut egui::Ui, canvas: Rect, labels: &Labels) {
    legend_at(ui, legend_box(canvas), labels);
}
pub fn legend_at(ui: &mut egui::Ui, legend_rect: Rect, labels: &Labels) {
    let t = Tokens::get(ui.ctx());
    let p = ui.painter();

    p.rect_filled(legend_rect, 6.0, t.chrome);
    p.rect_stroke(legend_rect, 6.0, Stroke::new(1.0, t.divider), StrokeKind::Inside);

    let items = [(t.map_pin, "Unselected photo"), (t.map_pin_selected, "Selected photo"), (t.map_badge, "Group / cluster")];

    for (i, (color, text)) in items.iter().enumerate() {
        let y = legend_rect.top() + 20.0 + i as f32 * 28.0;
        p.circle_filled(pos2(legend_rect.left() + 20.0, y), 5.0, *color);
        p.text(pos2(legend_rect.left() + 34.0, y), Align2::LEFT_CENTER, labels.text(text), FontId::proportional(11.0), t.text);
    }
}
/// The legend's box: above the tile credit (which sits just above the toolbar and must stay visible).
pub fn legend_box(canvas: Rect) -> Rect {
    egui_rect(v::legend_box(api_rect(canvas)))
}
pub fn drop_indicator(p: &Painter, t: &Tokens, at: Pos2, n: usize) {
    p.circle_stroke(at, 20.0, Stroke::new(2.0, t.accent.gamma_multiply(0.8)));
    places::render_single_pin(p, &ink(t), at, true, true);
    if n > 1 {
        let text = if n > 9999 { format!("{}k", n / 1000) } else { n.to_string() };
        let w = (text.len() as f32 * 6.5 + 10.0).max(18.0);
        let bubble = Rect::from_center_size(pos2(at.x + 12.0, at.y - 22.0), vec2(w, 16.0));
        p.rect_filled(bubble, 8.0, t.accent);
        p.text(bubble.center(), Align2::CENTER_CENTER, text, FontId::proportional(10.5), t.map_mark_text);
    }
}
pub fn keep_on_map(pin: Pos2, rect: Rect) -> Pos2 {
    if !(pin.x.is_finite() && pin.y.is_finite()) {
        return rect.center();
    }
    let lo = (rect.min + vec2(8.0, 8.0)).min(rect.center());
    let hi = (rect.max - vec2(8.0, 8.0)).max(rect.center());
    pin.clamp(lo, hi)
}

/// Visible on Map follows the view once it rests (a pan or zoom doesn't refilter the filmstrip
pub fn loupe(ui: &mut egui::Ui, pin_pos: Pos2, ph: &v::Card, active: &mut bool, labels: &Labels) -> bool {
    if measuring(ui) {
        return false;
    }
    let mut open = false;
    let t = Tokens::get(ui.ctx());
    let card_w = 230.0;
    let card_h = 100.0;
    let card_rect = Rect::from_min_size(pos2(pin_pos.x - card_w / 2.0, pin_pos.y - card_h - 18.0), vec2(card_w, card_h));

    let p = ui.painter();
    p.rect_filled(card_rect, 6.0, t.chrome);
    p.rect_stroke(card_rect, 6.0, Stroke::new(1.2, t.divider), StrokeKind::Inside);

    let mut card_ui = ui.new_child(egui::UiBuilder::new().max_rect(card_rect));

    card_ui.vertical(|ui| {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(&ph.name).strong().color(t.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(8.0);
                if ui.button("X").clicked() {
                    *active = false;
                }
            });
        });

        ui.add_space(4.0);
        if let Some(ref cap) = ph.captured {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(egui::RichText::new(cap).small().color(t.text_dim));
            });
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            if ui.button(labels.text("Open in Detail")).clicked() {
                open = true;
            }
        });
    });
    open
}
pub fn private_note(ui: &mut egui::Ui, canvas_rect: Rect, name: &str, labels: &Labels) -> bool {
    if measuring(ui) {
        return false;
    }
    let text = labels.format("In private location “{name}”", &[("name", name.to_owned())]);
    gate_note(ui, canvas_rect, &text, labels)
}

/// The Map view's tile-hold note (private location and/or incomplete saved locations), with Show Map.
pub fn gate_note(ui: &mut egui::Ui, canvas_rect: Rect, text: &str, labels: &Labels) -> bool {
    if measuring(ui) {
        return false;
    }
    let t = Tokens::get(ui.ctx());
    let galley = ui.painter().layout(text.to_owned(), FontId::proportional(12.0), t.text, (canvas_rect.width() - 80.0).max(120.0));
    let button_h = 24.0;
    let size = vec2(galley.size().x.max(120.0) + 24.0, galley.size().y + button_h + 30.0);
    let card = Rect::from_center_size(canvas_rect.center(), size);
    ui.painter().rect_filled(card, 6.0, t.chrome);
    ui.painter().rect_stroke(card, 6.0, Stroke::new(1.0, t.divider), StrokeKind::Inside);
    let label_at = pos2(card.center().x - galley.size().x / 2.0, card.top() + 12.0);
    let label_bottom = label_at.y + galley.size().y;
    ui.painter().galley(label_at, galley, t.text);
    register(ui, "map:privateNote", card);
    let below = Rect::from_min_max(pos2(card.left(), label_bottom + 6.0), card.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(below));
    child.vertical_centered(|ui| crate::text_button::show(ui, "showPrivateMapView", labels.text("Show Map"), false).clicked()).inner
}

pub struct CircleOptions {
    pub locked: bool,
    pub view: v::View,
}
pub struct CircleOutput {
    pub drawn: Vec<(u64, Pos2, f32, bool)>,
    pub operation: Option<v::Request>,
    pub focused: Option<egui::Id>,
}
pub fn circles(ui: &egui::Ui, painter: &Painter, canvas: Rect, model: &v::Circles, options: CircleOptions, labels: &Labels) -> CircleOutput {
    let t = Tokens::get(painter.ctx());
    let mut drawn = Vec::new();
    let mut operation = None;
    let mut focused = None;
    for l in &model.rows {
        let c = screen(l.center, canvas);
        let r = l.radius;
        if !canvas.expand(r).contains(c) && !canvas.intersects(Rect::from_center_size(c, vec2(2. * r, 2. * r))) {
            continue;
        }
        let colour = if l.private { t.map_location_private } else { t.map_location };
        painter.circle_filled(c, r.max(3.), colour.gamma_multiply(if l.active { 0.16 } else { 0.08 }));
        painter.circle_stroke(c, r.max(3.), Stroke::new(if l.active { 2. } else { 1.5 }, colour.gamma_multiply(0.85)));
        painter.text(pos2(c.x, c.y - r.max(3.) - 4.), Align2::CENTER_BOTTOM, &l.name, FontId::proportional(11.5), t.map_location_label);
        if l.active && !options.locked {
            for h in [c, pos2(c.x + r, c.y)] {
                painter.circle(h, 5., t.map_edge_hover, Stroke::new(1.5, colour));
            }
        }
        if l.active && !options.locked && !crate::form::measuring(ui) {
            for (kind, at, label) in [(v::Handle::Centre, c, "Move saved location"), (v::Handle::Radius, pos2(c.x + r, c.y), "Resize saved location")]
            {
                let id = egui::Id::unique(("map-location-handle", model.library, l.id, kind == v::Handle::Radius));
                let response = ui.interact(Rect::from_center_size(at, vec2(24., 24.)), id, Sense::focusable_noninteractive());
                response
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), format!("{}: {}", l.name, labels.text(label))));
                ui.ctx().accesskit_node_builder(id, |n| {
                    n.set_value(if kind == v::Handle::Radius {
                        format!("{:.0} m", l.radius_m)
                    } else {
                        format!("{:.4}°, {:.4}°", l.position[0], l.position[1])
                    });
                    n.set_description(labels.text("Arrow keys move the handle; hold Shift for larger steps").to_owned());
                });
                if response.has_focus() {
                    focused = Some(id);
                    painter.circle_stroke(at, 9., Stroke::new(2., t.accent));
                    ui.memory_mut(|m| {
                        m.set_focus_lock_filter(id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() })
                    });
                    let delta = ui.input_mut(|i| {
                        let modifiers = if i.modifiers.shift { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE };
                        let step = if i.modifiers.shift { 10. } else { 1. };
                        let mut d = vec2(0., 0.);
                        for (key, v) in [
                            (egui::Key::ArrowLeft, vec2(-step, 0.)),
                            (egui::Key::ArrowRight, vec2(step, 0.)),
                            (egui::Key::ArrowUp, vec2(0., -step)),
                            (egui::Key::ArrowDown, vec2(0., step)),
                        ] {
                            if i.consume_key(modifiers, key) {
                                d += v
                            }
                        }
                        d
                    });
                    if delta != egui::Vec2::ZERO && ui.is_enabled() {
                        ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                        let next = if kind == v::Handle::Radius { c + vec2((r + delta.x - delta.y).max(0.), 0.) } else { at + delta };
                        operation = Some(v::Request {
                            library: model.library,
                            operation: v::Operation::MoveLocation {
                                revision: model.revision,
                                movement: v::LocationMove { id: l.id, handle: kind, at: local(next, canvas) },
                                view: options.view,
                            },
                        });
                    }
                }
            }
        }
        drawn.push((l.id, c, r, l.active));
    }
    CircleOutput { drawn, operation, focused }
}
pub fn thumbnail(ui: &egui::Ui, at: Pos2, count: usize, texture: Option<(egui::TextureId, [usize; 2])>) {
    let t = Tokens::get(ui.ctx());
    let card = Rect::from_center_size(pos2(at.x, at.y - 34. - 60.), vec2(124., 96.));
    let p = ui.painter();
    p.rect_filled(card, 6., t.chrome);
    p.rect_stroke(card, 6., Stroke::new(1., t.divider), StrokeKind::Inside);
    let area = card.shrink(6.);
    match texture {
        Some((id, [tw, th])) => {
            let s = (area.width() / tw.max(1) as f32).min(area.height() / th.max(1) as f32);
            let r = Rect::from_center_size(area.center(), vec2(tw as f32 * s, th as f32 * s));
            p.image(id, r, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color32::WHITE);
        }
        None => {
            p.rect_filled(area, 2., t.skeleton);
        }
    }
    if count > 1 {
        let b = Rect::from_min_size(pos2(card.right() - 30., card.top() + 4.), vec2(26., 16.));
        p.rect_filled(b, 8., t.map_selected_bubble);
        p.text(b.center(), Align2::CENTER_CENTER, count.to_string(), FontId::proportional(10.), t.text);
    }
    register(ui, "map:hoverThumb", card);
}
pub fn pin_menu(ui: &egui::Ui, resp: &egui::Response, pins: &v::Pins, canvas: Rect, menu: &mut Vec<u64>, labels: &Labels) -> Option<v::RemoveGps> {
    if measuring(ui) {
        return None;
    }
    if resp.secondary_clicked() {
        *menu = resp.interact_pointer_pos().and_then(|p| hit(&pins.rows, local(p, canvas))).map(|i| pins.rows[i].ids.to_vec()).unwrap_or_default()
    }
    if menu.is_empty() {
        return None;
    }
    let mut request = None;
    let open = resp.context_menu(|ui| {
        if crate::map::remove_gps(ui, menu.len(), labels) {
            request = Some(v::RemoveGps { library: pins.library, ids: menu.iter().map(|id| PhotoRef { library: pins.library, id: *id }).collect() });
            ui.close();
        }
    });
    if request.is_some() || open.is_none() {
        menu.clear()
    }
    request
}

/// The pin or empty-map target of a secondary click, before the host resolves its coordinates.
pub fn pin_menu_target(resp: &egui::Response, pins: &v::Pins, canvas: Rect, blocked: bool) -> Option<(Vec<u64>, Pos2)> {
    if blocked || !resp.secondary_clicked() {
        return None;
    }
    let at = resp.interact_pointer_pos()?;
    let ids = hit(&pins.rows, local(at, canvas)).map_or_else(Vec::new, |i| pins.rows[i].ids.to_vec());
    Some((ids, at))
}

/// Draw the Map context menu from presentation values and return the typed choice and whether it is open.
pub fn context_menu(ui: &egui::Ui, resp: &egui::Response, context: &v::PinMenuContext, labels: &Labels) -> (Option<v::PinMenuAction>, bool) {
    if measuring(ui) {
        return (None, false);
    }
    let mut chosen = None;
    let open = resp.context_menu(|ui| {
        let mut entry = |ui: &mut egui::Ui, key: &'static str, label: &str, enabled: bool| {
            let b = ui.add_enabled(enabled, egui::Button::new(labels.text(label)));
            register(ui, format!("map:pinMenu:{key}"), b.rect);
            if b.clicked() {
                chosen = Some(key);
                ui.close();
            }
        };
        if context.ids.is_empty() {
            entry(ui, "addGps", "Add GPS Coordinates to Selected Photos", context.selected);
            entry(ui, "pasteCoordinates", "Paste Coordinates to Selected Photos", context.selected && context.copied);
        } else {
            entry(ui, "copyCoordinates", "Copy Coordinates", context.ids.len() == 1);
            entry(ui, "createAlbum", "Create Album…", true);
            ui.separator();
            let label = if context.ids.len() == 1 { "Remove GPS Coordinates" } else { "Remove GPS Coordinates of These Photos" };
            entry(ui, "removeGps", label, true);
        }
    });
    let action = match chosen {
        Some("addGps") => Some(v::PinMenuAction::AddGps { lat: context.lat, lon: context.lon }),
        Some("pasteCoordinates") => Some(v::PinMenuAction::PasteCoordinates),
        Some("copyCoordinates") => context.ids.first().map(|photo| v::PinMenuAction::CopyCoordinates { photo: *photo }),
        Some("createAlbum") => Some(v::PinMenuAction::CreateAlbum { ids: context.ids.clone() }),
        Some("removeGps") => Some(v::PinMenuAction::RemoveGps { ids: context.ids.clone() }),
        _ => None,
    };
    (action, open.is_some())
}

pub struct HoverModel<'a> {
    pub card: Option<&'a v::HoverCard>,
    pub pins: &'a [v::PinSnapshot],
    pub hovered: Option<Vec<u64>>,
    pub hovered_at: Option<Pos2>,
    pub focused: Option<(Vec<u64>, Pos2)>,
    pub loupe_shown: Option<u64>,
    pub card_step: i64,
    pub hidden: bool,
    pub texture: &'a mut dyn FnMut(u64) -> Option<(egui::TextureId, [usize; 2])>,
}

pub struct HoverOutput {
    pub card: Option<v::HoverCard>,
    pub shown_photo: Option<u64>,
    pub closed: bool,
}

/// Resolve, paint and step the hover card while keeping every host texture query behind a callback.
pub fn hover_card(ui: &mut egui::Ui, canvas: Rect, filter_bar: bool, model: HoverModel<'_>, labels: &Labels) -> HoverOutput {
    if measuring(ui) {
        return HoverOutput { card: model.card.cloned(), shown_photo: None, closed: false };
    }
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let focused_ids = model.focused.as_ref().map(|(ids, _)| ids.clone());
    let input = v::HoverCardInput {
        hovered: model.hovered,
        hovered_at: model.hovered_at.map(api_point),
        focused: model.focused.map(|(ids, at)| (ids, api_point(at))),
        loupe_shown: model.loupe_shown,
        card_step: model.card_step,
        hidden: model.hidden,
    };
    let resolved = v::resolve_hover_card(model.card, model.pins, api_rect(canvas), filter_bar, pointer.map(api_point), &input);
    let mut output = HoverOutput { card: resolved.card, shown_photo: None, closed: resolved.closed };
    if output.closed {
        ui.ctx().request_repaint();
    }
    if model.hidden {
        return output;
    }
    let Some(card) = output.card.as_mut() else {
        return output;
    };
    let n = card.ids.len();
    if n == 0 {
        return output;
    }
    let drawn = card.index.min(n - 1);
    let shown = card.ids[drawn];
    let texture = (model.texture)(shown);
    output.shown_photo = Some(shown);

    let t = Tokens::get(ui.ctx());
    let card_rect = egui_rect(v::card_rect(card.at, v::card_free(api_rect(canvas), filter_bar)));
    let on_card = ui.interact(card_rect, egui::Id::unique("map-hover-card"), Sense::CLICK | Sense::DRAG);
    let name = if n > 1 {
        labels.format("{n} of {count} photos at this pin", &[("n", (drawn + 1).to_string()), ("count", n.to_string())])
    } else {
        labels.text("Photo at this pin").to_string()
    };
    on_card.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, &name));
    let says = ui.interact(card_rect, egui::Id::unique("map-hover-card-says"), Sense::hover());
    says.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &name));
    says.ctx.accesskit_node_builder(says.id, |node| node.set_live(egui::accesskit::Live::Polite));

    let p = ui.painter();
    p.rect_filled(card_rect, 6.0, t.chrome);
    p.rect_stroke(card_rect, 6.0, Stroke::new(1.0, t.divider), StrokeKind::Inside);
    let area = card_rect.shrink(6.0);
    match texture {
        Some((id, [tw, th])) => {
            let s = (area.width() / tw.max(1) as f32).min(area.height() / th.max(1) as f32);
            let r = Rect::from_center_size(area.center(), vec2(tw as f32 * s, th as f32 * s));
            p.image(id, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.rect_filled(area, 2.0, t.skeleton);
        }
    }
    register(ui, "map:hoverThumb", card_rect);
    if n > 1 {
        let text = labels.format("{n} of {count}", &[("n", (drawn + 1).to_string()), ("count", n.to_string())]);
        let b = Rect::from_min_size(pos2(card_rect.right() - 58.0, card_rect.top() + 4.0), vec2(54.0, 16.0));
        let p = ui.painter();
        p.rect_filled(b, 8.0, t.map_selected_bubble);
        p.text(b.center(), Align2::CENTER_CENTER, text, FontId::proportional(10.0), t.text);
        let mut next = card.index.min(n - 1);
        for (icon, key, step, x) in
            [(Icon::ChevronLeft, "prev", n - 1, card_rect.left() + 4.0), (Icon::ChevronRight, "next", 1, card_rect.right() - 24.0)]
        {
            let r = Rect::from_min_size(pos2(x, card_rect.bottom() - 24.0), vec2(20.0, 20.0));
            let button_name = labels.text(if key == "prev" { "Previous photo" } else { "Next photo" });
            let b = ui.interact(r, egui::Id::unique(("map-hover-step", key)), Sense::CLICK);
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, button_name));
            registry::register_response(format!("icon:map:hoverThumb:{key}"), r, &b);
            if b.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                ui.painter().rect_filled(r, 4.0, t.hover.gamma_multiply(0.7));
            }
            icons::paint(ui.painter(), r.shrink(3.0), icon, if b.hovered() { t.text } else { t.icon });
            if b.clicked() {
                next = (next + step) % n;
                ui.ctx().request_repaint();
            }
        }
        card.index = next;
    }
    if focused_ids.as_ref().is_some_and(|ids| ids == &card.ids) && n > 1 {
        let shown = labels.format("{n} of {count}", &[("n", (drawn + 1).to_string()), ("count", n.to_string())]);
        ui.ctx().accesskit_node_builder(places::pin_focus_id(card.ids[0]), |node| node.set_value(shown));
    }
    output
}

/// The hover card's screen rectangle, for click blocking before navigation.
pub fn hover_card_rect(canvas: Rect, filter_bar: bool, card: &v::HoverCard) -> Option<Rect> {
    (!card.ids.is_empty()).then(|| egui_rect(v::card_rect(card.at, v::card_free(api_rect(canvas), filter_bar))))
}
pub fn drop_photos(ui: &egui::Ui, canvas: &Canvas, view: v::View, library: u64, ids: &[u64]) -> Option<(Option<v::Request>, usize, Pos2, v::Point)> {
    if ids.is_empty() || measuring(ui) {
        return None;
    }
    let at = ui.input(|i| i.pointer.latest_pos()).filter(|p| canvas.zone.contains(*p))?;
    let point = local(at, canvas.rect);
    let request = ui
        .input(|i| i.pointer.primary_released())
        .then(|| v::Request { library, operation: v::Operation::Place { ids: std::sync::Arc::from(ids), view, at: point } });
    Some((request, ids.len(), at, point))
}

fn take_focused_cancel(ctx: &egui::Context, owns: impl FnOnce(&craft::ui::runtime::focus::StopRec) -> bool) -> bool {
    use craft::ui::runtime::keys::{Intent, intents_of, settle};
    if craft::ui::runtime::measure::active(ctx) {
        return false;
    }
    let Some(rec) = craft::ui::runtime::focus::focused_rec(ctx).filter(|rec| owns(rec)) else {
        return false;
    };
    let mut intents = intents_of(ctx, Some(rec.stop.id), false);
    let took = intents.take(Intent::Cancel);
    if took {
        settle(ctx, Some(rec.stop.id), &intents);
    }
    took
}

/// The search field, result list, missing-place-names hint and download button.
pub fn search_field(
    ui: &mut egui::Ui,
    canvas: Rect,
    top: f32,
    legend_open: bool,
    state: &mut v::SearchState,
    labels: &Labels,
) -> Vec<v::SearchIntent> {
    if measuring(ui) {
        return Vec::new();
    }
    let Some(at) = v::search::origin(api_rect(canvas), top) else {
        return Vec::new();
    };
    let at = egui_point(at);
    let mut field_ui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(v::search::WIDTH, v::search::FIELD_H))));
    let before = state.query.clone();
    let had_focus = text_field::focused(ui.ctx(), "map:search") || text_field::was_editing(ui.ctx(), "map:search");
    let options = text_field::Options { menu: ["Cut", "Copy", "Paste", "Select All"].map(|key| labels.text(key)), edges: None };
    let r = TextField::singleline("map:search", &mut state.query)
        .hint(labels.text("Search places or coordinates"))
        .label(labels.text("Search the map"))
        .width(v::search::WIDTH)
        .select_on_focus(true)
        .show(&mut field_ui, options);

    let downloading_key = text_field::id("map:search").with("downloading");
    let downloaded = ui.data(|d| d.get_temp::<bool>(downloading_key)).unwrap_or(false) && !state.place_names.downloading;
    ui.data_mut(|d| d.insert_temp(downloading_key, state.place_names.downloading));

    let mut intents = Vec::new();
    let changed = state.query != before;
    let recheck = downloaded && state.needs_names();
    if recheck || (changed && !(had_focus && ui.input(|i| i.key_pressed(egui::Key::Enter))) && r.ending != Some(Ending::Return)) {
        intents.push(v::SearchIntent::QueryChanged(state.query.clone()));
    }

    let field_id = text_field::id("map:search");
    let ending = r.ending.or_else(|| {
        if had_focus && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            Some(Ending::Return)
        } else if take_focused_cancel(ui.ctx(), |rec| rec.stop.id == field_id || rec.stop.root == field_id) {
            Some(Ending::Escape)
        } else {
            None
        }
    });
    if r.ending.is_none() && ending.is_some() {
        text_field::blur(ui.ctx(), "map:search");
    }
    let mut chosen = false;
    match ending {
        Some(Ending::Return) => {
            if changed || state.hits.is_empty() {
                intents.push(v::SearchIntent::Submit(state.query.clone()));
            } else if let Some(hit) = state.hits.first() {
                intents.push(v::SearchIntent::Choose(hit.clone()));
                chosen = true;
            }
        }
        Some(Ending::Escape) => {
            state.clear();
            intents.push(v::SearchIntent::Clear);
        }
        Some(Ending::Away)
            if !(r.left_by_tab || ui.input(|i| i.pointer.interact_pos().is_some_and(|p| list_contains(p, canvas, at, state, legend_open)))) =>
        {
            state.dismiss();
            intents.push(v::SearchIntent::Dismiss);
        }
        _ => {}
    }
    if chosen || changed || recheck || !intents.is_empty() || state.query.is_empty() || !state.is_open() {
        return intents;
    }

    let list = egui_rect(v::search::list_rect(api_rect(canvas), api_point(at), state, legend_open));
    let t = Tokens::get(ui.ctx());
    ui.painter().rect_filled(list, 4.0, t.chrome);
    ui.painter().rect_stroke(list, 4.0, Stroke::new(1.0, t.button_border), StrokeKind::Inside);
    let mut list_ui =
        ui.new_child(egui::UiBuilder::new().max_rect(list.shrink2(vec2(6.0, 2.0))).layout(egui::Layout::top_down_justified(egui::Align::Min)));
    list_ui.spacing_mut().item_spacing.y = 0.0;
    if let Some(error) = state.error.clone() {
        if v::search::needs_names(&error) {
            let says =
                list_ui.label(egui::RichText::new(labels.text("Search by name needs the place names (coordinates work without them).")).small());
            says.ctx.accesskit_node_builder(says.id, |node| node.set_live(egui::accesskit::Live::Polite));
            if state.place_names.can_download {
                let downloading = state.place_names.downloading;
                let label = if downloading { labels.text("Downloading Place Names…") } else { labels.text("Download Place Names") };
                let b = list_ui.add_enabled(!downloading, egui::Button::new(label));
                register(&list_ui, "map:search:download", b.rect);
                if b.clicked() {
                    intents.push(v::SearchIntent::DownloadPlaceNames);
                }
            }
        } else {
            let says = list_ui.label(egui::RichText::new(error).small());
            says.ctx.accesskit_node_builder(says.id, |node| node.set_live(egui::accesskit::Live::Polite));
        }
    }
    let rows = v::search::fit(api_rect(canvas), api_point(at), legend_open);
    for (i, hit) in state.hits.iter().take(rows).enumerate() {
        let b = list_ui.add(egui::Button::new(&hit.label).frame(false).truncate().min_size(vec2(0.0, v::search::ROW_H)));
        register(&list_ui, format!("map:search:hit:{i}"), b.rect);
        if b.clicked() {
            intents.push(v::SearchIntent::Choose(hit.clone()));
        }
    }
    intents
}

fn list_contains(point: Pos2, canvas: Rect, at: Pos2, state: &v::SearchState, legend_open: bool) -> bool {
    let list = v::search::list_rect(api_rect(canvas), v::Point { x: f64::from(at.x), y: f64::from(at.y) }, state, legend_open);
    egui_rect(list).contains(point)
}

/// The search pin: the accent colour, so it can't be taken for a photo's.
pub fn draw_search_pin(p: &Painter, t: &Tokens, at: Pos2) {
    let head = pos2(at.x, at.y - 12.0);
    p.line_segment([pos2(at.x, at.y - 5.0), at], Stroke::new(2.0, t.accent));
    p.circle_filled(head, 7.0, t.accent);
    p.circle_stroke(head, 7.0, Stroke::new(1.5, Color32::WHITE));
    p.circle_filled(head, 2.5, Color32::WHITE);
}

/// The search pin for a screen reader: an image named for the place, in a polite live region.
pub fn describe_search_pin(ui: &egui::Ui, at: Pos2, hit: &v::SearchHit, labels: &Labels) {
    if measuring(ui) {
        return;
    }
    let r = ui.interact(Rect::from_center_size(pos2(at.x, at.y - 10.0), vec2(28.0, 28.0)), egui::Id::unique("map-search-pin"), Sense::hover());
    let name = labels.format("Search result: {label}", &[("label", hit.label.clone())]);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &name));
    r.ctx.accesskit_node_builder(r.id, |node| node.set_live(egui::accesskit::Live::Polite));
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BoxZoom {
    pub active: bool,
    pub rect: Option<Rect>,
    pub stopped: Option<(v::Point, v::Point)>,
}

/// Alt-drag selection box interaction; the host turns `stopped` into a runtime view change.
pub fn box_zoom(ui: &egui::Ui, canvas: &Canvas, start: &mut Option<Pos2>, allowed: bool) -> BoxZoom {
    if measuring(ui) {
        return BoxZoom::default();
    }
    if canvas.response.drag_started() {
        *start = if ui.input(|i| i.modifiers.alt) && allowed { ui.input(|i| i.pointer.press_origin()) } else { None };
    }
    let Some(a) = *start else {
        return BoxZoom::default();
    };
    let rect = ui.input(|i| i.pointer.latest_pos()).map(|p| Rect::from_two_pos(a, p).intersect(canvas.rect));
    let local = |q: Pos2| v::Point { x: f64::from(q.x - canvas.rect.left()), y: f64::from(q.y - canvas.rect.top()) };
    if canvas.response.drag_stopped() {
        let stopped = rect.map(|r| (local(r.min), local(r.max)));
        *start = None;
        return BoxZoom { active: true, rect, stopped };
    }
    if !canvas.response.dragged() {
        *start = None;
    }
    BoxZoom { active: true, rect, stopped: None }
}

pub fn box_zoom_overlay(painter: &Painter, t: &Tokens, rect: Rect) {
    painter.rect_filled(rect, 0.0, t.map_edge_hover.gamma_multiply(0.11));
    painter.rect_stroke(rect, 0.0, Stroke::new(1.5, t.map_edge_hover), StrokeKind::Inside);
}

/// A single photo's pin being dragged.
pub fn moving_pin(painter: &Painter, t: &Tokens, at: Pos2, selected: bool) {
    places::render_single_pin(painter, &ink(t), at, selected, true);
}

/// Choose the least-covered visible copy of a pin whose photo is hovered in the filmstrip.
pub fn strip_pulse<'a>(
    canvas: Rect,
    filter_bar: bool,
    legend_open: bool,
    search_area: Option<Rect>,
    pins: impl IntoIterator<Item = (&'a [u64], Pos2)>,
    hovered: Option<u64>,
) -> Option<(u64, Pos2)> {
    let id = hovered?;
    let mut covered = vec![ApiRect::new(canvas.left(), canvas.bottom() - TOOLBAR_H, canvas.right(), canvas.bottom())];
    let api_canvas = api_rect(canvas);
    if filter_bar {
        covered.push(v::filter_bar_box(api_canvas));
    }
    if legend_open {
        covered.push(v::legend_box(api_canvas));
    }
    if let Some(area) = search_area {
        covered.push(api_rect(area));
    }
    pins.into_iter().filter(|(ids, _)| ids.contains(&id)).map(|(_, at)| (id, at)).reduce(|a, b| {
        let a_shown = v::pulse_shown(api_point(a.1), api_canvas, &covered);
        let b_shown = v::pulse_shown(api_point(b.1), api_canvas, &covered);
        if b_shown > a_shown { b } else { a }
    })
}

pub fn strip_hover_ring(ui: &egui::Ui, painter: &Painter, at: Pos2, colour: Color32) {
    if measuring(ui) {
        return;
    }
    let still = crate::motion::reduced(ui.ctx());
    let pulse = if still { 0.0 } else { (ui.input(|i| i.time) * 6.0).sin() as f32 };
    painter.circle_stroke(pos2(at.x, at.y - 12.0), 13.0 + 3.0 * pulse, Stroke::new(2.0, colour));
    if !still {
        ui.ctx().request_repaint();
    }
}
pub struct Navigator {
    pub panel: egui::Ui,
    pub rect: Rect,
    pub zoom: f64,
    pub movement: Option<v::Navigation>,
}
pub fn navigator(ui: &mut egui::Ui, rect: Rect, canvas: Rect, zoom: &mut f64, max_zoom: f64, labels: &Labels) -> Navigator {
    let real = !measuring(ui);
    let t = Tokens::get(ui.ctx());
    let left = Rect::from_min_size(rect.min, vec2(NAVIGATOR_W, rect.height()));
    ui.painter().rect_filled(left, 0., t.chrome);
    ui.painter().line_segment([pos2(left.right(), left.top()), pos2(left.right(), left.bottom())], Stroke::new(1., t.button_border));
    let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(left));
    panel.add_space(8.);
    panel.horizontal(|ui| {
        ui.add_space(8.);
        ui.label(egui::RichText::new(labels.text("Navigator")).strong().color(t.text));
    });
    panel.add_space(4.);
    let mini = Rect::from_min_size(pos2(left.left() + 8., panel.cursor().top()), vec2(NAVIGATOR_W - 16., 160.));
    let resp = panel.allocate_rect(mini, if real { Sense::click_and_drag() } else { Sense::hover() });
    let nav_zoom = zoom.clamp(v::min_zoom(max_zoom), max_zoom);
    let mut movement = None;
    let delta = if !real {
        None
    } else if resp.dragged() {
        Some(resp.drag_delta())
    } else if resp.clicked() {
        resp.interact_pointer_pos().map(|p| p - mini.center())
    } else {
        None
    };
    if let Some(d) = delta {
        movement = Some(v::Navigation::Offset { delta: v::Point { x: f64::from(d.x), y: f64::from(d.y) }, zoom: nav_zoom });
        ui.ctx().request_repaint()
    }
    if real && resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.5 {
            *zoom = (*zoom + f64::from(scroll) * 0.005).clamp(v::min_zoom(max_zoom), max_zoom);
            ui.ctx().request_repaint()
        }
    }
    ui.painter().with_clip_rect(mini).rect_filled(mini, 4., t.inset);
    panel.add_space(14.);
    let _ = canvas;
    Navigator { panel, rect: mini, zoom: nav_zoom, movement }
}
pub fn navigator_overlay(p: &Painter, mini: Rect, canvas: Rect, nav_zoom: f64, zoom: f64) {
    let t = Tokens::get(p.ctx());
    let p = p.with_clip_rect(mini);
    let scale = 2f64.powf(nav_zoom - zoom);
    let w = (f64::from(canvas.width()) * scale) as f32;
    let h = (f64::from(canvas.height()) * scale) as f32;
    let r = Rect::from_center_size(mini.center(), vec2(w.clamp(6., mini.width() * 1.5), h.clamp(6., mini.height() * 1.5)));
    p.rect_filled(r, 1., t.map_edge_hover.gamma_multiply(0.14));
    p.rect_stroke(r, 1., Stroke::new(1.5, t.map_edge_hover), StrokeKind::Middle);
    p.circle_filled(mini.center(), 2., t.map_pin_selected);
    p.rect_stroke(mini, 4., Stroke::new(1., t.button_border), StrokeKind::Inside);
}
pub const KEYS: &[&str] = &[
    "Cut",
    "Copy",
    "Paste",
    "Select All",
    "Search places or coordinates",
    "Search the map",
    "No place or coordinates match this.",
    "Search by name needs the place names (coordinates work without them).",
    "Downloading Place Names…",
    "Download Place Names",
    "Search result: {label}",
    "Photo at this pin",
    "{n} of {count} photos at this pin",
    "{n} of {count}",
    "Move saved location",
    "Resize saved location",
    "Arrow keys move the handle; hold Shift for larger steps",
    "Map tiles are off (Settings › Map)",
    "Map tiles can't load in this build",
    "Navigator",
    "Unselected photo",
    "Selected photo",
    "Group / cluster",
    "Photo pin, selected",
    "Photo pin",
    "Group of {n} photos, {selected} selected",
    "Open in Detail",
    "In private location “{name}”",
    "Show Map",
    "Untagged: the filmstrip shows the photos without a location. Drag them onto the map to place them.",
    "1 photo without GPS",
    "{n} photos without GPS",
    "Show in the Map view",
    "Set the location of this photo",
    "Set the location of {n} photos",
];
pub fn notes(ui: &egui::Ui, canvas_rect: Rect, filter: v::Filter, show_filter_bar: bool, without: usize, labels: &Labels) {
    let t = Tokens::get(ui.ctx());
    // Untagged: what the filmstrip holds, and what to do with it
    if filter == v::Filter::Untagged && without > 0 {
        let text = labels.text("Untagged: the filmstrip shows the photos without a location. Drag them onto the map to place them.");
        let g = ui.painter().layout(text.to_string(), FontId::proportional(12.0), t.text, (canvas_rect.width() - 80.0).max(120.0));
        let top = canvas_rect.top() + if show_filter_bar { crate::map::heights(canvas_rect.width())[0] + 12.0 } else { 12.0 };
        let r = Rect::from_center_size(pos2(canvas_rect.center().x, top + g.size().y / 2.0 + 6.0), g.size() + vec2(20.0, 12.0));
        ui.painter().rect_filled(r, 6.0, t.chrome);
        ui.painter().galley(r.min + vec2(10.0, 6.0), g, t.text);
        register(ui, "map:untaggedNote", r);
    }

    // "N photos without GPS", bottom left over the map
    if without > 0 {
        let n = without;
        let text =
            if n == 1 { labels.text("1 photo without GPS").to_string() } else { labels.format("{n} photos without GPS", &[("n", n.to_string())]) };
        let at = pos2(canvas_rect.left() + 12.0, canvas_rect.bottom() - crate::map::heights(canvas_rect.width())[1] - 10.0);
        let galley = ui.painter().layout_no_wrap(text, FontId::proportional(11.5), t.text);
        let r = Rect::from_min_size(pos2(at.x, at.y - galley.size().y - 8.0), galley.size() + vec2(14.0, 8.0));
        ui.painter().rect_filled(r, 4.0, t.chrome);
        ui.painter().galley(r.min + vec2(7.0, 4.0), galley, t.text);
        register(ui, "map:withoutGps", r);
    }
}

pub fn mini(ui: &mut egui::Ui, width: f32) -> Option<(Rect, egui::Response)> {
    let w = if width.is_finite() { width.clamp(0., ui.available_width().max(0.)) } else { 0. };
    let sense = if measuring(ui) { Sense::hover() } else { Sense::click() };
    let (rect, response) = ui.allocate_exact_size(vec2(w, 160.), sense);
    if w < 1. || !ui.is_rect_visible(rect) {
        return None;
    }
    register(ui, "info:miniMap", rect);
    Some((rect, response))
}
pub fn mini_overlay(ui: &egui::Ui, rect: Rect, position: v::Point, credit: String) -> Pos2 {
    let t = Tokens::get(ui.ctx());
    let p = ui.painter_at(rect);
    let pin = keep_on_map(screen(position, rect), rect);
    places::render_single_pin(&p, &ink(&t), pin, true, false);
    if !credit.is_empty() {
        let g = p.layout(credit, FontId::proportional(9.5), t.map_credit_text, (rect.width() - 8.).max(20.));
        let r = Rect::from_min_size(pos2(rect.right() - g.size().x - 6., rect.bottom() - g.size().y - 4.), g.size() + vec2(6., 4.));
        p.rect_filled(r, 2., t.map_credit_plate);
        p.galley(r.min + vec2(3., 2.), g, t.map_credit_text);
        register(ui, "info:miniMapAttribution", r);
    }
    p.rect_stroke(rect, 0., Stroke::new(1., t.button_border), StrokeKind::Inside);
    pin
}

/// The complete map region shares the filmstrip's existing height and retains hidden navigator preferences.
pub struct Layout {
    pub rect: Rect,
    pub canvas: Rect,
    pub film: Option<Rect>,
    pub navigator: bool,
}
pub fn layout(full: Rect, film: bool, fullscreen: bool, film_height: f32, navigator: bool) -> Option<Layout> {
    if full.width() <= 10. || full.height() <= 10. {
        return None;
    }
    let show = film && !fullscreen && full.height() - film_height >= 2. * TOOLBAR_H;
    let height = if show { film_height } else { 0. };
    let rect = Rect::from_min_max(full.min, pos2(full.right(), full.bottom() - height));
    let navigator = navigator && rect.width() >= NAVIGATOR_W + MIN_MAP_W;
    let left = if navigator { NAVIGATOR_W } else { 0. };
    Some(Layout {
        rect,
        canvas: Rect::from_min_max(pos2(rect.left() + left, rect.top()), rect.max),
        film: show.then(|| Rect::from_min_max(pos2(full.left(), rect.bottom()), full.max)),
        navigator,
    })
}
