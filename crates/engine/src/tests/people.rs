//! Synthetic source mattes and stored selections. No model or photo files required.
use crate::{Session, media::SourceLevel};
use lightcraft_develop::{DevelopSettings, MaskShape};
use lightcraft_geom::Point;
use lightcraft_pipeline::{
    SourceInfo,
    masks::{MatteKind, Mattes, SegGrid},
};
use lightcraft_raster::{Image, Rgb32f};
use serde_json::json;
use std::sync::Arc;

fn with_mattes() -> Session {
    let mut s = Session::with_demo();
    let id = s.active().unwrap();
    let mut mattes = Mattes::default();
    for center in [4usize, 16] {
        mattes.push(MatteKind::Person, Image::from_fn(20, 10, |x, _| if x.abs_diff(center) < 3 { 255 } else { 0 }));
    }
    mattes.push(MatteKind::Hair, Image::from_fn(20, 10, |_, y| if y < 3 { 255 } else { 0 }));
    let img = Arc::new(Rgb32f::filled(20, 10, [0.2; 3]));
    s.media.insert_with_info(id, SourceLevel::Thumb, img.clone(), SourceInfo::default());
    s.media.insert_with_info(id, SourceLevel::Preview, img, SourceInfo { mattes: Some(Arc::new(mattes)), ..Default::default() });
    s
}

#[test]
fn whole_people_uses_only_person_mattes_and_survives_reopen_without_model() {
    let mut s = with_mattes();
    let id = s.active().unwrap();
    s.execute("mask.add", &json!({"kind":"people"})).unwrap();
    s.media.clear_sources();
    let d = DevelopSettings::from_json(&s.develop_of(id).unwrap().to_json()).unwrap();
    let MaskShape::People { seg: Some(seg), .. } = &d.masks[0].components[0].shape else { panic!("missing stored people") };
    let grid = SegGrid::new(seg).unwrap();
    for x in [0.2, 0.8] {
        assert!(grid.logit(Point::new(x, 0.5)) > 0.);
    }
    assert!(grid.logit(Point::new(0.5, 0.1)) < 0.);
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(s.develop_of(id).unwrap().masks.is_empty());
}

#[test]
fn missing_people_data_never_creates_a_saliency_mask() {
    let mut s = Session::with_demo();
    s.segmenter.dir = None;
    for p in [json!({"kind":"people"}), json!({"kind":"people","seg":{"side":2,"data":"bad"}})] {
        assert!(s.execute("mask.add", &p).is_err());
        assert!(s.develop_of(s.active().unwrap()).unwrap().masks.is_empty());
    }
}
