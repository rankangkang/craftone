//! Track menu and canvas painting using presentation values only.
use crate::theme::Tokens;
use crate::{
    form::{measuring, register},
    labels::Labels,
};
use egui::{Pos2, Rect, Stroke, pos2};
use lightcraft_workspace_api::map as v;
pub fn draw(painter: &egui::Painter, t: &Tokens, canvas: Rect, drawing: &v::Drawing) -> (usize, Vec<(u64, v::Point)>) {
    let active = drawing.active;
    let at = |p: &v::Point| pos2(canvas.min.x + p.x as f32, canvas.min.y + p.y as f32);
    let mut drawn = 0;
    // the other tracks first (dimmed when one is picked), the active one on top
    let mut order: Vec<usize> = (0..drawing.lines.len()).filter(|i| Some(*i) != active).collect();
    order.extend(active.filter(|a| *a < drawing.lines.len()));
    for i in order {
        let on = active.is_none_or(|a| a == i);
        let (w, color) = if on { (3.0, t.map_track) } else { (2.0, t.map_track.gamma_multiply(0.45)) };
        for line in &drawing.lines[i].lines {
            let pts: Vec<Pos2> = line.iter().map(at).filter(|p| p.x.is_finite() && p.y.is_finite()).collect();
            drawn += pts.len();
            match pts.as_slice() {
                [] => {}
                [one] => {
                    painter.circle(*one, w + 1.0, color, Stroke::new(1.5, t.map_track_casing));
                }
                _ => {
                    if on {
                        painter.add(egui::Shape::line(pts.clone(), Stroke::new(w + 2.5, t.map_track_casing)));
                    }
                    painter.add(egui::Shape::line(pts, Stroke::new(w, color)));
                }
            }
        }
    }

    let mut shown = Vec::new();
    for (id, pos) in &drawing.ticks {
        let q = pos2(canvas.min.x + pos.x as f32, canvas.min.y + pos.y as f32);
        if !canvas.expand(4.0).contains(q) {
            continue;
        }
        painter.circle(q, 4.0, t.map_edge_hover, Stroke::new(2.0, t.accent));
        shown.push((id.id, v::Point { x: f64::from(q.x), y: f64::from(q.y) }));
    }
    (drawn, shown)
}

fn duration(secs: f64) -> String {
    let s = if secs.is_finite() { secs.max(0.0).round() as u64 } else { 0 };
    let (h, m, sec) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 {
        format!("{h} h {m:02} min")
    } else if m > 0 {
        format!("{m} min {sec:02} s")
    } else {
        format!("{sec} s")
    }
}

pub fn button(ui: &mut egui::Ui, r: &v::TrackMenu, can_load: bool, labels: &Labels) -> Vec<v::TrackAction> {
    let mut actions = Vec::new();
    let b = ui.selectable_label(r.loaded, labels.text("Tracklog"));
    register(ui, "map:tracklog", b.rect);
    let hover = if r.loaded { r.hover.as_str() } else { labels.text("Load a GPS track log (GPX) to show it on the map and tag photos from it") };
    let b = b.on_hover_text(hover);
    if !measuring(ui) {
        egui::Popup::menu(&b).show(|ui| menu(ui, r, can_load, labels, &mut actions));
    }
    actions
}
fn item(ui: &mut egui::Ui, id: &str, enabled: bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    let b = ui.add_enabled(enabled, egui::Button::new(text));
    register(ui, format!("map:tracklog:{id}"), b.rect);
    b
}

