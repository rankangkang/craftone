use lightcraft_engine::Session;
use lightcraft_workspace_api::map as v;
use serde_json::{Value, json};
use std::sync::Arc;
#[derive(Default)]
pub struct Cache {
    key: Option<(u64, u64)>,
    counts: Option<Arc<[(u64, usize, bool)]>>,
    view: Arc<v::Locations>,
}
impl Cache {
    pub fn changed_library(&self, s: &Session) -> bool {
        self.key.is_some_and(|(library, _)| library != s.library_generation())
    }
    pub fn view(&mut self, s: &Session, counts: Arc<[(u64, usize, bool)]>) -> Arc<v::Locations> {
        let key = (s.library_generation(), s.map.locations.revision());
        if self.key == Some(key) && self.counts.as_ref().is_some_and(|old| Arc::ptr_eq(old, &counts)) {
            return self.view.clone();
        }
        self.view = Arc::new(v::Locations {
            library: key.0,
            revision: key.1,
            rows: s
                .map
                .locations
                .list()
                .iter()
                .zip(counts.iter())
                .map(|(l, &(id, count, selected))| {
                    debug_assert_eq!(l.id, id);
                    v::Location { id, name: l.name.clone(), private: l.private, count, selected }
                })
                .collect(),
        });
        self.key = Some(key);
        self.counts = Some(counts);
        self.view.clone()
    }
}
pub fn check(s: &Session, r: &v::LocationRequest) -> Result<(), String> {
    if r.library != s.library_generation()
        || r.revision != s.map.locations.revision()
        || (!matches!(r.action, v::LocationAction::New) && s.map.locations.get(r.id).is_none())
    {
        return Err("The saved locations changed before the operation".into());
    }
    Ok(())
}
pub enum Outcome {
    New,
    View { lat: f64, lon: f64, radius: f64 },
    Command(&'static str, Value),
}
pub fn operation(s: &mut Session, r: &v::LocationRequest) -> Result<Outcome, String> {
    check(s, r)?;
    use v::LocationAction as A;
    Ok(match &r.action {
        A::New => Outcome::New,
        A::GoTo => {
            let l = s.map.locations.get(r.id).ok_or("Saved location is unavailable")?;
            Outcome::View { lat: l.lat, lon: l.lon, radius: l.radius }
        }
        A::Rename(name) => Outcome::Command("map.location.update", json!({"id":r.id,"name":name})),
        A::Private(on) => Outcome::Command("map.location.update", json!({"id":r.id,"private":on})),
        A::Remove => Outcome::Command("map.location.remove", json!({"id":r.id})),
        A::Select(on) => {
            let result = s.execute("map.location.photos", &json!({"id":r.id,"inView":true})).map_err(|e| e.to_string())?;
            let inside: Vec<u64> = result["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
            if *on {
                Outcome::Command("library.select", json!({"ids":inside,"mode":"add"}))
            } else {
                let inside: std::collections::HashSet<_> = inside.into_iter().collect();
                let rest: Vec<_> = s.selection.ids.iter().map(|p| p.0).filter(|p| !inside.contains(p)).collect();
                let active = s.selection.active.map(|a| a.0).filter(|a| rest.contains(a));
                let mut q = json!({"ids":rest});
                if let Some(a) = active {
                    q["active"] = json!(a);
                }
                Outcome::Command("library.select", q)
            }
        }
    })
}
