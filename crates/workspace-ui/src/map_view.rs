//! Complete map surfaces over geographic presentation snapshots. The host resolves projection
//! and tile queries between input and paint phases; no callback can expose an engine object.
use crate::{form::register, labels::Labels, places, theme::Tokens};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use lightcraft_workspace_api::{PhotoRef, map as v};
pub const TOOLBAR_H: f32 = 36.;
pub const FILTER_BAR_H: f32 = 50.;
pub const NAVIGATOR_W: f32 = 220.;
pub const MIN_MAP_W: f32 = 240.;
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
    let response = ui.allocate_rect(rect, Sense::click_and_drag());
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
    let mut out = NavigationInput { movement: Vec::new(), operation: None };
    if crate::form::measuring(ui) {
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
        out.movement.push(v::Navigation::Pan(v::Point { x: f64::from(d.x), y: f64::from(d.y) }))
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
            let zoom = (view.zoom + dz).clamp(1f64.min(max_zoom), max_zoom);
            let anchor = pointer
                .filter(|p| canvas.rect.contains(*p))
                .map_or(v::Point { x: view.size[0] / 2., y: view.size[1] / 2. }, |p| local(p, canvas.rect));
            out.movement.push(v::Navigation::Zoom { anchor, zoom });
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
            out.operation = Some(v::Request {
                library: d.library,
                operation: v::Operation::Place { ids: std::sync::Arc::from([d.id]), view, at: local(d.at, canvas.rect) },
            })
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
        move_from: None,
        drawn: Vec::new(),
    };
    let pointer = canvas.response.hover_pos().filter(|p| !options.blocked.is_some_and(|r| r.contains(*p)));
    let t = Tokens::get(ui.ctx());
    let busy = options.busy || crate::form::measuring(ui);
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
                input.clicked = Some((c.ids.clone(), m))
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
                [id] => input.double_clicked_photo = Some(id),
                _ => input.zoom_target = Some((c.position, options.zoom.round() + 2.)),
            }
        }
        if canvas.response.clicked() && !canvas.response.double_clicked() {
            input.clicked = Some((c.ids.clone(), ui.input(|i| i.modifiers)))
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
    let t = Tokens::get(ui.ctx());
    // above the tile credit (which sits just above the toolbar and must stay visible)
    let legend_rect = legend_box(canvas);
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
    Rect::from_min_size(pos2(canvas.right() - 210.0, canvas.bottom() - crate::map::heights(canvas.width())[1] - 30.0 - 124.0), vec2(196.0, 124.0))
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
    let t = Tokens::get(ui.ctx());
    let text = labels.format("In private location “{name}”", &[("name", name.to_owned())]);
    let galley = ui.painter().layout(text.to_string(), FontId::proportional(12.0), t.text, (canvas_rect.width() - 80.0).max(120.0));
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
    if crate::form::measuring(ui) {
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
pub fn drop_photos(ui: &egui::Ui, canvas: &Canvas, view: v::View, library: u64, ids: &[u64]) -> Option<(Option<v::Request>, usize, Pos2, v::Point)> {
    if ids.is_empty() {
        return None;
    }
    let at = ui.input(|i| i.pointer.latest_pos()).filter(|p| canvas.zone.contains(*p))?;
    let point = local(at, canvas.rect);
    let request = ui
        .input(|i| i.pointer.primary_released())
        .then(|| v::Request { library, operation: v::Operation::Place { ids: std::sync::Arc::from(ids), view, at: point } });
    Some((request, ids.len(), at, point))
}
pub struct Navigator {
    pub panel: egui::Ui,
    pub rect: Rect,
    pub zoom: f64,
    pub movement: Option<v::Navigation>,
}
pub fn navigator(ui: &mut egui::Ui, rect: Rect, canvas: Rect, zoom: &mut f64, max_zoom: f64, labels: &Labels) -> Navigator {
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
    let resp = panel.allocate_rect(mini, Sense::click_and_drag());
    let nav_zoom = zoom.clamp(1., max_zoom);
    let mut movement = None;
    let delta = if resp.dragged() {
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
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.5 {
            *zoom = (*zoom + f64::from(scroll) * 0.005).clamp(1., max_zoom);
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
    let (rect, response) = ui.allocate_exact_size(vec2(w, 160.), Sense::click());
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
