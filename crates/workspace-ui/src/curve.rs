//! Curve surfaces, SDK menus and gesture state, without a session or rendering kernel.
use crate::{
    basic,
    develop::{Points, grid, handles, with_moved, with_point},
    form,
    icons::{Icon, paint},
    labels::Labels,
    target,
    theme::Tokens,
};
use egui::epaint::{Mesh, Vertex};
use egui::{Align2, Color32, Pos2, Rect, RichText, Sense, Stroke, pos2, vec2};
use lightcraft_workspace_api::{
    curve::{Action, Channel, Graph, Histogram, HistogramStatus, Presets, Probe},
    edit::Object,
};
fn color(ch: Channel) -> Color32 {
    match ch {
        Channel::Red => Color32::from_rgb(221, 51, 51),
        Channel::Green => Color32::from_rgb(51, 187, 85),
        Channel::Blue => Color32::from_rgb(51, 119, 238),
        _ => Color32::from_gray(225),
    }
}
#[derive(Default)]
pub struct Header {
    pub channel: Option<Channel>,
    pub reset: Option<Channel>,
    pub targeted: bool,
}
pub fn header(ui: &mut egui::Ui, owner: lightcraft_workspace_api::edit::Target, current: Option<Channel>, targeted: bool, text: &Labels) -> Header {
    let t = Tokens::get(ui.ctx());
    let mut changed = Header::default();
    egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 22, top: 6, bottom: 4 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            for ch in [Channel::Parametric, Channel::Master, Channel::Red, Channel::Green, Channel::Blue] {
                let key = ch.key();
                let (r, _) = ui.allocate_exact_size(vec2(24., 24.), Sense::hover());
                let sel = current == Some(ch);
                let name = match ch {
                    Channel::Parametric => "Parametric curve",
                    Channel::Master => "Point curve",
                    Channel::Red => "Red channel",
                    Channel::Green => "Green channel",
                    _ => "Blue channel",
                };
                let out = target::live(ui).then(|| {
                    target::target(
                        ui,
                        ("curve-channel", owner, key),
                        r,
                        target::Target::new(format!("{} {key}", text.text("Curve channel")))
                            .tooltip(text.format("{name} — double-click to reset it", &[("name", name.into())]))
                            .selected(sel),
                    )
                });
                if let Some(out) = &out {
                    crate::registry::register_response(format!("curveChannel:{key}"), r, &out.response);
                }
                let c = if ch == Channel::Master { Color32::WHITE } else { color(ch) };
                if ch == Channel::Parametric {
                    paint(ui.painter(), r.shrink(4.), Icon::Curve, if sel { t.text } else { t.icon });
                } else {
                    ui.painter().circle_stroke(r.center(), 7., Stroke::new(2., c));
                    if sel {
                        ui.painter().circle_filled(r.center(), 3.5, c);
                    }
                }
                if sel {
                    ui.painter().line_segment([r.left_bottom() + vec2(4., 1.), r.right_bottom() + vec2(-4., 1.)], Stroke::new(2., t.text));
                }
                if let Some(out) = out {
                    if out.double_clicked() {
                        changed.channel = Some(ch);
                        changed.reset = Some(ch);
                    } else if out.clicked() {
                        changed.channel = Some(ch);
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                changed.targeted = crate::icon_button::show(
                    ui,
                    "tat-curve",
                    Icon::Target,
                    vec2(26., 26.),
                    targeted,
                    true,
                    text.text("Targeted adjustment: drag up/down on the photo to adjust the curve there"),
                )
                .clicked();
            });
        });
    });
    changed
}
pub fn mask_channel(ui: &mut egui::Ui, owner: lightcraft_workspace_api::edit::Target, text: &Labels, instrument: bool) -> Channel {
    let Object::Mask(mid) = owner.object else { return Channel::Luma };
    let tabs = [("Luma", "luma"), ("Red", "red"), ("Green", "green"), ("Blue", "blue")];
    let key = ui.make_persistent_id(("mask-curve-channel", owner.photo, mid));
    let mut selected = ui.data(|data| data.get_temp::<usize>(key)).unwrap_or(0).min(3);
    let translated: Vec<_> = tabs.iter().map(|(label, key)| (text.text(label), *key)).collect();
    if let Some(i) = crate::panel::segmented_owned(ui, "maskCurveChannel", &translated, Some(selected), 4, instrument, egui::Id::unique(owner)) {
        selected = i;
        ui.data_mut(|data| data.insert_temp(key, i));
    }
    [Channel::Luma, Channel::Red, Channel::Green, Channel::Blue][selected]
}
pub struct Surface {
    pub rect: Rect,
    response: egui::Response,
    double_clicked: bool,
    ended: bool,
    cancelled: bool,
    pub actions: Vec<Action>,
}
impl Surface {
    fn normalized(&self, q: Pos2) -> (f64, f64) {
        (((q.x - self.rect.left()) / self.rect.width()).clamp(0., 1.) as f64, ((self.rect.bottom() - q.y) / self.rect.height()).clamp(0., 1.) as f64)
    }
    pub fn probe_x(&self, ui: &egui::Ui) -> [Option<f64>; 2] {
        [self.response.hover_pos(), ui.input(|i| i.pointer.press_origin()).or(self.response.interact_pointer_pos())]
            .map(|q| q.map(|q| self.normalized(q).0))
    }
}
pub fn surface(ui: &mut egui::Ui, graph: &Graph, hist: Option<&Histogram>, text: &Labels) -> Surface {
    let t = Tokens::get(ui.ctx());
    let live = target::live(ui);
    if let Some(hist) = hist {
        let status = match hist.status {
            HistogramStatus::Sampled => "Sampled input",
            HistogramStatus::Unavailable => "Input histogram unavailable",
            HistogramStatus::Loading => "Loading input histogram...",
        };
        let label = ui
            .horizontal(|ui| {
                ui.add_space(24.);
                ui.label(RichText::new(text.text(status)).small().color(t.text_label))
            })
            .inner;
        if live {
            crate::registry::register_response("curve:inputHistogram", label.rect, &label);
            label.ctx.accesskit_node_builder(label.id, |node| node.set_live(egui::accesskit::Live::Polite));
            label.on_hover_text(text.text("Sampled tones entering the selected curve, across the whole crop. Parametric comes first, then Point, then Red, Green and Blue. Point and Parametric show a luminance summary. HDR edits use the SDR preview rendition."));
        }
    }
    let owner = match graph.target.object {
        Object::Mask(mid) => Some((graph.target.photo.id, mid)),
        _ => None,
    };
    let ch = graph.channel.key();
    let w = ui.available_width();
    let side = (w - 48.).max(80.);
    let (outer, _) = ui.allocate_exact_size(vec2(w, side + 12.), Sense::hover());
    let r = Rect::from_min_size(pos2(outer.left() + 24., outer.top() + 6.), vec2(side, side));
    let out = live.then(|| {
        target::target(
            ui,
            ("curve", graph.target, owner, ch),
            r,
            target::Target::new(text.text(if owner.is_some() { "Mask Curve" } else { "Tone Curve" })).drag(),
        )
    });
    let response = out.as_ref().map_or_else(|| ui.response(), |out| out.response.clone());
    let double_clicked = out.as_ref().is_some_and(target::HostOutput::double_clicked);
    let ended = response.drag_stopped() || out.as_ref().is_some_and(target::HostOutput::drag_ended);
    let mut actions = Vec::new();
    if let Some(out) = &out {
        crate::registry::register_response(if owner.is_some() { "maskCurve" } else { "curve" }, r, &out.response);
        if owner.is_none() {
            target::context_menu(ui, &out.response, text.text("Tone Curve"), |ui| actions.extend(reset_menu(ui, graph.channel, text)));
        }
    }
    let p = ui.painter();
    p.rect_filled(r, 2., t.canvas);
    if let Some(profile) = hist.and_then(|h| h.profile.as_ref()) {
        draw_histogram(p, r, profile, graph.channel);
    }
    grid(p, r);
    let line = graph.line.iter().map(|p| pos2(r.left() + p.x as f32 * r.width(), r.bottom() - p.y as f32 * r.height())).collect();
    p.add(egui::Shape::line(
        line,
        Stroke::new(2., if graph.channel == Channel::Parametric { Color32::from_gray(220) } else { color(graph.channel) }),
    ));
    Surface { rect: r, response, double_clicked, ended, cancelled: out.as_ref().is_some_and(target::HostOutput::cancelled), actions }
}
fn draw_histogram(p: &egui::Painter, r: Rect, profile: &[f32; 256], channel: Channel) {
    let color =
        if matches!(channel, Channel::Red | Channel::Green | Channel::Blue) { color(channel) } else { Color32::from_gray(130) }.gamma_multiply(0.27);
    let mut mesh = Mesh::default();
    for (i, height) in profile.iter().enumerate() {
        let x = r.left() + r.width() * i as f32 / 255.;
        let top = pos2(x, r.bottom() - r.height() * height);
        mesh.vertices.push(Vertex { pos: top, uv: Pos2::ZERO, color });
        mesh.vertices.push(Vertex { pos: pos2(x, r.bottom()), uv: Pos2::ZERO, color });
        if i > 0 {
            let k = i as u32 * 2;
            mesh.indices.extend([k - 2, k - 1, k, k - 1, k + 1, k]);
        }
    }
    p.add(mesh);
}
fn drag_id(g: &Graph) -> egui::Id {
    let owner = match g.target.object {
        Object::Mask(id) => Some((g.target.photo.id, id)),
        _ => None,
    };
    egui::Id::unique(("curve-drag", g.target.photo.library, g.target.photo.id, owner, g.channel.key()))
}
fn released(ui: &egui::Ui, stopped: bool) -> bool {
    stopped || ui.input(|i| i.pointer.any_released() || !i.pointer.primary_down() || i.key_pressed(egui::Key::Escape))
}
pub fn interact(ui: &mut egui::Ui, g: &Graph, surface: &mut Surface, probes: [Option<Probe>; 2], live_drag: bool) -> Option<usize> {
    if form::measuring(ui) {
        return None;
    }
    if g.channel == Channel::Parametric {
        return param_drag(ui, g, surface, probes, live_drag);
    }
    let r = surface.rect;
    let resp = &surface.response;
    let pts = &g.points;
    let to_screen = |x: f64, y: f64| pos2(r.left() + x as f32 * r.width(), r.bottom() - y as f32 * r.height());
    let id = drag_id(g);
    let mut dragging = ui.data(|dd| dd.get_temp::<Option<usize>>(id)).flatten().filter(|_| live_drag);
    let nearest = |q: Pos2| pts.iter().enumerate().map(|(i, p)| (i, to_screen(p.x, p.y).distance(q))).min_by(|a, b| a.1.total_cmp(&b.1));
    let hovered = resp.hover_pos().and_then(nearest).filter(|(_, dist)| *dist < 10.).map(|(i, _)| i);
    let selected_id = id.with("selected");
    let mut selected = ui.data(|data| data.get_temp::<usize>(selected_id)).unwrap_or(0).min(pts.len().saturating_sub(1));
    if let Some(i) = dragging.or(hovered.filter(|_| resp.clicked())) {
        selected = i.min(pts.len().saturating_sub(1));
    }
    let t = Tokens::get(ui.ctx());
    handles(
        ui,
        &crate::theme::palette(ui, &t),
        r,
        Points { points: pts, color: color(g.channel), selected: matches!(g.target.object, Object::Mask(_)).then_some(selected), dragging, hovered },
    );
    let mut new_pts = None;
    if surface.double_clicked
        && let Some(q) = resp.interact_pointer_pos()
        && let Some((i, dist)) = nearest(q)
        && dist < 10.
        && i != 0
        && i + 1 != pts.len()
    {
        let mut v = pts.clone();
        v.remove(i);
        new_pts = Some(v);
    } else if resp.drag_started()
        && let Some(q) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos())
    {
        let (x, y) = surface.normalized(q);
        let grabbed = match nearest(q) {
            Some((i, dist)) if dist < 10. => Some((i, None)),
            _ => with_point(pts, x, y).map(|(i, v)| (i, Some(v))),
        };
        if let Some((i, added)) = grabbed {
            surface.actions.push(Action::Begin);
            dragging = Some(i);
            new_pts = added;
        }
    } else if resp.dragged()
        && let (Some(i), Some(q)) = (dragging, resp.interact_pointer_pos())
    {
        let fine = ui.input(|i| i.modifiers.alt);
        let (x, y) = match pts.get(i) {
            Some(cur) if fine => {
                let dd = ui.input(|i| i.pointer.delta());
                ((cur.x + (dd.x / r.width()) as f64 * 0.1).clamp(0., 1.), (cur.y - (dd.y / r.height()) as f64 * 0.1).clamp(0., 1.))
            }
            _ => surface.normalized(q),
        };
        new_pts = with_moved(pts, i, x, y);
    } else if resp.clicked()
        && let Some(q) = resp.interact_pointer_pos()
        && nearest(q).is_none_or(|(_, dist)| dist >= 10.)
    {
        let (x, y) = surface.normalized(q);
        new_pts = with_point(pts, x, y).map(|(_, v)| v);
    }
    if let Some(v) = new_pts {
        if v.len() > pts.len() {
            selected = v.iter().zip(pts).position(|(a, b)| a != b).unwrap_or(v.len() - 1);
        }
        surface.actions.push(Action::Points(v));
    }
    if dragging.is_some() && released(ui, surface.ended) {
        surface.actions.push(Action::End { cancel: surface.cancelled || ui.input(|i| i.key_pressed(egui::Key::Escape)) });
        dragging = None;
    }
    ui.data_mut(|dd| {
        dd.insert_temp(id, dragging);
        if matches!(g.target.object, Object::Mask(_)) {
            dd.insert_temp(selected_id, selected);
        }
    });
    None
}
fn param_drag(ui: &mut egui::Ui, g: &Graph, surface: &mut Surface, probes: [Option<Probe>; 2], live_drag: bool) -> Option<usize> {
    let r = surface.rect;
    let resp = &surface.response;
    if r.width() <= 1. || r.height() <= 1. {
        return None;
    }
    let to_screen = |p: Probe| pos2(r.left() + p.x as f32 * r.width(), r.bottom() - p.y as f32 * r.height());
    let id = egui::Id::unique(("curve-param-drag", g.target.photo.library, Some(g.target.photo.id)));
    let cursor_id = id.with("cursor");
    let mut dragged = ui.data(|d| d.get_temp::<Option<(usize, f64, f64, f32)>>(id)).flatten().filter(|_| live_drag);
    let hovered = dragged.is_none() && resp.hover_pos().zip(probes[0]).is_some_and(|(q, p)| to_screen(p).distance(q) <= 14.);
    let press = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
    if resp.drag_started()
        && let Some((q, p)) = press.zip(probes[1])
        && to_screen(p).distance(q) <= 14.
    {
        surface.actions.push(Action::Begin);
        let start = to_screen(p);
        dragged = Some((p.region, p.x, p.amount, start.y));
        ui.data_mut(|d| d.insert_temp(cursor_id, start));
    }
    if let Some((region, x, from, start_y)) = dragged
        && resp.dragged()
    {
        let delta = ui.input(|i| i.pointer.delta() * if i.modifiers.alt { 0.1 } else { 1. });
        let cursor = ui.data(|d| d.get_temp::<Pos2>(cursor_id)).unwrap_or(pos2(0., start_y)) + delta;
        ui.data_mut(|d| d.insert_temp(cursor_id, cursor));
        surface.actions.push(Action::Parametric { region, x, from, delta: ((start_y - cursor.y) / r.height()) as f64 });
    }
    if dragged.is_some() && released(ui, surface.ended) {
        surface.actions.push(Action::End { cancel: surface.cancelled || ui.input(|i| i.key_pressed(egui::Key::Escape)) });
        dragged = None;
        ui.data_mut(|d| {
            d.remove::<Pos2>(cursor_id);
        });
    }
    ui.data_mut(|d| d.insert_temp(id, dragged));
    if dragged.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    dragged.map(|(region, ..)| region).or_else(|| hovered.then_some(probes[0]).flatten().map(|p| p.region))
}
pub fn caption(ui: &egui::Ui, surface: &Surface, label: &str, value: f64) {
    let t = Tokens::get(ui.ctx());
    ui.painter().text(surface.rect.left_top() + vec2(6., 4.), Align2::LEFT_TOP, format!("{label} {value:.0}"), t.font(11.), t.text_dim);
}
/// Return false after an insert/delete, matching the numeric row's original one-pass deferral.
pub fn point_bar(ui: &mut egui::Ui, g: &Graph, text: &Labels, instrument: bool) -> (Vec<Action>, usize, bool) {
    let pts = &g.points;
    let n = pts.len();
    let key = drag_id(g).with("selected");
    let index = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or(0).min(n.saturating_sub(1));
    let mut selected = index;
    let mut actions = Vec::new();
    let mut rows = true;
    let items = [("Prev", "prev"), ("Next", "next"), ("Add", "add"), ("Delete", "delete")];
    let items: Vec<_> = items.iter().map(|(label, key)| (text.text(label), *key)).collect();
    if let Some(action) = crate::panel::segmented_owned(ui, "maskPoint", &items, None, 4, instrument, egui::Id::unique((g.target, g.channel.key()))) {
        match action {
            0 => selected = (index + n - 1) % n,
            1 => selected = (index + 1) % n,
            2 => {
                let interval = index.min(n - 2);
                actions.push(Action::Insert { interval });
                selected = interval + 1;
                rows = false;
            }
            _ if index > 0 && index + 1 < n => {
                let mut v = pts.clone();
                v.remove(index);
                actions.push(Action::Points(v));
                selected = index - 1;
                rows = false;
            }
            _ => {
                actions.push(Action::InteriorPointNotice);
            }
        }
    }
    ui.data_mut(|d| d.insert_temp(key, selected));
    (actions, selected, rows)
}
pub fn mask_reset(ui: &mut egui::Ui, graph: &Graph, text: &Labels) -> Vec<Action> {
    let mut out = Vec::new();
    ui.horizontal_wrapped(|ui| {
        if crate::text_button::show_owned(
            ui,
            "resetMaskChannel",
            text.text("Reset Channel"),
            false,
            egui::Id::unique((graph.target, graph.channel.key())),
        )
        .clicked()
        {
            out.push(Action::ResetChannel);
        }
        if crate::text_button::show_owned(
            ui,
            "resetMaskCurves",
            text.text("Reset Curves"),
            false,
            egui::Id::unique((graph.target, graph.channel.key())),
        )
        .clicked()
        {
            out.push(Action::ResetAll);
        }
    });
    out
}
pub fn rows(
    ui: &mut egui::Ui,
    controls: &[lightcraft_workspace_api::edit::Scalar],
    scope: basic::Scope,
    text: &Labels,
    options: crate::text_field::Options<'_>,
) -> Vec<basic::Placed> {
    controls.iter().enumerate().map(|(i, s)| basic::scalar(ui, s, i, scope, text, options)).collect()
}
pub fn reset_menu(ui: &mut egui::Ui, ch: Channel, text: &Labels) -> Vec<Action> {
    let label = if ch == Channel::Parametric {
        text.text("Reset Parametric Curve").to_string()
    } else {
        text.format(
            "Reset {} Channel",
            &[(
                "",
                text.text(match ch {
                    Channel::Red => "Red",
                    Channel::Green => "Green",
                    Channel::Blue => "Blue",
                    _ => "RGB",
                })
                .into(),
            )],
        )
    };
    use craft::ui::contract::{Props as _, Show as _};
    use craft::ui::menu::MenuItem;
    let mut actions = Vec::new();
    for (id, label, action) in
        [("curveMenu:resetChannel", label, Action::ResetChannel), ("curveMenu:resetAll", text.text("Reset All Curves").into(), Action::ResetAll)]
    {
        let shown = MenuItem::new(label).id_salt(("curve-reset-menu", id)).show(ui);
        if !form::measuring(ui) {
            crate::registry::register_response(id, shown.response.rect, &shown.response);
            if shown.ran {
                actions.push(action);
            }
        }
    }
    actions
}
pub fn footer(ui: &mut egui::Ui, owner: lightcraft_workspace_api::PhotoRef, model: &Presets, text: &Labels) -> Vec<Action> {
    let mut actions = Vec::new();
    let t = Tokens::get(ui.ctx());
    egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 22, top: 2, bottom: 4 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(text.text("Point Curve")).font(t.font(12.0)).color(t.text_label));
            let current = &model.current;
            let builtin = current.as_ref().is_none_or(|name| model.entries.iter().any(|p| p.builtin && &p.name == name));
            let label = if builtin { text.text(current.as_deref().unwrap_or("Custom")) } else { current.as_deref().unwrap_or("Custom") };
            use craft::ui::contract::Show as _;
            let face = craft::ui::buttons::Button::new(text.text("Point Curve preset").to_owned())
                .painted(label.to_owned())
                .id_salt(("curvePreset", owner))
                .show(ui);
            let activated = face.clicked();
            let r = face.response;
            if !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx()) {
                crate::registry::register_response("dropdown:curvePreset", r.rect, &r);
            }
            let active = ui.is_enabled() && !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
            // Keep traversal, contextual actions and dismissal in the same SDK menu system.
            // A framework-owned opener is reachable from other SDK controls before the menu is open.
            use craft::ui::contract::overlay::Trigger;
            use craft::ui::contract::{Props as _, ShowContainer as _};
            use craft::ui::menu::Menu;
            if !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx()) {
                // Use the button's SDK activation, not the external pointer-only press trigger.
                // Forget the open state after the panel stops drawing, as in Presets options.
                let pass = ui.ctx().cumulative_pass_nr();
                let slot = r.id.with("menu-open");
                let mut open = ui
                    .data(|d| d.get_temp::<(u64, bool)>(slot))
                    .filter(|(last, _)| *last == pass || last.saturating_add(1) == pass)
                    .is_some_and(|(_, open)| open);
                if active && activated {
                    open = !open;
                }
                Menu::new(text.text("Point Curve").to_owned())
                    .id_salt(("curve-preset-menu", owner))
                    .tab_exits()
                    .opened_by(&r, Trigger::Manual)
                    .open(craft::ui::contract::Bind::bound(&mut open))
                    .show(ui, |ui, _| {
                        ui.set_min_width(180.0);
                        let presets = &model.entries;
                        let mut user_seen = false;
                        for p in presets {
                            if !p.builtin && !user_seen {
                                user_seen = true;
                                ui.separator();
                            }
                            let id = format!("curvePreset:{}", p.name);
                            let (r, ran) = preset_item(
                                ui,
                                &id,
                                if p.builtin { text.text(&p.name) } else { &p.name },
                                Some(current.as_deref() == Some(p.name.as_str())),
                                active,
                                true,
                            );
                            if ran {
                                actions.push(Action::ApplyPreset(p.name.clone()));
                            }
                            if active && !p.builtin && !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx()) {
                                Menu::context(text.text("Delete Preset").to_owned(), &r).id_salt(("curve-preset-context", &p.name)).show(
                                    ui,
                                    |ui, _| {
                                        if preset_item(ui, &format!("curvePresetDelete:{}", p.name), text.text("Delete Preset"), None, active, true).1
                                        {
                                            actions.push(Action::DeletePreset(p.name.clone()));
                                        }
                                    },
                                );
                            }
                        }
                        ui.separator();
                        let shaped = current.as_deref() != Some("Linear");
                        if preset_item(ui, "curvePresetMenu:save", text.text("Save Point Curve…"), None, active, shaped).1 {
                            actions.push(Action::SavePreset);
                        }
                        if preset_item(ui, "curvePresetMenu:import", text.text("Import Presets…"), None, active, model.can_import).1 {
                            actions.push(Action::ImportPresets);
                        }
                        let can_export = model.can_export;
                        if preset_item(ui, "curvePresetMenu:export", text.text("Export Presets…"), None, active, can_export).1 {
                            actions.push(Action::ExportPresets);
                        }
                        if presets.iter().any(|p| !p.builtin) {
                            ui.label(RichText::new(text.text("Right-click a preset to delete it")).font(t.font(11.0)).color(t.text_dim));
                        }
                    });
                ui.data_mut(|d| {
                    if open {
                        d.insert_temp(slot, (pass, true));
                    } else {
                        d.remove::<(u64, bool)>(slot);
                    }
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let r = crate::text_button::show_owned_face(
                    ui,
                    "curveReset",
                    text.text("Reset"),
                    false,
                    crate::text_button::Face::Quiet,
                    egui::Id::unique(owner),
                )
                .on_hover_text(
                    text.text("Reset all curves: point curves (all channels) and parametric (double-click a channel to reset only that one)"),
                );
                if r.clicked() {
                    actions.push(Action::ResetAll);
                }
            });
        });
    });
    actions
}

