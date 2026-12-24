//! Live values, disabled controls, typed proposals and catalog-local style targets.
use lightcraft_engine::{Session, catalog::PhotoId};
use lightcraft_workspace_api::edit::Motion;
use lightcraft_workspace_runtime::{edit, saved};
use serde_json::json;
use std::sync::Arc;
#[test]
fn a_basic_snapshot_tracks_live_values_before_commit_and_undo_without_copying_a_stable_form() {
    let mut s = Session::with_demo();
    let id = s.active().unwrap();
    let mut cache = edit::BasicCache::default();
    let before = cache.read(&s, id).unwrap();
    let stable = cache.read(&s, id).unwrap();
    assert!(Arc::ptr_eq(&before, &stable));
    let row = |m: &lightcraft_workspace_api::edit::Basic, key: &str| m.effects.iter().find(|r| r.parameter.id == key).unwrap().parameter;
    assert!(!row(&before, "grain.size").enabled);
    let undo = s.undo.len();
    s.execute("develop.beginInteraction", &json!({"label":"Grain"})).unwrap();
    s.execute("develop.set", &json!({"control":"grain.amount","value":35})).unwrap();
    let live = cache.read(&s, id).unwrap();
    assert_ne!(row(&before, "grain.amount").value, row(&live, "grain.amount").value);
    assert!(row(&live, "grain.size").enabled);
    assert_eq!(s.undo.len(), undo);
    s.execute("develop.endInteraction", &json!({})).unwrap();
    assert_eq!(s.undo.len(), undo + 1);
    s.execute("edit.undo", &json!({})).unwrap();
    let restored = cache.read(&s, id).unwrap();
    assert_eq!(row(&restored, "grain.amount"), row(&before, "grain.amount"));
    let next = Session::with_demo();
    assert!(next.catalog.photo(PhotoId(id.0)).is_some());
    assert!(edit::vignette_style(&next, before.photo, 1).is_err());
    assert!(edit::vignette_style(&s, before.photo, 1).is_ok());
}
#[test]
fn numeric_proposals_use_the_registered_steps_and_profile_menu_retains_command_defaults() {
    let mut s = Session::with_demo();
    let spec = lightcraft_engine::develop::controls::find("light.exposure").unwrap();
    assert_eq!(edit::resolve(spec, 0., Motion::Typed(1.23)), edit::resolve(spec, 0., Motion::Position(spec.position(1.23))));
    s.execute("develop.profile", &json!({"id":"lc.vivid","amount":37})).unwrap();
    let id = s.active().unwrap();
    let stamp = saved::stamp(&s, id);
    let r = lightcraft_workspace_api::saved::ProfileRequest {
        stamp,
        operation: lightcraft_workspace_api::saved::ProfileOperation::Choose("lc.neutral".into()),
    };
    let (name, p) = saved::profile_request(&s, &r).unwrap();
    assert!(p.get("amount").is_none());
    let mut direct = Session::with_demo();
    direct.execute("develop.profile", &json!({"id":"lc.vivid","amount":37})).unwrap();
    direct.execute("develop.profile", &json!({"id":"lc.neutral"})).unwrap();
    s.execute(name, &p).unwrap();
    assert_eq!(s.develop_of(id).unwrap().profile, direct.develop_of(direct.active().unwrap()).unwrap().profile);
}

#[test]
fn kelvin_parameter_positions_and_drags_follow_the_selected_scale() {
    use lightcraft_engine::develop::{KelvinScale, controls};

    let temp = controls::find("wb.temp").unwrap();
    let exposure = controls::find("light.exposure").unwrap();
    let scales = [KelvinScale::Lightroom, KelvinScale::Logarithmic, KelvinScale::Mired];
    let value = 10000.0;
    let quantize = |v: f64| temp.clamp((v / temp.step).round() * temp.step);

    let positions: Vec<_> = scales.iter().map(|&scale| edit::parameter_on(temp, value, true, scale).position).collect();
    for (&scale, &position) in scales.iter().zip(&positions) {
        assert!((position - temp.position_on(value, scale)).abs() < 1e-12);
        assert!((temp.value_at_on(position, scale) - value).abs() < 1e-6);
    }
    assert!(positions[1] < positions[0] && positions[0] < positions[2], "{positions:?}");
    assert_eq!(edit::parameter(temp, value, true), edit::parameter_on(temp, value, true, KelvinScale::Lightroom));

    let midpoints: Vec<_> = scales.iter().map(|&scale| edit::resolve_on(temp, value, Motion::Position(0.5), scale)).collect();
    for (&scale, &midpoint) in scales.iter().zip(&midpoints) {
        assert_eq!(midpoint, quantize(temp.value_at_on(0.5, scale)));
    }
    assert!(midpoints[0] > midpoints[2] && midpoints[1] > midpoints[0], "midpoints {midpoints:?}");

    for &scale in &scales {
        assert_eq!(edit::resolve_on(temp, value, Motion::Position(0.0), scale), temp.min);
        assert_eq!(edit::resolve_on(temp, value, Motion::Position(1.0), scale), temp.max);

        let dragged = edit::resolve_on(temp, value, Motion::Position(0.75), scale);
        assert_eq!(dragged, quantize(temp.value_at_on(0.75, scale)));

        let from = temp.position_on(value, scale);
        let fine = (from + 0.002).min(1.0);
        let fine_value = edit::resolve_on(temp, value, Motion::Position(fine), scale);
        assert_eq!(fine_value, quantize(temp.value_at_on(fine, scale)));
        assert!(fine_value > value, "{scale:?}: a fine drag moved {value} to {fine_value}");

        for motion in [Motion::Nudge(1.0), Motion::Typed(5612.0), Motion::Reset] {
            assert_eq!(edit::resolve_on(temp, 6500.0, motion, scale), edit::resolve(temp, 6500.0, motion));
        }

        assert_eq!(edit::parameter_on(exposure, 1.23, true, scale), edit::parameter(exposure, 1.23, true));
        let at = exposure.position(1.23);
        assert_eq!(edit::resolve_on(exposure, 0.0, Motion::Position(at), scale), edit::resolve(exposure, 0.0, Motion::Position(at)));
    }

    for scale in [KelvinScale::Logarithmic, KelvinScale::Mired] {
        assert_ne!(edit::parameter_on(temp, 6500.0, true, scale).position, edit::parameter(temp, 6500.0, true).position);
        assert_ne!(edit::resolve_on(temp, 6500.0, Motion::Position(0.25), scale), edit::resolve(temp, 6500.0, Motion::Position(0.25)));
    }
}
