//! Coordinates, saved-location membership, projection and selection change
//! independently. The hit test and the paint pass borrow one cluster list.
use crate::photos::Index;
use lightcraft_engine::catalog as lightcraft_catalog;
use lightcraft_engine::{
    Session,
    catalog::rules::GpsArea,
    map::{CLUSTER_CELL, Cluster, LocationFilter, MapPoint, Viewport},
};
use lightcraft_workspace_api::map as v;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
pub struct Points {
    generation: u64,
    stamp: Option<(u64, u64)>,
    pub points: Vec<MapPoint>,
    pub without: usize,
    pub inside: Option<(u64, HashMap<u64, Vec<u64>>)>,
    projected: Option<(Viewport, Arc<[Cluster]>)>,
    counts: Option<(u64, Arc<[usize]>)>,
    locations: Option<(u64, Arc<[(u64, usize, bool)]>)>,
}
impl Points {
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn refresh(&mut self, s: &mut Session) {
        let (generation, list) = s.visible_base_shared();
        let stamp = (s.library_generation(), generation);
        if self.stamp == Some(stamp) {
            return;
        }
        let points: Vec<_> = list
            .iter()
            .filter_map(|id| {
                let pos = lightcraft_engine::map::from_gps(s.catalog.photo(*id)?.meta.gps)?;
                Some(MapPoint::new(id.0, pos))
            })
            .collect();
        self.without = list.len() - points.len();
        if self.stamp.is_none_or(|(lib, _)| lib != stamp.0) || self.points != points {
            self.generation = self.generation.wrapping_add(1);
            self.points = points;
            self.inside = None;
            self.locations = None;
            self.projected = None;
            self.counts = None;
        }
        self.stamp = Some(stamp);
    }
    pub fn project(&mut self, vp: &Viewport, show: bool) -> Arc<[Cluster]> {
        if !show {
            return Arc::default();
        }
        if let Some((key, clusters)) = &self.projected
            && key == vp
        {
            return clusters.clone();
        }
        let clusters: Arc<[Cluster]> = lightcraft_engine::map::cluster::cluster(&self.points, vp, CLUSTER_CELL).into();
        self.projected = Some((*vp, clusters.clone()));
        self.counts = None;
        clusters
    }
    pub fn selected(&mut self, s: &Session, index: &mut Index, epoch: u64, clusters: &Arc<[Cluster]>) -> Arc<[usize]> {
        if clusters.is_empty() {
            return Arc::default();
        }
        let current = self.projected.as_ref().is_some_and(|(_, list)| Arc::ptr_eq(list, clusters));
        if current
            && let Some((seen, counts)) = &self.counts
            && *seen == epoch
        {
            return counts.clone();
        }
        let counts: Arc<[usize]> = clusters.iter().map(|c| index.count_selected(s, epoch, &c.ids)).collect();
        if current {
            self.counts = Some((epoch, counts.clone()));
        }
        counts
    }
    pub fn saved(&mut self, s: &Session, index: &mut Index, epoch: u64) -> Arc<[(u64, usize, bool)]> {
        let locations = &s.map.locations;
        let revision = locations.revision();
        if self.inside.as_ref().is_none_or(|(r, _)| *r != revision) {
            let points = lightcraft_engine::locations::PositionIndex::new(self.points.iter().map(|p| (p.id, Some((p.pos.lat, p.pos.lon)))));
            let inside = locations.list().iter().map(|l| (l.id, points.inside(&l.circle()))).collect();
            self.inside = Some((revision, inside));
            self.locations = None;
        }
        if let Some((seen, rows)) = &self.locations
            && *seen == epoch
        {
            return rows.clone();
        }
        let rows: Arc<[_]> = locations
            .list()
            .iter()
            .map(|l| {
                let members = self.inside.as_ref().and_then(|(_, groups)| groups.get(&l.id)).map_or(&[][..], Vec::as_slice);
                (l.id, members.len(), !members.is_empty() && index.count_selected(s, epoch, members) == members.len())
            })
            .collect();
        self.locations = Some((epoch, rows.clone()));
        rows
    }
}

pub fn api_filter(filter: LocationFilter) -> v::Filter {
    match filter {
        LocationFilter::VisibleOnMap => v::Filter::Visible,
        LocationFilter::Tagged => v::Filter::Tagged,
        LocationFilter::Untagged => v::Filter::Untagged,
        LocationFilter::None => v::Filter::None,
    }
}

fn location_rules(filter: LocationFilter, applied_area: Option<GpsArea>) -> Option<lightcraft_catalog::RuleSet> {
    let rule = |field: &str, op: &str, value: Value| lightcraft_catalog::RuleSet {
        mode: lightcraft_catalog::Match::All,
        rules: vec![lightcraft_catalog::Rule::Field { field: field.into(), op: op.into(), value }],
    };
    match filter {
        LocationFilter::None => None,
        LocationFilter::Tagged => Some(rule("hasGps", "is", json!(true))),
        LocationFilter::Untagged => Some(rule("hasGps", "is", json!(false))),
        LocationFilter::VisibleOnMap => applied_area.map(|a| rule("gpsArea", "inside", a.to_value())),
    }
}

pub fn narrow(s: &mut Session, filter: LocationFilter, area: Option<GpsArea>) {
    let want = location_rules(filter, area);
    if s.narrow != want {
        s.narrow = want;
    }
}