/// Render one SDK row inside the Point Curve menu. Its real response also owns secondary-click deletion.
fn preset_item(ui: &mut egui::Ui, id: &str, label: &str, checked: Option<bool>, parent_active: bool, enabled: bool) -> (egui::Response, bool) {
    use craft::ui::contract::{Props as _, Show as _};
    let ordinary = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
    let mut item = craft::ui::menu::MenuItem::new(label.to_owned()).id_salt(("curve-preset-menu", id)).enabled(parent_active && enabled);
    if let Some(selected) = checked {
        item = item.entry_checked(selected);
    }
    let out = ui.add_enabled_ui(parent_active && enabled, |ui| item.show(ui)).inner;
    if parent_active && ordinary {
        crate::registry::register_response(id, out.response.rect, &out.response);
    }
    (out.response, parent_active && ordinary && enabled && ui.is_enabled() && out.ran)
}

pub const KEYS: &[&str] = &[
    "Add",
    "Blue",
    "Blue channel",
    "Curve channel",
    "Custom",
    "Delete",
    "Delete Preset",
    "Export Presets…",
    "Green",
    "Green channel",
    "Import Presets…",
    "Input histogram unavailable",
    "Linear",
    "Loading input histogram...",
    "Luma",
    "Mask Curve",
    "Medium Contrast",
    "Next",
    "Parametric curve",
    "Point Curve",
    "Point Curve preset",
    "Point curve",
    "Prev",
    "RGB",
    "Red",
    "Red channel",
    "Reset",
    "Reset All Curves",
    "Reset Channel",
    "Reset Curves",
    "Reset Parametric Curve",
    "Reset {} Channel",
    "Right-click a preset to delete it",
    "Sampled input",
    "Sampled tones entering the selected curve, across the whole crop. Parametric comes first, then Point, then Red, Green and Blue. Point and Parametric show a luminance summary. HDR edits use the SDR preview rendition.",
    "Save Point Curve…",
    "Strong Contrast",
    "Targeted adjustment: drag up/down on the photo to adjust the curve there",
    "Tone Curve",
];
