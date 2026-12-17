use lightcraft_engine::Session;
use lightcraft_workspace_api::map as v;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Default)]
pub struct Cache {
    key: Option<(u64, u64, u64)>,
    counts: Option<Arc<[(u64, usize, bool)]>>,
    view: Arc<v::Locations>,
}

impl Cache {
    pub fn changed_library(&self, s: &Session) -> bool {
        self.key.is_some_and(|(library, _, _)| library != s.library_generation())
    }

    pub fn view(&mut self, s: &Session, counts: Arc<[(u64, usize, bool)]>) -> Arc<v::Locations> {
        self.view_with_inside(s, counts, None)
    }

    pub fn view_with_inside(
        &mut self,
        s: &Session,
        counts: Arc<[(u64, usize, bool)]>,
        inside: Option<&(u64, HashMap<u64, Vec<u64>>)>,
    ) -> Arc<v::Locations> {
        let inside_rev = inside.map_or(0, |(r, _)| *r);
        let key = (s.library_generation(), s.map.locations.revision(), inside_rev);
        if self.key == Some(key) && self.counts.as_ref().is_some_and(|old| Arc::ptr_eq(old, &counts)) {
            return self.view.clone();
        }
        let rows: Vec<v::Location> = s
            .map
            .locations
            .list()
            .iter()
            .zip(counts.iter())
            .map(|(l, &(id, count, selected))| v::Location {
                id,
                name: l.name.clone(),
                private: l.private,
                count,
                selected,
                folder: l.folder,
                radius: l.radius,
            })
            .collect();
        let selected_of =
            |id: u64| -> (usize, bool) { counts.iter().find(|(row, _, _)| *row == id).map_or((0, false), |&(_, count, selected)| (count, selected)) };
        let folders = s
            .map
            .locations
            .folders()
            .iter()
            .map(|f| {
                let in_folder = s.map.locations.locations_in(f.id);
                let all_selected = in_folder.iter().all(|l| {
                    let (count, selected) = selected_of(l.id);
                    count == 0 || selected
                });
                let count = match inside {
                    Some((_, ids)) => {
                        let mut union = HashSet::new();
                        for l in &in_folder {
                            if let Some(members) = ids.get(&l.id) {
                                union.extend(members.iter().copied());
                            }
                        }
                        union.len()
                    }
                    None => in_folder.iter().map(|l| selected_of(l.id).0).sum(),
                };
                v::LocationFolder { id: f.id, name: f.name.clone(), parent: f.parent, open: f.open, count, all_selected: count > 0 && all_selected }
            })
            .collect();
        self.view = Arc::new(v::Locations {
            library: key.0,
            revision: key.1,
            rows,
            folders,
            incomplete: s.map.locations.is_incomplete(),
            writable: s.locations_writable().is_ok(),
        });
        self.key = Some(key);
        self.counts = Some(counts);
        self.view.clone()
    }
}

pub fn check(s: &Session, r: &v::LocationRequest) -> Result<(), String> {
    use v::LocationAction as A;
    if r.library != s.library_generation() {
        return Err("The saved locations belong to another library".into());
    }
    if matches!(r.action, A::ConfirmList) {
        return Ok(());
    }
    if !matches!(r.action, A::New | A::NewFolder(_)) && r.revision != s.map.locations.revision() {
        return Err("The saved locations changed before the operation".into());
    }
    if matches!(r.action, A::New | A::NewFolder(_)) {
        return Ok(());
    }
    let needs_folder = matches!(r.action, A::FolderOpen(_) | A::FolderSelect(_) | A::FolderRename(_) | A::FolderRemove | A::MoveFolder(_));
    if needs_folder {
        if s.map.locations.folder(r.id).is_none() {
            return Err("The location folder is unavailable".into());
        }
    } else if s.map.locations.get(r.id).is_none() {
        return Err("The saved location is unavailable".into());
    }
    Ok(())
}

pub enum Outcome {
    New,
    NewFolder(Option<u64>),
    View { lat: f64, lon: f64, radius: f64 },
    Command(&'static str, Value),
    Radius(String),
    DropPhotos,
}

fn selection_command(s: &mut Session, command: &str, id: u64, on: bool) -> Result<Outcome, String> {
    let result = s.execute(command, &json!({"id": id, "inView": true})).map_err(|e| e.to_string())?;
    let inside: Vec<u64> = result["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
    if on {
        Ok(Outcome::Command("library.select", json!({"ids": inside, "mode": "add"})))
    } else {
        let inside: HashSet<_> = inside.into_iter().collect();
        let rest: Vec<_> = s.selection.ids.iter().map(|p| p.0).filter(|p| !inside.contains(p)).collect();
        let active = s.selection.active.map(|a| a.0).filter(|a| rest.contains(a));
        let mut q = json!({"ids": rest});
        if let Some(a) = active {
            q["active"] = json!(a);
        }
        Ok(Outcome::Command("library.select", q))
    }
}

pub fn operation(s: &mut Session, r: &v::LocationRequest) -> Result<Outcome, String> {
    check(s, r)?;
    use v::LocationAction as A;
    Ok(match &r.action {
        A::New => Outcome::New,
        A::NewFolder(parent) => Outcome::NewFolder(*parent),
        A::GoTo => {
            let l = s.map.locations.get(r.id).ok_or("Saved location is unavailable")?;
            Outcome::View { lat: l.lat, lon: l.lon, radius: l.radius }
        }
        A::Rename(name) => Outcome::Command("map.location.update", json!({"id":r.id,"name":name})),
        A::Private(on) => Outcome::Command("map.location.update", json!({"id":r.id,"private":on})),
        A::Remove => Outcome::Command("map.location.remove", json!({"id":r.id})),
        A::Select(on) => selection_command(s, "map.location.photos", r.id, *on)?,
        A::FolderOpen(open) => Outcome::Command("map.folder.update", json!({"id":r.id,"open":open})),
        A::FolderRename(name) => Outcome::Command("map.folder.update", json!({"id":r.id,"name":name})),
        A::FolderRemove => Outcome::Command("map.folder.remove", json!({"id":r.id})),
        A::FolderSelect(on) => selection_command(s, "map.folder.photos", r.id, *on)?,
        A::MoveLocation(to) => Outcome::Command("map.location.update", json!({"id":r.id,"folder":to})),
        A::MoveFolder(to) => Outcome::Command("map.folder.update", json!({"id":r.id,"parent":to})),
        A::SetRadius(text) => Outcome::Radius(text.clone()),
        A::DropPhotos => Outcome::DropPhotos,
        A::ConfirmList => Outcome::Command("map.locations.confirm", json!({})),
    })
}
