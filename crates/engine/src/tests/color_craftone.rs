use serde_json::json;

use crate::Session;

fn demo() -> Session {
    Session::with_demo()
}

fn active_dev(s: &Session) -> lightcraft_develop::DevelopSettings {
    (*s.develop_of(s.active().unwrap()).unwrap()).clone()
}

fn edge_photo(colour: [f32; 3], wide: bool) -> (Session, std::sync::Arc<lightcraft_raster::Rgb32f>) {
    let mut s = demo();
    let id = s.active().unwrap();
    let img = std::sync::Arc::new(lightcraft_raster::Rgb32f::from_fn(2001, 61, |x, _| {
        if x == 1000 || (wide && x < 1000) {
            colour
        } else if x < 1000 {
            [0.02; 3]
        } else {
            [0.88; 3]
        }
    }));
    s.media.insert_with_info(id, crate::media::SourceLevel::Full, img.clone(), Default::default());
    (s, img)
}

#[test]
fn targeted_fringe_pick_reduces_the_selected_colour_and_drag_is_one_edit() {
    let chroma = |p| {
        let [_, a, b] = lightcraft_color::perceptual::oklab_from_2020(p);
        a.hypot(b)
    };
    for (rgb, key, other) in
        [([0.34, 0.03, 0.54], "optics.defringePurple", "optics.defringeGreen"), ([0.03, 0.42, 0.08], "optics.defringeGreen", "optics.defringePurple")]
    {
        let (mut s, img) = edge_photo(rgb, false);
        let before = active_dev(&s);
        let mut p = json!({"target":"defringe","x":0.5,"y":0.5});
        s.begin_interaction("Sample Fringe").unwrap();
        let result = s.execute("develop.targeted", &p).unwrap();
        let amount = result[key].as_f64().unwrap();
        assert!(amount > 0.0 && result.get(other).is_none());
        let mut after = (*img).clone();
        lightcraft_pipeline::optics::defringe(&mut after, &active_dev(&s), img.width as f64 / 4000.);
        assert!(chroma(after.data[1000]) < chroma(rgb));
        p["delta"] = json!(1);
        s.execute("develop.targeted", &p).unwrap();
        let last = s.execute("develop.targeted", &p).unwrap();
        assert_eq!(last[key], amount + 2.0);
        s.end_interaction().unwrap();
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(active_dev(&s), before);
    }
}

#[test]
fn targeted_rejects_broad_green_neutral_and_unsupported_edges_without_editing() {
    for (rgb, wide) in [([0.03, 0.42, 0.08], true), ([0.35; 3], false), ([0.72, 0.03, 0.01], false)] {
        let (mut s, _) = edge_photo(rgb, wide);
        let before = active_dev(&s);
        let commits = s.commits();
        assert!(s.execute("develop.targeted", &json!({"target":"defringe","x":0.5,"y":0.5})).is_err());
        assert_eq!(s.commits(), commits);
        assert_eq!(active_dev(&s), before);
    }
}

#[test]
fn targeted_read_cannot_overwrite_a_newer_edit_or_another_photo() {
    use crate::cmd::color::TargetJob;
    let (mut s, _) = edge_photo([0.34, 0.03, 0.54], false);
    let p = json!({"target":"sat","x":0.5,"y":0.5});
    s.begin_interaction("Pick").unwrap();
    let read = TargetJob::prepare(&mut s, &p).unwrap().read().unwrap();
    s.execute("develop.set", &json!({"control":"light.exposure","value":0.75})).unwrap();
    assert!(read.lock(&mut s).is_err());
    let read = TargetJob::prepare(&mut s, &p).unwrap().read().unwrap();
    s.end_interaction().unwrap();
    s.execute("library.next", &json!({})).unwrap();
    s.begin_interaction("Pick").unwrap();
    assert!(read.lock(&mut s).is_err());
}

