//! Saved locations on the Map view (LRC-MAP-LOCATIONS): every location in view is a circle with its
//! name; the active one (picked in the list) has a centre and a radius handle that move it (unless
//! Lock Markers is on), saved when let go (`map.location.update`). The tree itself draws in
//! `lightcraft_workspace_ui::locations`; this host adapter supplies the runtime model and performs
//! the returned requests through registered commands.

use std::collections::HashSet;

use egui::{Painter, Pos2, Rect};
use lightcraft_engine::locations::MAX_DEPTH;
use lightcraft_engine::map::Viewport;
use lightcraft_geom::LatLon;
use lightcraft_workspace_ui::locations::{comma_is_ambiguous, metres_per, radius_text, unit_of};
pub use lightcraft_workspace_ui::map_view::LocationDrag;
use serde_json::{Value, json};

use crate::{LightcraftApp, state::MapUi};

pub(crate) use lightcraft_workspace_ui::locations::row_has_focus;
#[cfg(test)]
pub(crate) use lightcraft_workspace_ui::locations::rows_focus_id;

/// A location as drawn this frame (`map.state` → `locations`).
#[derive(Clone, Debug)]
pub struct DrawnLocation {
    pub id: u64,
    pub at: Pos2,
    pub radius_px: f32,
    pub active: bool,
}

/// Adapt the engine's projected circles into the independent canvas surface.
pub fn draw(app: &mut LightcraftApp, ui: &egui::Ui, painter: &Painter, canvas: Rect, vp: &Viewport, m: &MapUi) {
    use lightcraft_workspace_api::map as v;
    let movement = m.location_drag.map(|d| v::LocationMove {
        id: d.id,
        handle: d.handle,
        at: v::Point { x: f64::from(d.at.x - canvas.left()), y: f64::from(d.at.y - canvas.top()) },
    });
    let model = lightcraft_workspace_runtime::map_view::circles(
        app.runtime().session(),
        lightcraft_workspace_runtime::map_view::view(*vp),
        m.active_location,
        movement,
    );
    let output = lightcraft_workspace_ui::map_view::circles(
        ui,
        painter,
        canvas,
        &model,
        lightcraft_workspace_ui::map_view::CircleOptions { locked: m.locked, view: lightcraft_workspace_runtime::map_view::view(*vp) },
        &super::map_labels(ui.ctx()),
    );
    app.map_drawn.locations.extend(output.drawn.into_iter().map(|(id, at, radius_px, active)| DrawnLocation { id, at, radius_px, active }));
    if let Some(id) = output.focused {
        crate::canvas_keys::mark_focused(ui.ctx(), id);
    }
    if let Some(r) = output.operation
        && let Err(e) = lightcraft_workspace_runtime::map_view::command(app.runtime().session(), &r).and_then(|(id, p)| app.run(id, p))
    {
        app.toast(ui.ctx(), e);
    }
}

/// Zoom that shows a circle of `radius` metres in a map of ~800 points.
pub fn zoom_for(radius: f64) -> f64 {
    let r = if radius.is_finite() { radius.max(1.0) } else { 1000.0 };
    (40_075_016.0 / (r * 2.0 * 3.0)).log2().clamp(2.0, 17.0)
}

enum RowKind {
    Location(u64),
    Folder(u64),
}

