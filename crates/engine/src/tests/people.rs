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

#[test]
fn candidates_are_scoped_and_created_together_without_reusing_a_number() {
    let mut s = with_mattes();
    let id = s.active().unwrap();
    let old = s.execute("mask.findPeople", &json!({})).unwrap();
    let found = s.execute("mask.findPeople", &json!({})).unwrap();
    let people = found["candidates"].as_array().unwrap();
    assert_eq!(people.len(), 2);
    assert!(people[0]["bounds"][2].as_f64().unwrap() < people[1]["bounds"][0].as_f64().unwrap());
    for invalid in
        [json!({"batch":old["batch"],"people":[1]}), json!({"batch":found["batch"],"people":[1,3]}), json!({"batch":found["batch"],"people":[2,2]})]
    {
        assert!(s.execute("mask.createPeople", &invalid).is_err());
    }
    assert!(s.develop_of(id).unwrap().masks.is_empty());
    let p = json!({"batch":found["batch"],"people":[2,1]});
    s.execute("mask.createPeople", &p).unwrap();
    assert!(s.execute("mask.createPeople", &p).is_err());
    let d = s.develop_of(id).unwrap();
    assert_eq!(d.masks.len(), 2);
    assert_ne!(d.masks[0].id, d.masks[1].id);
    assert_ne!(d.masks[0].components, d.masks[1].components);
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(s.develop_of(id).unwrap().masks.is_empty());
    let again = s.execute("mask.findPeople", &json!({})).unwrap();
    s.execute("mask.createPeople", &json!({"batch":again["batch"],"people":[2,1],"separate":false})).unwrap();
    let d = s.develop_of(id).unwrap();
    assert_eq!(d.masks.len(), 1);
    assert_eq!(d.masks[0].components.len(), 2);
}

#[test]
fn changed_model_input_invalidates_the_batch() {
    let mut s = with_mattes();
    let list = s.execute("mask.findPeople", &json!({})).unwrap();
    s.execute("develop.set", &json!({"control":"light.exposure","value":1.})).unwrap();
    assert!(s.execute("mask.createPeople", &json!({"batch":list["batch"],"people":[1]})).is_err());
    assert!(s.develop_of(s.active().unwrap()).unwrap().masks.is_empty());
}

#[test]
fn selected_part_is_clipped_to_one_person_and_an_empty_intersection_is_atomic() {
    let mut s = with_mattes();
    let id = s.active().unwrap();
    let list = s.execute("mask.findPeople", &json!({})).unwrap();
    let batch = &list["batch"];
    let region = lightcraft_develop::SegMask::from_logits(2, &[10., -10., 10., -10.]);
    for invalid in [json!({"batch":batch,"people":[1,2],"part":"hair","seg":region}), json!({"batch":batch,"people":[1],"part":"unknown"})] {
        assert!(s.execute("mask.createPeople", &invalid).is_err());
        assert!(s.develop_of(id).unwrap().masks.is_empty());
    }
    s.execute("mask.createPeople", &json!({"batch":batch,"people":[2],"part":"hair"})).unwrap();
    let d = s.develop_of(id).unwrap();
    let MaskShape::People { seg: Some(seg), parts, .. } = &d.masks[0].components[0].shape else { panic!("missing part") };
    assert_eq!(parts, &["hair"]);
    let g = SegGrid::new(seg).unwrap();
    assert!(g.logit(Point::new(0.8, 0.1)) > 0.);
    assert!(g.logit(Point::new(0.2, 0.1)) < 0.);
    assert!(g.logit(Point::new(0.8, 0.8)) < 0.);
    s.execute("mask.addComponent", &json!({"kind":"people","part":"hair","op":"subtract"})).unwrap();
    let after = s.develop_of(id).unwrap();
    assert_eq!(after.masks[0].components.len(), 2);
    assert_eq!(after.masks[0].components[1].op, lightcraft_develop::MaskOp::Subtract);
}
