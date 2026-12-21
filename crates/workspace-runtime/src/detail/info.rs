//! Info, Loupe and Focus Point snapshots built from the active catalog photo.
use lightcraft_engine::{
    Session,
    catalog::{Flag as EngineFlag, Photo},
    develop::DevelopSettings,
};
use lightcraft_geom::Point;
use lightcraft_workspace_api::{
    Flag, PhotoRef,
    detail::{
        Bounds,
        info::{InfoFields, InfoSnapshot, InfoState, Intent as InfoIntent, exposure_parts, info_line},
    },
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

fn api_flag(flag: EngineFlag) -> Flag {
    match flag {
        EngineFlag::Pick => Flag::Pick,
        EngineFlag::Reject => Flag::Reject,
        EngineFlag::None => Flag::None,
    }
}

/// The camera's focus point in the displayed frame, as a normalized rectangle.
pub fn focus_box(photo: &Photo) -> Option<Bounds> {
    focus_box_for(photo, &photo.develop)
}

fn focus_box_for(photo: &Photo, d: &DevelopSettings) -> Option<Bounds> {
    let f = photo.meta.focus.as_ref()?;
    let frame = lightcraft_engine::pipeline::geometry::Frame::with_lens(
        photo.width.max(1) as usize,
        photo.height.max(1) as usize,
        d,
        true,
        photo.embedded_lens.as_deref(),
    );
    let [w, h] = crate::render::output_px(&frame);
    let to_out = frame.out_to_norm(w, h).inverse()?;
    let r = d.orientation.map_norm_rect(f.rect);
    let corners = [Point::new(r.x0, r.y0), Point::new(r.x1, r.y0), Point::new(r.x0, r.y1), Point::new(r.x1, r.y1)].map(|c| {
        let q = to_out.apply(c);
        (q.x / w as f64, q.y / h as f64)
    });
    let xs = corners.map(|c| c.0);
    let ys = corners.map(|c| c.1);
    let out = Bounds {
        x0: xs.iter().copied().fold(f64::INFINITY, f64::min),
        y0: ys.iter().copied().fold(f64::INFINITY, f64::min),
        x1: xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        y1: ys.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    };
    if ![out.x0, out.y0, out.x1, out.y1].iter().all(|v| v.is_finite()) {
        return None;
    }
    let (cx, cy) = ((out.x0 + out.x1) / 2.0, (out.y0 + out.y1) / 2.0);
    ((0.0..=1.0).contains(&cx) && (0.0..=1.0).contains(&cy)).then_some(out)
}

/// Build the read-only Info / Loupe snapshot for one photo.
pub fn snapshot(s: &Session, photo: PhotoRef, state: &InfoState) -> Option<InfoSnapshot> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let p = s.catalog.photo(id)?;
    let d = s.develop_of(id)?;
    Some(build(s, photo, p, &d, state))
}

/// Build a snapshot from the host's already-resolved photo and develop settings.
pub fn snapshot_for(s: &Session, photo: &Photo, d: &DevelopSettings, state: &InfoState) -> Option<InfoSnapshot> {
    let photo_ref = PhotoRef { library: s.library_generation(), id: photo.id.0 };
    crate::photos::resolve(s, photo_ref).ok()?;
    Some(build(s, photo_ref, photo, d, state))
}

fn build(s: &Session, photo: PhotoRef, p: &Photo, d: &DevelopSettings, state: &InfoState) -> InfoSnapshot {
    let m = &p.meta;
    let parts = exposure_parts(&m.shutter, m.aperture, m.iso, m.focal_mm);
    let fields = InfoFields {
        file_name: &p.file_name,
        captured: p.captured.as_deref(),
        imported: &p.imported,
        width: p.width,
        height: p.height,
        exposure_parts: &parts,
        camera: &m.camera,
        lens: &m.lens,
    };
    let info1 = state.loupe.info1.iter().filter_map(|f| info_line(*f, &fields)).collect();
    let info2 = state.loupe.info2.iter().filter_map(|f| info_line(*f, &fields)).collect();
    let filters = lightcraft_engine::filter_chips(&s.filter, &s.catalog).into_iter().map(|c| c.label).collect();
    InfoSnapshot {
        photo,
        library_generation: s.library_generation(),
        revision: s.catalog.revision,
        file_name: p.file_name.clone(),
        format: p.format.trim().to_owned(),
        camera: m.camera.clone(),
        camera_name: m.camera_name().unwrap_or_default(),
        exposure_parts: parts,
        info1,
        info2,
        rating: p.rating,
        flag: api_flag(p.flag),
        focus_box: focus_box_for(p, d),
        preview_only: p.preview_only.clone(),
        soft_proof: state.soft_proof,
        vignette: d.vignette.amount.abs() > 1e-9,
        filters,
    }
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<lightcraft_engine::catalog::PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The displayed photo has changed".into());
    }
    Ok(id)
}

/// Validate an Info-surface intent and map it to its registered command.
pub fn commands(s: &Session, intent: &InfoIntent) -> Result<Vec<Command>, String> {
    match intent {
        InfoIntent::ClearFilters { library } => {
            if *library != s.library_generation() {
                return Err("The library changed before the filters could be cleared".into());
            }
            Ok(vec![("library.clearFilter", json!({}))])
        }
        InfoIntent::OpenCameraInfo { photo } => {
            active_photo(s, *photo)?;
            Ok(Vec::new())
        }
    }
}