/// The navigator panel's saved locations: the independent tree draws, and the host performs the
/// requests it returns.
pub fn list(app: &mut LightcraftApp, ui: &mut egui::Ui, m: &mut MapUi, center: &mut LatLon, zoom: &mut f64) {
    use lightcraft_workspace_api::map as v;
    if app.caches.map_locations.changed_library(app.runtime().session()) {
        m.renaming = None;
        m.renaming_folder = None;
        m.confirm_delete = None;
        m.confirm_delete_folder = None;
        m.editing_radius = None;
        m.radius_typed = false;
        m.active_location = None;
        m.active_folder = None;
        m.said = None;
    }
    let epoch = app.selection_seen.1;
    let counts = {
        let (runtime, points, caches) = app.split_runtime_map_points_caches();
        points.saved(runtime.session(), &mut caches.photos, epoch)
    };
    let model = {
        let (runtime, points, caches) = app.split_runtime_map_points_caches();
        caches.map_locations.view_with_inside(runtime.session(), counts, points.inside.as_ref())
    };
    let mut state = v::LocationState {
        active: m.active_location,
        active_folder: m.active_folder,
        renaming: m.renaming.take(),
        renaming_folder: m.renaming_folder.take(),
        confirm_delete: m.confirm_delete,
        confirm_delete_folder: m.confirm_delete_folder,
        editing_radius: m.editing_radius.take(),
        radius_typed: m.radius_typed,
        radius_unit: m.radius_unit.clone(),
        said: m.said.take(),
        carrying: app.ui.dragging_photos.is_some(),
    };
    let labels = super::map_labels(ui.ctx());
    let ctx = ui.ctx().clone();
    let requests = lightcraft_workspace_ui::locations::list(ui, &mut state, &model, &labels, crate::text_field::options(&ctx));
    m.active_location = state.active;
    m.active_folder = state.active_folder;
    m.renaming = state.renaming;
    m.renaming_folder = state.renaming_folder;
    m.confirm_delete = state.confirm_delete;
    m.confirm_delete_folder = state.confirm_delete_folder;
    m.editing_radius = state.editing_radius;
    m.radius_typed = state.radius_typed;
    m.radius_unit = state.radius_unit;
    m.said = state.said;
    for r in requests {
        handle(app, &ctx, m, (center, zoom), r);
    }
}

fn handle(
    app: &mut LightcraftApp,
    ctx: &egui::Context,
    m: &mut MapUi,
    view: (&mut LatLon, &mut f64),
    r: lightcraft_workspace_api::map::LocationRequest,
) {
    use lightcraft_workspace_api::map::LocationAction as A;
    match r.action {
        A::New => new_location(app, ctx, m, *view.0),
        A::NewFolder(parent) => new_folder(app, ctx, m, parent),
        A::GoTo => act(app, ctx, m, view, r.id, "goto", Value::Null),
        A::Select(on) => act(app, ctx, m, view, r.id, if on { "select" } else { "deselect" }, Value::Null),
        A::Rename(name) => act(app, ctx, m, view, r.id, "rename", json!(name)),
        A::Private(on) => act(app, ctx, m, view, r.id, "private", json!(on)),
        A::Remove => act(app, ctx, m, view, r.id, "remove", Value::Null),
        A::FolderOpen(open) => act_folder(app, ctx, m, r.id, "open", json!(open)),
        A::FolderSelect(on) => act_folder(app, ctx, m, r.id, if on { "select" } else { "deselect" }, Value::Null),
        A::FolderRename(name) => act_folder(app, ctx, m, r.id, "rename", json!(name)),
        A::FolderRemove => act_folder(app, ctx, m, r.id, "remove", Value::Null),
        A::MoveLocation(to) => move_row(app, ctx, m, RowKind::Location(r.id), to),
        A::MoveFolder(to) => move_row(app, ctx, m, RowKind::Folder(r.id), to),
        A::SetRadius(text) => act(app, ctx, m, view, r.id, "setRadius", json!(text)),
        A::DropPhotos => act(app, ctx, m, view, r.id, "dropPhotos", Value::Null),
        A::ConfirmList => {
            if let Err(e) = app.run("map.locations.confirm", json!({})) {
                app.toast(ctx, e);
            }
        }
    }
}