#[test]
fn auto_skips_black_frames_and_repeating_an_estimate_preserves_history() {
    use crate::media::SourceLevel;
    let mut s = crate::Session::with_demo();
    let id = s.active().unwrap();
    s.media.insert(id, SourceLevel::Thumb, std::sync::Arc::new(lightcraft_raster::Rgb32f::new(64, 48)));
    let before = s.develop_of(id).unwrap();
    let count = s.commits();
    assert!(s.execute("develop.auto", &serde_json::json!({"ids":[id]})).is_err());
    assert_eq!(s.commits(), count);
    let other = s.catalog.photos().find(|p| p.id != id).unwrap().id;
    let p = serde_json::json!({"ids":[id,other]});
    let r = s.execute("develop.auto", &p).unwrap();
    assert_eq!(r["skipped"][0]["photo"], serde_json::json!(id));
    assert_eq!(r["skipped"][0]["reason"], "noLight");
    assert_eq!(r["changed"], 1);
    let applied = s.develop_of(other).unwrap();
    assert_eq!(s.execute("develop.auto", &p).unwrap()["changed"], 0);
    assert_eq!(s.commits(), count + 1);
    assert_eq!(s.develop_of(id).unwrap(), before);
    assert_eq!(s.develop_of(other).unwrap(), applied);
}

#[test]
fn tight_crop_auto_and_white_balance_ignore_a_misleading_thumbnail() {
    use crate::media::SourceLevel;
    use lightcraft_raster::Rgb32f;
    use std::sync::Arc;
    let mut s = crate::Session::with_demo();
    let id = s.active().unwrap();
    let mut d = (*s.develop_of(id).unwrap()).clone();
    d.crop.geometry.rect = lightcraft_geom::Rect::new(0.48, 0.48, 0.52, 0.52);
    s.set_develop(id, d, "Crop").unwrap();
    let thumb = Arc::new(Rgb32f::filled(128, 96, [0.8, 0.03, 0.02]));
    let full =
        Arc::new(Rgb32f::from_fn(1024, 768, |x, y| if x.abs_diff(512) < 24 && y.abs_diff(384) < 20 { [0.1, 0.09, 0.08] } else { [0.8, 0.03, 0.02] }));
    s.media.insert(id, SourceLevel::Thumb, thumb);
    s.media.insert(id, SourceLevel::Full, full.clone());
    let d = s.develop_of(id).unwrap();
    let info = s.source_info(id);
    let expected = lightcraft_pipeline::auto::estimate_tone(&full, &info, &d).unwrap();
    let r = s.execute("develop.auto", &serde_json::json!({})).unwrap();
    assert_eq!(r["exposure"], expected.exposure);
    assert!(expected.exposure > 0.);
    s.execute("develop.wb", &serde_json::json!({"mode":"auto"})).unwrap();
    assert_eq!(s.develop_of(id).unwrap().wb.mode, lightcraft_develop::WbMode::Auto);
}

#[test]
fn highlight_review_reports_coverage_and_never_edits_the_recipe() {
    use crate::media::SourceLevel;
    let mut s = crate::Session::with_demo();
    let id = s.active().unwrap();
    let scene = lightcraft_raster::Rgb32f::from_fn(128, 64, |x, _| [if x < 96 { 0.05 } else { 0.95 }; 3]);
    s.media.insert(id, SourceLevel::Thumb, std::sync::Arc::new(scene));
    let before = s.develop_of(id).unwrap();
    let count = s.commits();
    let read = crate::cmd::HighlightJob::prepare(&mut s).unwrap().read().unwrap();
    let p = s.execute("mask.previewHighlights", &serde_json::json!({})).unwrap();
    let fraction = p["coverage"].as_f64().unwrap();
    assert!(fraction > 0.20 && fraction < 0.30);
    let relaxed = s.execute("mask.previewHighlights", &serde_json::json!({"lo":0.3})).unwrap();
    assert!(relaxed["coverage"].as_f64().unwrap() > fraction);
    assert!(s.execute("mask.previewHighlights", &serde_json::json!({"loFeather":-1})).is_err());
    assert!(read.current(&s));
    assert_eq!(s.commits(), count);
    assert_eq!(s.develop_of(id).unwrap(), before);
    s.execute("mask.add", &serde_json::json!({"kind":"highlights"})).unwrap();
    let d = s.develop_of(id).unwrap();
    assert_eq!(p["shape"], serde_json::json!(d.masks[0].components[0].shape));
    assert!(!read.current(&s));
    s.execute("edit.undo", &serde_json::json!({})).unwrap();
    assert_eq!(s.develop_of(id).unwrap(), before);
}
