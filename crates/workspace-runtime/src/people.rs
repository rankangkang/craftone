//! The registered face queries run at cache misses, never per tile.
use lightcraft_engine::{
    RenderJob, Session,
    catalog::{Filter, PhotoId},
};
use lightcraft_workspace_api::people::{Bounds, Face, NameFaces, Person, PersonPage, Unnamed, UnnamedFace};
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Default)]
pub struct Directory {
    cached: Option<(u64, u64, Filter, Arc<[Person]>)>,
}
impl Directory {
    /// A person filter highlights a row. It does not change which people
    /// have photos in the other filters.
    pub fn rows(&mut self, s: &Session) -> Arc<[Person]> {
        let key = Filter { person: None, ..s.filter.clone() };
        let library = s.library_generation();
        if let Some((g, r, f, list)) = &self.cached
            && *g == library
            && *r == s.catalog.revision
            && *f == key
        {
            return list.clone();
        }
        let list: Arc<[_]> = s
            .catalog
            .people_in(&key)
            .into_iter()
            .map(|p| Person { name: p.name, count: p.count, photo: crate::photos::key(s, p.photo), face: bounds(p.face) })
            .collect();
        self.cached = Some((library, s.catalog.revision, key, list.clone()));
        list
    }
}

pub fn name_faces(s: &Session, request: NameFaces<'_>) -> Result<Value, String> {
    if s.library_generation() != request.library {
        return Err("The library changed before naming faces".into());
    }
    let faces: Vec<_> = request.regions.iter().map(|(photo, index)| json!({"photo":photo,"index":index})).collect();
    Ok(json!({"name":request.name,"faces":faces}))
}

fn region(bounds: Bounds) -> lightcraft_engine::media::FaceRect {
    let Bounds { x0, y0, x1, y1 } = bounds;
    lightcraft_engine::media::FaceRect { x0, y0, x1, y1 }
}
pub fn portrait(s: &mut Session, person: &Person, edge: usize) -> Option<RenderJob> {
    let id = crate::photos::resolve(s, person.photo).ok()?;
    let view = s.face_view(id, region(person.face));
    s.face_job(id, view, edge)
}
pub fn crop(s: &mut Session, photo: u64, bounds: Bounds, edge: usize) -> Option<RenderJob> {
    s.face_job(PhotoId(photo), region(bounds), edge)
}
pub fn bounds(rect: lightcraft_engine::media::FaceRect) -> Bounds {
    let lightcraft_engine::media::FaceRect { x0, y0, x1, y1 } = rect;
    Bounds { x0, y0, x1, y1 }
}
pub mod person {
    use super::{Bounds, Face, PersonPage, Value};
    fn face_of(v: &Value) -> Option<Face> {
        let rect = |r: &Value| Some(Bounds { x0: r["x0"].as_f64()?, y0: r["y0"].as_f64()?, x1: r["x1"].as_f64()?, y1: r["y1"].as_f64()? });
        Some(Face {
            photo: v["photo"].as_u64()?,
            index: usize::try_from(v["index"].as_u64()?).ok()?,
            // shown by the detector's box when the scan has one: every face equally close
            rect: rect(&v["view"]).or_else(|| rect(&v["rect"]))?,
            score: v["score"].as_f64().unwrap_or(0.0) as f32,
        })
    }

    /// The engine's answer as a page (anything that does not make sense is left out).
    pub fn parse(v: &Value) -> PersonPage {
        let faces = |k: &str| v[k].as_array().map(|a| a.iter().filter_map(face_of).collect()).unwrap_or_default();
        PersonPage {
            name: v["name"].as_str().unwrap_or("").to_string(),
            total: v["total"].as_u64().map_or(0, |n| usize::try_from(n).unwrap_or(0)),
            confirmed: faces("confirmed"),
            more: faces("more"),
            ready: v["ready"] == true,
            pending: v["pendingPhotos"].as_u64().map_or(0, |n| usize::try_from(n).unwrap_or(0)),
            updating: v["complete"] == false,
            matching: (
                v["matching"]["done"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(0),
                v["matching"]["total"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(0),
            ),
        }
    }
}
pub mod unnamed {
    use super::{Bounds, Unnamed, UnnamedFace, Value};
    fn rect_of(v: &Value) -> Option<Bounds> {
        Some(Bounds { x0: v["x0"].as_f64()?, y0: v["y0"].as_f64()?, x1: v["x1"].as_f64()?, y1: v["y1"].as_f64()? })
    }

    fn face_of(v: &Value) -> Option<UnnamedFace> {
        Some(UnnamedFace {
            photo: v["photo"].as_u64()?,
            index: usize::try_from(v["index"].as_u64()?).ok()?,
            view: rect_of(&v["view"]).or_else(|| rect_of(&v["rect"]))?,
            suggestion: v["suggestion"]["name"].as_str().map(str::to_string),
        })
    }

    /// The engine's answer as a list (anything that does not make sense is left out).
    pub fn parse(v: &Value) -> Unnamed {
        Unnamed {
            total: v["total"].as_u64().map_or(0, |n| usize::try_from(n).unwrap_or(0)),
            faces: v["faces"].as_array().map(|a| a.iter().filter_map(face_of).collect()).unwrap_or_default(),
            ordered: v["ordered"] == true,
            ready: v["ready"] == true,
        }
    }
}
/// The current, session-visible candidates at or above the selected score. The score, not the tile position, is the
/// boundary: a later tile with an equal score belongs to the batch too.
pub fn at_or_above(more: &[&Face], score: f32) -> Vec<(u64, usize)> {
    more.iter().filter(|f| f.score >= score).map(|f| (f.photo, f.index)).collect()
}

pub fn page(s: &mut Session, name: &str, budget_ms: Option<u32>, more_only: bool) -> PersonPage {
    let mut p = json!({"name": name, "moreOnly": more_only});
    if let Some(ms) = budget_ms {
        p["budgetMs"] = json!(ms);
    }
    person::parse(&s.execute("faces.person", &p).unwrap_or(Value::Null))
}
pub fn unknown(s: &mut Session) -> Unnamed {
    unnamed::parse(&s.execute("faces.unnamed", &json!({})).unwrap_or(Value::Null))
}