/// A row moved into a folder (none: the top level), announcing where it went.
fn move_row(app: &mut LightcraftApp, ctx: &egui::Context, m: &mut MapUi, row: RowKind, to: Option<u64>) {
    let (r, name) = match row {
        RowKind::Location(id) => {
            (app.run("map.location.update", json!({"id": id, "folder": to})), app.runtime().session().map.locations.get(id).map(|l| l.name.clone()))
        }
        RowKind::Folder(id) => {
            (app.run("map.folder.update", json!({"id": id, "parent": to})), app.runtime().session().map.locations.folder(id).map(|f| f.name.clone()))
        }
    };
    match r {
        Ok(_) => {
            let name = name.unwrap_or_default();
            m.said = Some(match to.and_then(|f| app.runtime().session().map.locations.folder(f)) {
                Some(f) => crate::i18n::tr_format!("Moved “{name}” into “{folder}”", name = name, folder = f.name),
                None => crate::i18n::tr_format!("Moved “{name}” to the top level", name = name),
            });
            m.renaming = None;
            m.renaming_folder = None;
        }
        Err(e) => app.toast(ctx, e),
    }
}

/// `+`: a location around the selected photos that have a position, else at the map's centre, in
/// the folder picked.
fn new_location(app: &mut LightcraftApp, ctx: &egui::Context, m: &mut MapUi, center: LatLon) {
    let n = app.runtime().session().map.locations.len() + 1;
    let name = crate::i18n::tr_format!("Location {n}", n = n);
    let request = lightcraft_workspace_api::map::Request {
        library: app.runtime().library_generation(),
        operation: lightcraft_workspace_api::map::Operation::NewLocation {
            name: name.clone(),
            center: [center.lat, center.lon],
            folder: m.active_folder,
        },
    };
    let result = lightcraft_workspace_runtime::map_view::command(app.runtime().session(), &request).and_then(|(id, p)| app.run(id, p));
    match result {
        Ok(v) => {
            if let Err(e) = reveal(app, v["folder"].as_u64()) {
                app.toast(ctx, e);
            }
            m.active_location = v["id"].as_u64();
            // one name at a time: a folder's open field is left
            m.renaming_folder = None;
            m.renaming = m.active_location.map(|id| (id, name));
        }
        Err(e) => app.toast(ctx, e),
    }
}

/// Open `folder` and every folder above it, so a row just made in it is listed (and named in place).
pub(super) fn reveal(app: &mut LightcraftApp, folder: Option<u64>) -> Result<(), String> {
    let mut at = folder;
    for _ in 0..MAX_DEPTH {
        let Some(f) = at.and_then(|id| app.runtime().session().map.locations.folder(id).cloned()) else { return Ok(()) };
        if !f.open {
            app.run("map.folder.update", json!({"id": f.id, "open": true}))?;
        }
        at = f.parent;
    }
    Ok(())
}

/// The folder button and New Folder Inside: a folder in `parent` (which opens, with those above it),
/// named in place. The folder picked stays as it was, so the next row still goes where it went.
fn new_folder(app: &mut LightcraftApp, ctx: &egui::Context, m: &mut MapUi, parent: Option<u64>) {
    let n = app.runtime().session().map.locations.folders().len() + 1;
    let name = crate::i18n::tr_format!("Folder {n}", n = n);
    let parent = parent.filter(|f| app.runtime().session().map.locations.folder(*f).is_some());
    match app.run("map.folder.add", json!({"name": name, "parent": parent})) {
        Ok(v) => {
            if let Err(e) = reveal(app, parent) {
                app.toast(ctx, e);
            }
            m.renaming_folder = v["id"].as_u64().map(|id| (id, name));
            m.renaming = None;
        }
        Err(e) => app.toast(ctx, e),
    }
}

