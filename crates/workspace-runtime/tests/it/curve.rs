//! Display sampling and typed requests use the same live curve kernels as rendering.
use lightcraft_engine::{
    Session,
    pipeline::{PARAM_AMOUNTS, ParametricGraph},
};
use lightcraft_workspace_api::{
    curve::{Action, Channel, Point, Request},
    edit::Object,
};
use lightcraft_workspace_runtime::{curve::Cache, edit};
use serde_json::json;
use std::sync::Arc;
#[test]
fn parametric_sampling_drag_live_refresh_and_undo_share_the_rendering_model() {
    let mut s = Session::with_demo();
    let id = s.active().unwrap();
    let mut cache = Cache::default();
    let before = cache.read(&s, id, Object::Global, Channel::Parametric).unwrap();
    assert!(Arc::ptr_eq(&before, &cache.read(&s, id, Object::Global, Channel::Parametric).unwrap()));
    let original = s.develop_of(id).unwrap();
    let kernel = ParametricGraph::new(&original);
    for point in &before.line {
        assert_eq!(point.y, kernel.at(point.x));
    }
    let p = cache.probe(&before, Some(0.35)).unwrap();
    let expected = kernel.dragged_amount(p.region, p.x, p.amount, 0.08);
    let undo = s.undo.len();
    s.execute("develop.beginInteraction", &json!({"label":"Parametric Curve"})).unwrap();
    let (cmd, args) = cache
        .command(
            &s,
            &Request {
                target: before.target,
                channel: before.channel,
                action: Action::Parametric { region: p.region, x: p.x, from: p.amount, delta: 0.08 },
            },
        )
        .unwrap();
    s.execute(cmd, &args).unwrap();
    let live = cache.read(&s, id, Object::Global, before.channel).unwrap();
    assert!(!Arc::ptr_eq(&before, &live));
    assert_ne!(before.line, live.line);
    assert_eq!(s.undo.len(), undo);
    assert!(cache.probe(&before, Some(0.35)).is_none(), "a stale display cannot probe a newer kernel");
    assert_eq!(lightcraft_engine::develop::controls::get(&s.develop_of(id).unwrap(), PARAM_AMOUNTS[p.region]), Some(expected));
    s.execute("develop.endInteraction", &json!({})).unwrap();
    assert_eq!(s.undo.len(), undo + 1);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.develop_of(id).unwrap(), original);
    assert_eq!(cache.read(&s, id, Object::Global, before.channel).unwrap().line, before.line);
}
#[test]
fn mask_insert_samples_the_exact_curve_and_requests_reject_reused_targets() {
    let mut s = Session::with_demo();
    s.execute("mask.add", &json!({"kind":"radial"})).unwrap();
    let mid = s.active_mask.unwrap();
    let id = s.active().unwrap();
    s.execute("mask.adjust", &json!({"id":mid,"values":{"curves":{"luma":[[0.,0.],[0.4,0.6],[1.,1.]]}}})).unwrap();
    let mut cache = Cache::default();
    let graph = cache.read(&s, id, Object::Mask(mid), Channel::Luma).unwrap();
    let expected = cache.probe(&graph, Some(0.7)).unwrap().y;
    let request = Request { target: graph.target, channel: graph.channel, action: Action::Insert { interval: 1 } };
    let (cmd, args) = cache.command(&s, &request).unwrap();
    s.execute(cmd, &args).unwrap();
    let inserted = cache.read(&s, id, Object::Mask(mid), Channel::Luma).unwrap();
    assert_eq!(inserted.points[2], Point::new(0.7, expected));
    let original = s.develop_of(id).unwrap();
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(cache.read(&s, id, Object::Mask(mid), Channel::Luma).unwrap().points, graph.points);
    s.execute("edit.redo", &json!({})).unwrap();
    assert_eq!(s.develop_of(id).unwrap(), original);
    let next = Session::with_demo();
    assert!(cache.command(&next, &request).is_err());
    s.execute("library.next", &json!({})).unwrap();
    assert!(cache.command(&s, &request).is_err());
    s.execute("library.select", &json!({"ids":[id]})).unwrap();
    assert!(
        cache
            .command(
                &s,
                &Request {
                    target: edit::target(&s, Object::Global).unwrap(),
                    channel: Channel::Master,
                    action: Action::Points(vec![Point::new(f64::NAN, 0.)])
                }
            )
            .is_err()
    );
    assert!(cache.command(&s, &Request { action: Action::ApplyPreset("Linear".into()), ..request }).is_err());
}
