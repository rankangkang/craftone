//! Lens Blur snapshots and registered-command adaptation against a real synthetic session.
use std::sync::Arc;

use lightcraft_engine::{Session, catalog::PhotoId};
use lightcraft_workspace_api::{
    PhotoRef,
    lens_blur::{Action, BrushField, FocusShape, Tool, Waiting},
};
use lightcraft_workspace_runtime::lens_blur::{self as runtime, BrushState, Cache};
use serde_json::json;

fn brush() -> BrushState {
    BrushState { amount: 80.0, size: 0.04, feather: 25.0, flow: 70.0, auto_mask: true }
}

fn check_cached_snapshot(s: &mut Session, photo: PhotoRef) {
    let mut cache = Cache::default();
    let first = cache.read(s, photo, brush(), Some(Tool::FocusBrush)).expect("demo photo has lens blur controls");
    assert_eq!(first.photo, photo);
    assert!(!first.enabled);
    assert_eq!(first.amount.parameter.id, "lensBlur.amount");
    assert_eq!(first.amount.parameter.value, 0.0);
    assert!(!first.amount.parameter.enabled);
    assert_eq!(first.shape, FocusShape::Auto);
    assert!(first.centered);
    assert_eq!(first.tool, Some(Tool::FocusBrush));
    assert_eq!(first.brush.amount.parameter.value, 80.0);
    assert_eq!(first.brush.size.parameter.value, 16.0);
    assert_eq!(first.brush.feather.parameter.value, 25.0);
    assert_eq!(first.brush.flow.parameter.value, 70.0);
    assert!(first.brush.auto_mask);
    assert!(!first.brush.size.parameter.enabled, "brush rows follow the blur switch");
    assert!(Arc::ptr_eq(&first, &cache.read(s, photo, brush(), Some(Tool::FocusBrush)).unwrap()));
    let tool_off = cache.read(s, photo, brush(), None).unwrap();
    assert!(!Arc::ptr_eq(&first, &tool_off));
    assert_eq!(tool_off.tool, None);

    s.execute(
        "develop.merge",
        &json!({"settings": {
            "masks": [
                {"id": 17, "name": "AI subject", "components": [{"shape": {"kind": "object", "hint": []}}]},
                {"id": 93, "name": "Same name"}
            ],
            "lens_blur": {"enabled": true, "amount": 35.0, "boost": 20.0, "transition": 75.0, "focus_mask": 17}
        }, "label": "Test"}),
    )
    .unwrap();
    let selected = cache.read(s, photo, brush(), None).unwrap();
    assert!(!Arc::ptr_eq(&tool_off, &selected));
    assert!(selected.enabled);
    assert_eq!(selected.amount.parameter.value, 35.0);
    assert!(selected.amount.parameter.enabled);
    assert_eq!(selected.boost.parameter.value, 20.0);
    assert_eq!(selected.transition.parameter.value, 75.0);
    assert!(selected.brush.amount.parameter.enabled);
    assert_eq!(selected.focus_mask, Some(17));
    assert!(selected.has_mask);
    assert_eq!(selected.masks.len(), 2);
    assert_eq!(selected.masks[0].id, 17);
    assert_eq!(selected.waiting, Waiting::NotSelected);
}

#[test]
fn cache_reads_photo_scoped_snapshot_and_reuses_arcs() {
    let mut s = Session::with_demo();
    let active = s.active().unwrap();
    let photo = PhotoRef { library: s.library_generation(), id: active.0 };
    check_cached_snapshot(&mut s, photo);
    s.execute("develop.merge", &json!({"settings": {"lens_blur": {"focus_mask": 999}}})).unwrap();
    let missing = runtime::read(&s, photo, brush(), None).unwrap();
    assert_eq!(missing.focus_mask, Some(999));
    assert!(!missing.has_mask, "a stale mask id does not count as a mask");
    assert_eq!(missing.waiting, Waiting::None);

    let mut cache = Cache::default();
    assert!(cache.read(&s, PhotoRef { id: active.0 + 999_999, ..photo }, brush(), None).is_none());
    assert!(cache.read(&Session::new(), photo, brush(), None).is_none());
}

fn apply(s: &mut Session, action: &Action) -> bool {
    match runtime::command(s, action).unwrap() {
        Some((cmd, params)) => {
            s.execute(cmd, &params).unwrap();
            true
        }
        None => false,
    }
}

fn check_enable_amount(s: &mut Session, active: PhotoId, photo: PhotoRef) {
    s.execute("develop.merge", &json!({"settings": {"lens_blur": {"enabled": false, "amount": 0.0}}})).unwrap();
    assert!(apply(s, &Action::SetEnabled { photo, enabled: true }));
    let settings = s.develop_of(active).unwrap();
    assert!(settings.lens_blur.enabled);
    assert_eq!(settings.lens_blur.amount, 50.0, "first enable gives a visible starting amount");
    assert!(!apply(s, &Action::SetEnabled { photo, enabled: true }), "same value is a no-op");
    assert!(apply(s, &Action::SetEnabled { photo, enabled: false }));
    assert_eq!(s.develop_of(active).unwrap().lens_blur.amount, 50.0);
    assert!(apply(s, &Action::SetEnabled { photo, enabled: true }));
    assert_eq!(s.develop_of(active).unwrap().lens_blur.amount, 50.0, "re-enabling preserves amount");
    s.execute("develop.merge", &json!({"settings": {"lens_blur": {"amount": 37.0}}})).unwrap();
    assert!(apply(s, &Action::SetEnabled { photo, enabled: false }));
    assert!(apply(s, &Action::SetEnabled { photo, enabled: true }));
    assert_eq!(s.develop_of(active).unwrap().lens_blur.amount, 37.0);
}