/// What a folder row, its menu or the confirmation asked for.
fn act_folder(app: &mut LightcraftApp, ctx: &egui::Context, m: &mut MapUi, id: u64, what: &str, v: Value) {
    let r = match what {
        // a second click lets the folder go: new locations and folders then land at the top level again
        "pick" => {
            // the picked one again: unpicked, so new rows go to the top level
            m.active_folder = (m.active_folder != Some(id)).then_some(id);
            Ok(Value::Null)
        }
        "open" => app.run("map.folder.update", json!({"id": id, "open": v})),
        "select" | "deselect" => select_inside(app, "map.folder.photos", id, what == "select"),
        "rename" if v.is_null() => {
            // the field of this folder left: stop; asked from the menu: start (another one's stops)
            m.renaming_folder = match m.renaming_folder.take() {
                Some((cur, _)) if cur == id => None,
                _ => app.runtime().session().map.locations.folder(id).map(|f| (id, f.name.clone())),
            };
            if m.renaming_folder.is_some() {
                m.renaming = None;
            }
            lightcraft_workspace_ui::locations::give_back_focus(ctx, id, true);
            Ok(Value::Null)
        }
        "rename" => {
            m.renaming_folder = None;
            lightcraft_workspace_ui::locations::give_back_focus(ctx, id, true);
            app.run("map.folder.update", json!({"id": id, "name": v}))
        }
        "delete" => {
            // one question at a time
            m.confirm_delete_folder = Some(id);
            m.confirm_delete = None;
            Ok(Value::Null)
        }
        "remove" => {
            m.confirm_delete_folder = None;
            if m.renaming_folder.as_ref().is_some_and(|(f, _)| *f == id) {
                m.renaming_folder = None;
            }
            if m.active_folder == Some(id) {
                m.active_folder = None;
            }
            app.run("map.folder.remove", json!({"id": id}))
        }
        _ => Ok(Value::Null),
    };
    if let Err(e) = r {
        app.toast(ctx, e);
    }
}