fn menu(ui: &mut egui::Ui, r: &v::TrackMenu, can_load: bool, labels: &Labels, actions: &mut Vec<v::TrackAction>) {
    let t = Tokens::get(ui.ctx());
    ui.set_min_width(300.0);
    if !r.loaded {
        if item(ui, "load", can_load, labels.text("Load Tracklog…")).clicked() {
            ui.close();
            actions.push(v::TrackAction::Load);
        }
        recent_menu(ui, r, labels, actions);
        return;
    }
    let dim = |s: String| egui::RichText::new(s).font(t.font(11.5)).color(t.text_label);
    let head = ui.label(egui::RichText::new(r.name.as_str()).font(t.semibold(12.5)).color(t.text));
    register(ui, "map:tracklog:name", head.rect);
    // the tracks: all, or one (what Auto-Tag uses and the map highlights)
    let tracks = &r.tracks;
    let active = r.active;
    if r.count > 1 {
        let all = ui.add(egui::Button::selectable(active.is_none(), labels.format("All Tracks ({n})", &[("n", (r.count).to_string())])));
        register(ui, "map:tracklog:track:all", all.rect);
        if all.clicked() && active.is_some() {
            ui.close();
            actions.push(v::TrackAction::Active(None));
        }
    }
    let off = r.offset.clone();
    for tr in tracks.iter() {
        let i = tr.index;
        let name = if tr.name.is_empty() { labels.format("Track {n}", &[("n", (i + 1).to_string())]) } else { tr.name.clone() };
        let text = format!("{name} · {} {}", tr.points, labels.text("points"));
        let on = active == Some(i) || (r.count == 1 && active.is_none());
        let b = ui.add(egui::Button::selectable(on, text));
        register(ui, format!("map:tracklog:track:{i}"), b.rect);
        if b.clicked() && active != Some(i) {
            ui.close();
            actions.push(v::TrackAction::Active(Some(i)));
        }
    }
    if r.more > 0 {
        ui.label(dim(labels.format("{n} more tracks", &[("n", (r.more).to_string())])));
    }
    ui.separator();
    // the time range, on the camera's clock (the offset tagging uses)
    let zone = match &off {
        Some(o) => labels.format("camera time, UTC{o}", &[("o", (o).to_string())]),
        None => labels.text("UTC: no time zone offset set").to_string(),
    };
    let info = ui.label(dim(format!(
        "{}  {}\n{}  {}\n{}  {}  ({zone})",
        labels.text("Start:"),
        r.start,
        labels.text("End:"),
        r.end,
        labels.text("Duration:"),
        duration(r.duration),
    )));
    register(ui, "map:tracklog:info", info.rect);
    let offset_label = match &off {
        Some(o) => labels.format("Set Time Zone Offset… (UTC{o})", &[("o", (o).to_string())]),
        None => labels.text("Set Time Zone Offset…").to_string(),
    };
    if item(ui, "offset", true, offset_label).clicked() {
        ui.close();
        actions.push(v::TrackAction::Offset);
    }
    ui.separator();
    let n = r.targets;
    let label = if n == 1 {
        labels.text("Auto-Tag Selected Photo").to_string()
    } else {
        labels.format("Auto-Tag {n} Selected Photos", &[("n", (n).to_string())])
    };
    let b = item(ui, "autoTag", r.can_tag, label);
    let b = if let Some(on_track) = r.on_track {
        b.on_hover_text(labels.format("{m} of them fall within the track's time range", &[("m", (on_track).to_string())]))
    } else {
        b
    };
    if b.clicked() {
        ui.close();
        actions.push(v::TrackAction::AutoTag);
    }
    if item(ui, "fit", true, labels.text("Fit Map to Tracklog")).clicked() {
        ui.close();
        actions.push(v::TrackAction::Fit);
    }
    ui.separator();
    if item(ui, "load", can_load, labels.text("Load Another Tracklog…")).clicked() {
        ui.close();
        actions.push(v::TrackAction::Load);
    }
    recent_menu(ui, r, labels, actions);
    if item(ui, "clear", true, labels.text("Clear Tracklog")).clicked() {
        ui.close();
        actions.push(v::TrackAction::Clear);
    }
}

/// Recent Tracklogs ▸: the logs loaded last (a file that is gone greyed, its path on hover), then
/// Clear Recent Tracklogs.
fn recent_menu(ui: &mut egui::Ui, r: &v::TrackMenu, labels: &Labels, actions: &mut Vec<v::TrackAction>) {
    if r.recent.is_empty() {
        return;
    }
    let mut load = None;
    let mut clear = false;
    let menu = ui.menu_button(labels.text("Recent Tracklogs"), |ui| {
        for (i, item) in r.recent.iter().enumerate() {
            // a greyed entry still shows its path (egui shows no hover text on a disabled widget)
            let b = ui
                .add_enabled(item.available, egui::Button::new(&item.name))
                .on_hover_text(item.path.as_str())
                .on_disabled_hover_text(item.path.as_str());
            register(ui, format!("map:tracklog:recent:{i}"), b.rect);
            if b.clicked() {
                load = Some(i);
            }
        }
        ui.separator();
        let c = ui.button(labels.text("Clear Recent Tracklogs"));
        register(ui, "map:tracklog:recentClear", c.rect);
        clear = c.clicked();
    });
    register(ui, "map:tracklog:recent", menu.response.rect);
    if let Some(i) = load {
        ui.close();
        actions.push(v::TrackAction::LoadRecent(i));
    } else if clear {
        ui.close();
        actions.push(v::TrackAction::ClearRecent);
    }
}

pub const KEYS: &[&str] = &[
    "All Tracks ({n})",
    "Auto-Tag Selected Photo",
    "Auto-Tag {n} Selected Photos",
    "Clear Tracklog",
    "Clear Recent Tracklogs",
    "Duration:",
    "End:",
    "Fit Map to Tracklog",
    "Load Another Tracklog…",
    "Load Tracklog…",
    "Load a GPS track log (GPX) to show it on the map and tag photos from it",
    "Recent Tracklogs",
    "Set Time Zone Offset…",
    "Set Time Zone Offset… (UTC{o})",
    "Start:",
    "Track {n}",
    "Tracklog",
    "UTC: no time zone offset set",
    "camera time, UTC{o}",
    "points",
    "{m} of them fall within the track's time range",
    "{n} more tracks",
];