fn check_shape_and_focus(s: &mut Session, active: PhotoId, photo: PhotoRef) {
    assert!(apply(s, &Action::SetShape { photo, shape: FocusShape::Wide }));
    let settings = s.develop_of(active).unwrap();
    assert_eq!(runtime::shape_of(settings.lens_blur.shape), FocusShape::Wide);
    assert!(settings.lens_blur.area.is_none());
    assert!(!apply(s, &Action::SetShape { photo, shape: FocusShape::Wide }));
    s.execute("develop.merge", &json!({"settings": {"lens_blur": {"area": {"center": {"x": 0.4, "y": 0.5}, "rx": 0.2, "ry": 0.3}}}})).unwrap();
    assert!(!runtime::read(s, photo, brush(), None).unwrap().centered);
    assert!(apply(s, &Action::SetShape { photo, shape: FocusShape::Wide }), "same preset recenters a moved shape");
    assert!(s.develop_of(active).unwrap().lens_blur.area.is_none());

    s.execute("develop.merge", &json!({"settings": {"masks": [{"id": 17, "name": "One"}, {"id": 93, "name": "Two"}]}})).unwrap();
    assert!(runtime::command(s, &Action::SelectFocus { photo, mask: Some(999) }).is_err());
    let (cmd, params) = runtime::command(s, &Action::SelectFocus { photo, mask: Some(17) }).unwrap().unwrap();
    assert_eq!(cmd, "develop.merge");
    assert_eq!(params, json!({"settings": {"lens_blur": {"focus_mask": 17}}, "label": "Lens Blur Focus"}));
    s.execute(cmd, &params).unwrap();
    assert_eq!(s.develop_of(active).unwrap().lens_blur.focus_mask, Some(17));
    assert!(!apply(s, &Action::SelectFocus { photo, mask: Some(17) }));
    let (cmd, params) = runtime::command(s, &Action::SelectFocus { photo, mask: None }).unwrap().unwrap();
    assert_eq!(params, json!({"settings": {"lens_blur": {"focus_mask": null, "shape": "auto"}}, "label": "Lens Blur Focus"}));
    s.execute(cmd, &params).unwrap();
    assert_eq!(s.develop_of(active).unwrap().lens_blur.focus_mask, None);
    assert!(!apply(s, &Action::SelectFocus { photo, mask: None }));
    assert!(apply(s, &Action::SetShape { photo, shape: FocusShape::Wide }));
    assert!(apply(s, &Action::SelectFocus { photo, mask: None }), "picking Subject restores the automatic shape");
    assert_eq!(runtime::shape_of(s.develop_of(active).unwrap().lens_blur.shape), FocusShape::Auto);
}

fn check_brush_and_targets(s: &mut Session, active: PhotoId, photo: PhotoRef) {
    assert_eq!(runtime::command(s, &Action::FindSubject { photo }).unwrap(), Some(("lensBlur.findSubject", json!({}))));
    assert_eq!(runtime::command(s, &Action::ResetBrush { photo }).unwrap(), None);
    s.execute("develop.merge", &json!({"settings": {"lens_blur": {"focus_strokes": [{"points": [{"x": 0.5, "y": 0.5}], "size": 0.02}]}}})).unwrap();
    let (cmd, params) = runtime::command(s, &Action::ResetBrush { photo }).unwrap().unwrap();
    assert_eq!(cmd, "lensBlur.brushReset");
    assert_eq!(params, json!({}));
    s.execute(cmd, &params).unwrap();
    assert_eq!(runtime::command(s, &Action::ResetBrush { photo }).unwrap(), None);

    for action in [
        Action::SetTool { photo, tool: None },
        Action::SetAutoMask { photo, on: true },
        Action::SetBrush { photo, field: BrushField::Amount, value: 50.0 },
    ] {
        assert_eq!(runtime::command(s, &action).unwrap_err(), "This lens blur request belongs to the host");
    }
    assert_eq!(runtime::tool_name(Tool::Shape), "lensBlurShape");
    assert_eq!(runtime::parse_tool("lensBlurFocus"), Some(Tool::FocusBrush));
    assert_eq!(runtime::parse_tool("lensBlurBlur"), Some(Tool::BlurBrush));
    assert_eq!(runtime::parse_tool("lensBlurShape"), Some(Tool::Shape));
    assert_eq!(runtime::parse_tool("other"), None);
    assert_eq!(runtime::brush_field_name(BrushField::Size), "ui.brushSize");

    let ids = s.visible_shared().1;
    let other = ids.iter().copied().find(|id| *id != active).expect("demo library has more than one photo");
    s.execute("library.select", &json!({"ids": [other]})).unwrap();
    assert!(runtime::command(s, &Action::SetEnabled { photo, enabled: false }).is_err());
    assert!(runtime::command(s, &Action::FindSubject { photo }).is_err());
    let wrong_library = PhotoRef { library: photo.library.wrapping_add(1), ..photo };
    assert!(runtime::command(s, &Action::ResetBrush { photo: wrong_library }).is_err());
}

#[test]
fn commands_preserve_first_enable_amount_and_refuse_stale_or_host_only_requests() {
    let mut s = Session::with_demo();
    let active = s.active().unwrap();
    let photo = PhotoRef { library: s.library_generation(), id: active.0 };
    check_enable_amount(&mut s, active, photo);
    check_shape_and_focus(&mut s, active, photo);
    check_brush_and_targets(&mut s, active, photo);
}