/// Add the photos in view inside location or folder `id` (`command`: its `….photos`) to the
/// selection, or take them out of it (the active one kept when it stays).
fn select_inside(app: &mut LightcraftApp, command: &str, id: u64, add: bool) -> Result<Value, String> {
    let found = app.runtime_mut().execute(command, &json!({"id": id, "inView": true})).map_err(|e| e.to_string())?;
    let inside: Vec<u64> = found["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
    if add {
        return app.run("library.select", json!({"ids": inside, "mode": "add"}));
    }
    // a set, so unticking a large location over a large selection stays linear
    let inside: HashSet<u64> = inside.into_iter().collect();
    let rest: Vec<u64> = app.runtime().session().selection.ids.iter().map(|p| p.0).filter(|p| !inside.contains(p)).collect();
    let active = app.runtime().session().selection.active.map(|a| a.0).filter(|a| rest.contains(a));
    let mut q = json!({"ids": rest});
    if let Some(a) = active {
        q["active"] = json!(a);
    }
    app.run("library.select", q)
}

/// What a list row, its menu or the confirmation asked for.
/// (`view`: the map's centre and zoom, which Go To moves)
fn act(app: &mut LightcraftApp, ctx: &egui::Context, m: &mut MapUi, view: (&mut LatLon, &mut f64), id: u64, what: &str, v: Value) {
    let (center, zoom) = view;
    let r = match what {
        "goto" => {
            if let Some(l) = app.runtime().session().map.locations.get(id)
                && let Some(c) = LatLon::new(l.lat, l.lon)
            {
                *center = c;
                *zoom = zoom_for(l.radius);
                m.fitted = true;
            }
            m.active_location = Some(id);
            // a location at the top level was picked: new ones go there too, not into the folder picked before
            if app.runtime().session().map.locations.get(id).is_some_and(|l| l.folder.is_none()) {
                m.active_folder = None;
            }
            Ok(Value::Null)
        }
        "select" | "deselect" => select_inside(app, "map.location.photos", id, what == "select"),
        "rename" if v.is_null() => {
            // the field of this location left: stop; asked from the menu: start (another one's stops)
            m.renaming = match m.renaming.take() {
                Some((cur, _)) if cur == id => None,
                _ => app.runtime().session().map.locations.get(id).map(|l| (id, l.name.clone())),
            };
            if m.renaming.is_some() {
                m.renaming_folder = None;
            }
            lightcraft_workspace_ui::locations::give_back_focus(ctx, id, false);
            Ok(Value::Null)
        }
        "rename" => {
            m.renaming = None;
            lightcraft_workspace_ui::locations::give_back_focus(ctx, id, false);
            app.run("map.location.update", json!({"id": id, "name": v}))
        }
        "radius" => {
            m.editing_radius = app.runtime().session().map.locations.get(id).map(|l| (id, radius_text(l.radius, unit_of(&m.radius_unit))));
            m.radius_typed = false;
            Ok(Value::Null)
        }
        // the number typed, in the unit picked (a decimal comma is read as a point); the engine
        // refuses what is out of range, and the editor stays open to correct it
        "setRadius" => {
            let raw = v.as_str().unwrap_or_default().trim();
            let unit = unit_of(&m.radius_unit);
            let typed = raw.replace(',', ".");
            if !m.radius_typed && app.runtime().session().map.locations.get(id).is_some() {
                // nothing typed: the radius is kept as it is, whatever the text says (its shown decimals may
                // have rounded it, and it may have changed since the editor opened); a number typed is read
                // in the unit picked, even one that matches the rounded display
                m.editing_radius = None;
                lightcraft_workspace_ui::locations::give_back_focus(ctx, id, false);
                Ok(Value::Null)
            } else if comma_is_ambiguous(raw) {
                // "1,500" could be 1.5 or 1500: refused, not guessed (a private location's circle would
                // shrink a thousandfold)
                Err(crate::i18n::tr("Write the radius with a decimal point and no thousands separator").to_string())
            } else {
                match typed.parse::<f64>().ok().filter(|r| r.is_finite()) {
                    None => Err(crate::i18n::tr("The radius is a number").to_string()),
                    Some(r) => {
                        let metres = r * metres_per(unit);
                        // a value too large for the metres overflows to infinity: refused here, not sent as null
                        if metres.is_finite() {
                            app.run("map.location.update", json!({"id": id, "radius": metres})).inspect(|_| {
                                m.editing_radius = None;
                                lightcraft_workspace_ui::locations::give_back_focus(ctx, id, false);
                            })
                        } else {
                            Err(crate::i18n::tr("The radius is out of range").to_string())
                        }
                    }
                }
            }
        }
        "private" => app.run("map.location.update", json!({"id": id, "private": v})),
        "delete" => {
            // one question at a time
            m.confirm_delete = Some(id);
            m.confirm_delete_folder = None;
            Ok(Value::Null)
        }
        "remove" => {
            m.confirm_delete = None;
            if m.renaming.as_ref().is_some_and(|(l, _)| *l == id) {
                m.renaming = None;
            }
            if m.active_location == Some(id) {
                m.active_location = None;
            }
            app.run("map.location.remove", json!({"id": id}))
        }
        // photos carried from the filmstrip and let go on the row: they get its centre (one undo step)
        "dropPhotos" => match (app.ui.dragging_photos.take(), app.runtime().session().map.locations.get(id)) {
            (Some(ids), Some(l)) => {
                let (lat, lon) = (l.lat, l.lon);
                app.run("photo.setGps", json!({"ids": ids, "lat": lat, "lon": lon}))
            }
            _ => Ok(Value::Null),
        },
        _ => Ok(Value::Null),
    };
    if let Err(e) = r {
        app.toast(ctx, e);
    }
}

/// `map.state` → `locations`: each location drawn last frame `{id, x, y, radiusPx, active}`.
pub fn state(app: &LightcraftApp) -> Value {
    json!(
        app.map_drawn
            .locations
            .iter()
            .map(|l| json!({"id": l.id, "x": l.at.x, "y": l.at.y, "radiusPx": l.radius_px, "active": l.active}))
            .collect::<Vec<_>>()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A saved location, two folders' worth of rows and a context to run `act` on.
    fn app_with_rows() -> (LightcraftApp, egui::Context, u64, u64, u64) {
        let mut app = LightcraftApp::new(lightcraft_engine::Session::new(), crate::Services::default());
        let mut add = |name: &str| {
            app.run("map.location.add", json!({"name": name, "lat": 10.0, "lon": 10.0, "radius": 1500})).unwrap()["id"].as_u64().unwrap()
        };
        let (a, b) = (add("Aaa"), add("Bbb"));
        let folder = app.run("map.folder.add", json!({"name": "Europe"})).unwrap()["id"].as_u64().unwrap();
        (app, egui::Context::default(), a, b, folder)
    }

    fn act_on(app: &mut LightcraftApp, ctx: &egui::Context, m: &mut MapUi, id: u64, what: &str, v: Value) {
        let (mut center, mut zoom) = (LatLon { lat: 0.0, lon: 0.0 }, 5.0);
        act(app, ctx, m, (&mut center, &mut zoom), id, what, v);
    }

    /// Given a location being renamed, When Rename… is asked for another row, Then that row's field opens
    /// (the first one's text is dropped); asked again for the same row it closes; and a folder's rename and a
    /// location's are never open together.
    #[test]
    fn a_rename_asked_for_another_row_opens_it_and_only_one_field_is_open() {
        let (mut app, ctx, a, b, folder) = app_with_rows();
        let mut m = MapUi::default();
        act_on(&mut app, &ctx, &mut m, a, "rename", Value::Null);
        m.renaming.as_mut().unwrap().1 = "typed".into();
        act_on(&mut app, &ctx, &mut m, b, "rename", Value::Null);
        assert_eq!(m.renaming.as_ref().map(|r| r.0), Some(b), "the other row's field opened");
        act_on(&mut app, &ctx, &mut m, b, "rename", Value::Null);
        assert!(m.renaming.is_none(), "asked again for the same row: closed");
        act_on(&mut app, &ctx, &mut m, a, "rename", Value::Null);
        act_folder(&mut app, &ctx, &mut m, folder, "rename", Value::Null);
        assert!(m.renaming.is_none() && m.renaming_folder.is_some(), "a folder's rename took the location's place");
        act_on(&mut app, &ctx, &mut m, a, "rename", Value::Null);
        assert!(m.renaming.is_some() && m.renaming_folder.is_none(), "and the other way round");
    }

    /// Given Edit Radius… open and nothing typed, When the radius changed meanwhile and Apply is pressed, Then the
    /// new radius stays; a number typed that could be read two ways ("1,500") is refused.
    #[test]
    fn edit_radius_unedited_keeps_a_radius_changed_meanwhile_and_refuses_an_ambiguous_comma() {
        let (mut app, ctx, a, _, _) = app_with_rows();
        let mut m = MapUi::default();
        let radius = |app: &LightcraftApp| app.session.map.locations.get(a).unwrap().radius;
        act_on(&mut app, &ctx, &mut m, a, "radius", Value::Null);
        app.run("map.location.update", json!({"id": a, "radius": 3000})).unwrap();
        act_on(&mut app, &ctx, &mut m, a, "setRadius", json!("1.5"));
        assert_eq!(radius(&app), 3000.0, "the draft wasn't typed: the radius as it is now");
        assert!(m.editing_radius.is_none(), "closed");
        act_on(&mut app, &ctx, &mut m, a, "radius", Value::Null);
        m.radius_typed = true;
        act_on(&mut app, &ctx, &mut m, a, "setRadius", json!("1,500"));
        assert_eq!(radius(&app), 3000.0, "1,500 km isn't guessed");
        assert!(m.editing_radius.is_some(), "the editor stays open to correct it");
        act_on(&mut app, &ctx, &mut m, a, "setRadius", json!("1,5"));
        assert_eq!(radius(&app), 1500.0, "a decimal comma is read as a point");
    }

    /// Given a folder picked, When it is clicked again, Then it is let go; picking a top-level location lets go too.
    #[test]
    fn a_picked_folder_can_be_unpicked() {
        let (mut app, ctx, a, _, folder) = app_with_rows();
        let mut m = MapUi::default();
        act_folder(&mut app, &ctx, &mut m, folder, "pick", Value::Null);
        assert_eq!(m.active_folder, Some(folder));
        act_folder(&mut app, &ctx, &mut m, folder, "pick", Value::Null);
        assert_eq!(m.active_folder, None, "a second click");
        act_folder(&mut app, &ctx, &mut m, folder, "pick", Value::Null);
        act_on(&mut app, &ctx, &mut m, a, "goto", Value::Null);
        assert_eq!(m.active_folder, None, "a location at the top level was picked");
    }
}
