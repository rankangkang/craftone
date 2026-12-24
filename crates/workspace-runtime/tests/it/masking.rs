//! Masking parameter snapshots and registered-command adaptation on a real synthetic session.
use std::sync::Arc;

use lightcraft_engine::{Session, develop::MaskShape};
use lightcraft_workspace_api::{
    PhotoRef,
    masking::{
        AdjustmentAction, AdjustmentEdit, AdjustmentField, AiStatus, BrushAction, BrushField, BrushOwner, BrushState, ComponentAction,
        ComponentField, ComponentShape, ComponentTarget, CreateAction, CreateKind, EditEvent, EditTarget, GradientKind, GradientPlacement,
        HighlightTarget, LensBlurField, LocalField, MaskKind, MaskOp, MaskStack, OverlayAction, OverlayMode, OverlayState, RangeEdit, RangeEvent,
        StackAction,
    },
};
use lightcraft_workspace_runtime::masking::{self as runtime, Cache};
use serde_json::json;

fn photo_ref(s: &Session) -> PhotoRef {
    PhotoRef { library: s.library_generation(), id: s.active().unwrap().0 }
}

fn add_mask(s: &mut Session, kind: &str, name: &str) -> u32 {
    s.execute("mask.add", &json!({"kind": kind, "name": name})).unwrap();
    s.active_mask.unwrap()
}

fn update_shape(s: &mut Session, mask: u32, component: usize, shape: &MaskShape) {
    s.execute("mask.update", &json!({"id": mask, "component": component, "shape": shape})).unwrap();
}

fn shape(s: &Session, mask: u32, component: usize) -> MaskShape {
    let settings = s.develop_of(s.active().unwrap()).unwrap();
    settings.masks.iter().find(|m| m.id == mask).unwrap().components[component].shape.clone()
}

fn edit(photo: PhotoRef, mask: u32, target: EditTarget, control: &str, event: EditEvent, live: bool, interaction: Option<u64>) -> AdjustmentAction {
    AdjustmentAction::Edit(AdjustmentEdit { photo, mask, target, control: control.to_owned(), event, live, interaction })
}

fn range(photo: PhotoRef, mask: u32, component: usize, control: &str, event: RangeEvent, interaction: Option<u64>) -> AdjustmentAction {
    AdjustmentAction::Range(RangeEdit { photo, mask, component, control: control.to_owned(), event, interaction })
}

#[test]
fn mask_adjustment_cache_reuses_and_invalidates_per_photo_mask_and_settings() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0], ids[1]], "active": ids[0]})).unwrap();
    let mask = add_mask(&mut s, "linear", "Cache target");
    s.execute("mask.adjust", &json!({"values": {"exposure": 0.75, "contrast": 12.0}})).unwrap();
    s.execute("mask.refine", &json!({"value": 33.0})).unwrap();
    s.execute("mask.adjust", &json!({"values": {"lens_blur": 40.0, "lens_blur_outside": true}})).unwrap();
    let photo = photo_ref(&s);
    let mut cache = Cache::default();

    let first = cache.read(&s, photo, mask).unwrap();
    assert_eq!(first.header.mask_id(), Some(mask));
    assert_eq!(first.scalar(AdjustmentField::Local(LocalField::Exposure)).unwrap().value, 0.75);
    assert_eq!(first.scalar(AdjustmentField::Local(LocalField::Contrast)).unwrap().value, 12.0);
    assert_eq!(first.scalar(AdjustmentField::Amount).unwrap().value, 100.0);
    assert_eq!(first.scalar(AdjustmentField::Refine).unwrap().value, 33.0);
    assert!(first.lens_blur.enabled && first.lens_blur.outside);
    assert_eq!(first.scalar(AdjustmentField::LensBlur(LensBlurField::Amount)).unwrap().value, 40.0);
    assert!(Arc::ptr_eq(&first, &cache.read(&s, photo, mask).unwrap()), "a held photo, mask, revision and settings snapshot reuses the view");
    assert!(cache.read(&s, photo, mask + 99).is_none(), "an unknown mask has no adjustable target");
    let other = PhotoRef { id: ids[1].0, ..photo };
    assert!(cache.read(&s, other, mask).is_none(), "another photo never reuses this mask's rows");
    let foreign_library = PhotoRef { library: photo.library + 1, ..photo };
    assert!(cache.read(&s, foreign_library, mask).is_none());
    assert!(cache.read_empty(&s, foreign_library).is_none());

    s.execute("mask.adjust", &json!({"id": mask, "values": {"exposure": 1.25}})).unwrap();
    let edited = cache.read(&s, photo, mask).unwrap();
    assert!(!Arc::ptr_eq(&first, &edited), "a real mask edit produces a new snapshot");
    assert_eq!(edited.scalar(AdjustmentField::Local(LocalField::Exposure)).unwrap().value, 1.25);

    let empty = cache.read_empty(&s, photo).unwrap();
    assert!(!empty.has_mask() && empty.header.mask_id().is_none());
    assert_eq!(empty.locals.len(), LocalField::ALL.len());
    assert!(Arc::ptr_eq(&empty, &cache.read_empty(&s, photo).unwrap()));
    s.execute("mask.adjust", &json!({"id": mask, "values": {"exposure": 1.5}})).unwrap();
    let empty_after = cache.read_empty(&s, photo).unwrap();
    assert!(!Arc::ptr_eq(&empty, &empty_after), "the empty preview still invalidates with the photo's settings");
}

#[test]
fn overlay_cache_reuses_and_invalidates_per_photo_preference_and_mask() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0], ids[1]], "active": ids[0]})).unwrap();
    let mask = add_mask(&mut s, "linear", "Overlay target");
    s.execute("mask.adjust", &json!({"id": mask, "values": {"exposure": 0.75}})).unwrap();
    let photo = photo_ref(&s);
    let foreign_library = PhotoRef { library: photo.library + 1, ..photo };
    let mut cache = Cache::default();

    let state = OverlayState {
        shown: false,
        mode: OverlayMode::Color,
        color: [11, 22, 33],
        opacity: 42.0,
        pins: true,
        overlay_all: false,
        active_hidden: false,
    };
    let overlay = cache.read_overlay(&s, photo, state).unwrap();
    assert_eq!((overlay.photo, overlay.mode, overlay.color, overlay.opacity, overlay.pins), (photo, OverlayMode::Color, [11, 22, 33], 42.0, true));
    assert!(!overlay.shown && !overlay.active_shown, "a mask with settings stays hidden while the overlay preference is off");
    assert!(Arc::ptr_eq(&overlay, &cache.read_overlay(&s, photo, state).unwrap()));
    let visible = OverlayState { shown: true, ..state };
    let overlay_on = cache.read_overlay(&s, photo, visible).unwrap();
    assert!(overlay_on.active_shown);
    assert!(!Arc::ptr_eq(&overlay, &overlay_on), "a preference change invalidates the strip");
    let hidden = OverlayState { active_hidden: true, ..visible };
    assert!(!cache.read_overlay(&s, photo, hidden).unwrap().active_shown, "O-hidden masks stay hidden");
    assert!(cache.read_overlay(&s, foreign_library, state).is_none(), "another library generation cannot read the overlay");

    let fresh = add_mask(&mut s, "radial", "Fresh");
    let automatic = cache.read_overlay(&s, photo, state).unwrap();
    assert!(automatic.active_shown, "an unadjusted active mask shows automatically");
    s.execute("mask.adjust", &json!({"id": fresh, "values": {"exposure": 0.5}})).unwrap();
    let adjusted = cache.read_overlay(&s, photo, state).unwrap();
    assert!(!adjusted.active_shown && !Arc::ptr_eq(&automatic, &adjusted));
}

#[test]
fn brush_cache_converts_target_size_and_is_owner_scoped() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0], ids[1]], "active": ids[0]})).unwrap();
    let mask = add_mask(&mut s, "linear", "Brush target");
    let fresh = add_mask(&mut s, "radial", "Fresh");
    let photo = photo_ref(&s);
    let other = PhotoRef { id: ids[1].0, ..photo };
    let foreign_library = PhotoRef { library: photo.library + 1, ..photo };
    let mut cache = Cache::default();

    s.execute("mask.select", &json!({"id": mask})).unwrap();
    let owner = BrushOwner { photo, mask };
    let brush_state =
        BrushState { size: 0.1, feather: 25.0, flow: 80.0, density: 90.0, auto_mask: true, pressure: false, erase: true, workspace: true };
    let brush = cache.read_brush(&s, owner, brush_state).unwrap();
    assert!((brush.size - 40.0).abs() < 1e-4, "size converts to long-edge percent: {}", brush.size);
    assert_eq!((brush.feather, brush.flow, brush.density), (25.0, 80.0, 90.0));
    assert!(brush.auto_mask && !brush.pressure && brush.erase && brush.workspace);
    assert!(Arc::ptr_eq(&brush, &cache.read_brush(&s, owner, brush_state).unwrap()));
    let changed = BrushState { workspace: false, ..brush_state };
    assert!(!Arc::ptr_eq(&brush, &cache.read_brush(&s, owner, changed).unwrap()), "host preference changes invalidate the brush model");
    assert!(cache.read_brush(&s, BrushOwner { mask: fresh, ..owner }, brush_state).is_none(), "another mask is not this brush owner");
    assert!(cache.read_brush(&s, BrushOwner { photo: other, mask }, brush_state).is_none(), "another photo is not this brush owner");
    assert!(cache.read_brush(&s, BrushOwner { photo: foreign_library, mask }, brush_state).is_none());
}

#[test]
fn local_adjustment_edits_begin_live_commit_and_cancel_with_owned_interactions() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0], ids[1]], "active": ids[0]})).unwrap();
    let mask = add_mask(&mut s, "linear", "Edit target");
    let photo = photo_ref(&s);
    let other = PhotoRef { id: ids[1].0, ..photo };
    let foreign_library = PhotoRef { library: photo.library + 1, ..photo };
    let exposure = EditTarget::Adjustment(AdjustmentField::Local(LocalField::Exposure));
    let control = "mask-local:exposure";
    let undo = s.undo.len();

    let begin = edit(photo, mask, exposure, control, EditEvent::Begin { label: "Exposure" }, true, None);
    let command = runtime::command(&s, &begin).unwrap().unwrap();
    assert_eq!(command, ("develop.beginInteraction", json!({"label": "Exposure"})));
    s.execute(command.0, &command.1).unwrap();
    let serial = s.interaction_serial().unwrap();

    for missing in [
        edit(photo, mask, exposure, control, EditEvent::Live { value: 0.5 }, true, None),
        edit(photo, mask, exposure, control, EditEvent::Live { value: 0.5 }, true, Some(serial + 1)),
        edit(photo, mask, exposure, control, EditEvent::Commit { value: 0.5 }, true, None),
    ] {
        assert_eq!(runtime::command(&s, &missing).unwrap(), None, "an unowned live edit is a no-op: {missing:?}");
    }
    assert!(runtime::command(&s, &edit(other, mask, exposure, control, EditEvent::Live { value: 0.5 }, true, Some(serial))).is_err());
    assert!(runtime::command(&s, &edit(foreign_library, mask, exposure, control, EditEvent::Live { value: 0.5 }, true, Some(serial))).is_err());

    let live = edit(photo, mask, exposure, control, EditEvent::Live { value: 0.62 }, true, Some(serial));
    let command = runtime::command(&s, &live).unwrap().unwrap();
    assert_eq!(command, ("mask.adjust", json!({"id": mask, "values": {"exposure": 0.62}, "interaction": serial})));
    s.execute(command.0, &command.1).unwrap();
    let settings = s.develop_of(s.active().unwrap()).unwrap();
    assert_eq!(settings.masks.iter().find(|m| m.id == mask).unwrap().adjust.exposure, 0.62);
    assert_eq!(s.undo.len(), undo, "a held interaction is not an undo step yet");

    let commit = edit(photo, mask, exposure, control, EditEvent::Commit { value: 0.8 }, true, Some(serial));
    let (id, params) = runtime::command(&s, &commit).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    let end = edit(photo, mask, exposure, control, EditEvent::End, true, Some(serial));
    let command = runtime::command(&s, &end).unwrap().unwrap();
    assert_eq!(command, ("develop.endInteraction", json!({"interaction": serial})));
    s.execute(command.0, &command.1).unwrap();
    assert_eq!(s.undo.len(), undo + 1, "one held gesture commits one undo step");
    assert!(s.interaction_serial().is_none());

    let begin = edit(photo, mask, exposure, control, EditEvent::Begin { label: "Exposure" }, true, None);
    let (id, params) = runtime::command(&s, &begin).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    let serial = s.interaction_serial().unwrap();
    let live = edit(photo, mask, exposure, control, EditEvent::Live { value: 1.5 }, true, Some(serial));
    let (id, params) = runtime::command(&s, &live).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    let cancel = edit(photo, mask, exposure, control, EditEvent::Cancel, true, Some(serial));
    let command = runtime::command(&s, &cancel).unwrap().unwrap();
    assert_eq!(command, ("develop.cancelInteraction", json!({"interaction": serial})));
    s.execute(command.0, &command.1).unwrap();
    let settings = s.develop_of(s.active().unwrap()).unwrap();
    assert_eq!(settings.masks.iter().find(|m| m.id == mask).unwrap().adjust.exposure, 0.8, "Cancel restores the snapshot");
    assert_eq!(s.undo.len(), undo + 1);

    let refine =
        edit(photo, mask, EditTarget::Adjustment(AdjustmentField::Refine), "mask-local:refine", EditEvent::Commit { value: 42.0 }, false, None);
    let (id, params) = runtime::command(&s, &refine).unwrap().unwrap();
    assert_eq!((id, &params), ("mask.refine", &json!({"id": mask, "value": 42.0})));
    s.execute(id, &params).unwrap();
    assert_eq!(s.develop_of(s.active().unwrap()).unwrap().masks.iter().find(|m| m.id == mask).unwrap().refine, 42.0);

    let boost = edit(
        photo,
        mask,
        EditTarget::Adjustment(AdjustmentField::LensBlur(LensBlurField::Boost)),
        "lens_blur_boost",
        EditEvent::Commit { value: 22.0 },
        false,
        None,
    );
    let (id, params) = runtime::command(&s, &boost).unwrap().unwrap();
    assert_eq!((id, &params), ("mask.adjust", &json!({"id": mask, "values": {"lens_blur_boost": 22.0}})));
    s.execute(id, &params).unwrap();
    let settings = s.develop_of(s.active().unwrap()).unwrap();
    assert_eq!(settings.masks.iter().find(|m| m.id == mask).unwrap().adjust.lens_blur_boost, 22.0);

    let same =
        edit(photo, mask, EditTarget::Adjustment(AdjustmentField::Refine), "mask-local:refine", EditEvent::Commit { value: 42.0 }, false, None);
    assert_eq!(runtime::command(&s, &same).unwrap(), None, "a commit to the current value is a no-op");

    let other_mask = add_mask(&mut s, "linear", "Replacement");
    assert!(runtime::command(&s, &refine).is_err(), "a new active mask rejects the retired mask's edit");
    assert!(runtime::command(&s, &edit(photo, mask, exposure, control, EditEvent::Begin { label: "Exposure" }, true, None)).is_err());
    s.execute("mask.select", &json!({"id": mask})).unwrap();
    assert!(runtime::command(&s, &edit(photo, other_mask, exposure, control, EditEvent::Begin { label: "Exposure" }, true, None)).is_err());
}

#[test]
fn lens_blur_header_and_mask_actions_validate_their_owner_before_mapping() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0], ids[1]], "active": ids[0]})).unwrap();
    let mask = add_mask(&mut s, "linear", "Lens blur target");
    let photo = photo_ref(&s);
    let other = PhotoRef { id: ids[1].0, ..photo };
    let foreign_library = PhotoRef { library: photo.library + 1, ..photo };

    assert_eq!(
        runtime::command(&s, &AdjustmentAction::SetLensBlurEnabled { photo, mask, on: true }).unwrap(),
        None,
        "Lens Blur is already enabled on a new mask"
    );
    let off = runtime::command(&s, &AdjustmentAction::SetLensBlurEnabled { photo, mask, on: false }).unwrap().unwrap();
    assert_eq!(off, ("mask.adjust", json!({"id": mask, "values": {"lens_blur_off": true}})));
    s.execute(off.0, &off.1).unwrap();
    assert!(s.develop_of(s.active().unwrap()).unwrap().masks.iter().find(|m| m.id == mask).unwrap().adjust.lens_blur_off);

    let on = runtime::command(&s, &AdjustmentAction::SetLensBlurEnabled { photo, mask, on: true }).unwrap().unwrap();
    assert_eq!(
        on,
        ("mask.adjust", json!({"id": mask, "values": {"lens_blur_off": false, "lens_blur": 50.0}})),
        "switching Lens Blur on with a zero amount gives it a visible default"
    );
    s.execute(on.0, &on.1).unwrap();
    let current = s.develop_of(s.active().unwrap()).unwrap();
    assert_eq!(current.masks.iter().find(|m| m.id == mask).unwrap().adjust.lens_blur, 50.0);
    assert!(!current.masks.iter().find(|m| m.id == mask).unwrap().adjust.lens_blur_off);

    let outside = runtime::command(&s, &AdjustmentAction::SetLensBlurOutside { photo, mask, outside: true }).unwrap().unwrap();
    assert_eq!(outside, ("mask.adjust", json!({"id": mask, "values": {"lens_blur_outside": true}})));
    s.execute(outside.0, &outside.1).unwrap();
    assert!(s.develop_of(s.active().unwrap()).unwrap().masks.iter().find(|m| m.id == mask).unwrap().adjust.lens_blur_outside);
    assert_eq!(runtime::command(&s, &AdjustmentAction::SetLensBlurOutside { photo, mask, outside: true }).unwrap(), None);

    s.execute("mask.adjust", &json!({"id": mask, "values": {"lens_blur": 0.0}})).unwrap();
    let outside_default = runtime::command(&s, &AdjustmentAction::SetLensBlurOutside { photo, mask, outside: false }).unwrap().unwrap();
    assert_eq!(outside_default, ("mask.adjust", json!({"id": mask, "values": {"lens_blur_outside": false, "lens_blur": 50.0}})));
    assert_eq!(runtime::command(&s, &AdjustmentAction::ToggleLensBlurFolded { photo, mask }).unwrap(), None);

    let invert = runtime::command(&s, &AdjustmentAction::InvertMask { photo, mask }).unwrap().unwrap();
    assert_eq!(invert, ("mask.invert", json!({"id": mask})));
    s.execute(invert.0, &invert.1).unwrap();
    assert!(s.develop_of(s.active().unwrap()).unwrap().masks.iter().find(|m| m.id == mask).unwrap().invert);

    let actions_for = |photo: PhotoRef| {
        [
            AdjustmentAction::ToggleLensBlurFolded { photo, mask },
            AdjustmentAction::SetLensBlurEnabled { photo, mask, on: false },
            AdjustmentAction::SetLensBlurOutside { photo, mask, outside: true },
            AdjustmentAction::InvertMask { photo, mask },
            AdjustmentAction::DeleteMask { photo, mask },
        ]
    };
    for action in actions_for(other).into_iter().chain(actions_for(foreign_library)) {
        assert!(runtime::command(&s, &action).is_err(), "a stale owner rejects {action:?}");
    }
    assert!(runtime::command(&s, &AdjustmentAction::InvertMask { photo, mask: mask + 50 }).is_err());

    let delete = runtime::command(&s, &AdjustmentAction::DeleteMask { photo, mask }).unwrap().unwrap();
    assert_eq!(delete, ("mask.delete", json!({"id": mask})));
    s.execute(delete.0, &delete.1).unwrap();
    assert!(s.develop_of(s.active().unwrap()).unwrap().masks.iter().all(|m| m.id != mask));
    assert!(runtime::command(&s, &AdjustmentAction::DeleteMask { photo, mask }).is_err(), "a deleted mask cannot be deleted twice");
}

#[test]
fn overlay_and_brush_actions_map_to_registered_preferences_and_reject_stale_owners() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0], ids[1]], "active": ids[0]})).unwrap();
    let mask = add_mask(&mut s, "brush", "Preference target");
    let photo = photo_ref(&s);
    let other = PhotoRef { id: ids[1].0, ..photo };
    let foreign_library = PhotoRef { library: photo.library + 1, ..photo };

    let cases = [
        (OverlayAction::SetShown { photo, show: true }, Some(("view.maskOverlay", json!({"show": true})))),
        (OverlayAction::SetMode { photo, mode: OverlayMode::ColorOnBw }, Some(("view.maskOverlayMode", json!({"mode": "colorOnBw"})))),
        (OverlayAction::SetColor { photo, color: [12, 34, 56] }, Some(("view.maskOverlayColor", json!({"color": [12, 34, 56]})))),
        (OverlayAction::SetPins { photo, show: false }, Some(("view.maskPins", json!({"show": false})))),
        (OverlayAction::ToggleAll { photo }, Some(("view.maskOverlayAll", json!({})))),
        (OverlayAction::SetOpacity { photo, value: 62.0 }, None),
    ];
    for (action, expected) in cases {
        assert_eq!(action.photo(), photo);
        assert_eq!(runtime::overlay_command(&s, &action).unwrap(), expected, "{action:?}");
        let stale = match &action {
            OverlayAction::SetShown { show, .. } => OverlayAction::SetShown { photo: other, show: *show },
            OverlayAction::SetMode { mode, .. } => OverlayAction::SetMode { photo: other, mode: *mode },
            OverlayAction::SetColor { color, .. } => OverlayAction::SetColor { photo: other, color: *color },
            OverlayAction::SetPins { show, .. } => OverlayAction::SetPins { photo: other, show: *show },
            OverlayAction::SetOpacity { value, .. } => OverlayAction::SetOpacity { photo: other, value: *value },
            OverlayAction::ToggleAll { .. } => OverlayAction::ToggleAll { photo: other },
        };
        assert!(runtime::overlay_command(&s, &stale).is_err(), "another active photo rejects {action:?}");
        let foreign = match &action {
            OverlayAction::SetShown { show, .. } => OverlayAction::SetShown { photo: foreign_library, show: *show },
            OverlayAction::SetMode { mode, .. } => OverlayAction::SetMode { photo: foreign_library, mode: *mode },
            OverlayAction::SetColor { color, .. } => OverlayAction::SetColor { photo: foreign_library, color: *color },
            OverlayAction::SetPins { show, .. } => OverlayAction::SetPins { photo: foreign_library, show: *show },
            OverlayAction::SetOpacity { value, .. } => OverlayAction::SetOpacity { photo: foreign_library, value: *value },
            OverlayAction::ToggleAll { .. } => OverlayAction::ToggleAll { photo: foreign_library },
        };
        assert!(runtime::overlay_command(&s, &foreign).is_err(), "another library rejects {action:?}");
    }
    assert!(OverlayAction::SetOpacity { photo, value: 50.0 }.view_only());
    assert!(!OverlayAction::SetMode { photo, mode: OverlayMode::Color }.view_only());
    assert_eq!(OverlayMode::parse("whiteOnBlack"), Some(OverlayMode::WhiteOnBlack));
    assert_eq!(OverlayMode::parse("bogus"), None);
    assert_eq!(runtime::overlay_mode("imageOnWhite"), OverlayMode::ImageOnWhite);
    assert_eq!(runtime::overlay_mode_name(OverlayMode::ColorOnBw), "colorOnBw");

    let owner = BrushOwner { photo, mask };
    assert_eq!(
        runtime::brush_command(&s, &BrushAction::SetField { owner, field: BrushField::Size, value: 25.0 }).unwrap(),
        None,
        "brush preferences stay host-owned view state"
    );
    let brush_for = |owner: BrushOwner| {
        [
            BrushAction::SetField { owner, field: BrushField::Feather, value: 20.0 },
            BrushAction::SetAutoMask { owner, on: true },
            BrushAction::SetPressure { owner, on: false },
            BrushAction::SetMode { owner, erase: true },
        ]
    };
    for action in brush_for(owner) {
        assert_eq!(action.owner(), owner);
        assert_eq!(runtime::brush_command(&s, &action).unwrap(), None);
    }
    for action in brush_for(BrushOwner { photo: other, ..owner }).into_iter().chain(brush_for(BrushOwner { photo: foreign_library, ..owner })) {
        assert!(runtime::brush_command(&s, &action).is_err(), "a stale owner rejects {action:?}");
    }
    let other_mask = add_mask(&mut s, "brush", "New active mask");
    assert!(runtime::brush_command(&s, &BrushAction::SetAutoMask { owner, on: true }).is_err(), "a retired mask's brush is not writable");
    assert_eq!(runtime::brush_command(&s, &BrushAction::SetAutoMask { owner: BrushOwner { mask: other_mask, ..owner }, on: true }).unwrap(), None);
    assert!((runtime::brush_value(BrushField::Size, 100.0) - 0.25).abs() < 1e-6);
    assert_eq!(runtime::brush_value(BrushField::Feather, 100.0), 100.0);
    assert_eq!(runtime::brush_value(BrushField::Flow, 100.0), 100.0);
    assert_eq!(runtime::brush_value(BrushField::Density, 100.0), 100.0);
}

#[test]
fn luminance_range_commands_require_owned_interactions_and_valid_shapes() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0], ids[1]], "active": ids[0]})).unwrap();
    let mask = add_mask(&mut s, "linear", "Range target");
    let photo = photo_ref(&s);
    let other = PhotoRef { id: ids[1].0, ..photo };
    let foreign_library = PhotoRef { library: photo.library + 1, ..photo };
    let component = 0;

    update_shape(&mut s, mask, component, &MaskShape::LuminanceRange { lo: 0.2, hi: 0.8, lo_feather: 0.1, hi_feather: 0.15 });
    let model = Cache::default().read(&s, photo, mask).unwrap();
    let Some(ComponentShape::Luminance { lo, hi, lo_feather, hi_feather }) = model.components.first().map(|c| &c.shape) else {
        panic!("the luminance component is visible to the workspace API");
    };
    assert_eq!((*lo, *hi, *lo_feather, *hi_feather), (0.2, 0.8, 0.1, 0.15));
    assert_eq!(model.components[0].scalar(ComponentField::Smoothness).unwrap().value, 25.0);

    let start = range(photo, mask, component, "mask-range:0:luminance", RangeEvent::Begin { label: "Luminance Range" }, None);
    let command = runtime::command(&s, &start).unwrap().unwrap();
    assert_eq!(command, ("develop.beginInteraction", json!({"label": "Luminance Range"})));
    s.execute(command.0, &command.1).unwrap();
    let serial = s.interaction_serial().unwrap();

    assert_eq!(
        runtime::command(&s, &range(photo, mask, component, "mask-range:0:luminance", RangeEvent::SetLuminance { lo: 0.3, hi: 0.8 }, None)).unwrap(),
        None,
        "a live range change needs the interaction serial"
    );
    assert_eq!(
        runtime::command(
            &s,
            &range(photo, mask, component, "mask-range:0:luminance", RangeEvent::SetLuminance { lo: 0.3, hi: 0.8 }, Some(serial + 1))
        )
        .unwrap(),
        None
    );
    assert!(
        runtime::command(&s, &range(other, mask, component, "mask-range:0:luminance", RangeEvent::SetLuminance { lo: 0.3, hi: 0.8 }, Some(serial)))
            .is_err()
    );
    assert!(
        runtime::command(
            &s,
            &range(foreign_library, mask, component, "mask-range:0:luminance", RangeEvent::SetLuminance { lo: 0.3, hi: 0.8 }, Some(serial))
        )
        .is_err()
    );
    assert!(
        runtime::command(&s, &range(photo, mask, component, "mask-range:0:luminance", RangeEvent::SetLuminance { lo: 0.9, hi: 0.8 }, Some(serial)))
            .is_err()
    );
    assert!(
        runtime::command(&s, &range(photo, mask, component, "mask-range:0:luminance", RangeEvent::SetLuminance { lo: -0.1, hi: 0.8 }, Some(serial)))
            .is_err()
    );

    let moved = range(photo, mask, component, "mask-range:0:luminance", RangeEvent::SetLuminance { lo: 0.3, hi: 0.75 }, Some(serial));
    let (id, params) = runtime::command(&s, &moved).unwrap().unwrap();
    assert_eq!(id, "mask.update");
    assert_eq!(params["id"], json!(mask));
    assert_eq!(params["component"], json!(component));
    assert_eq!(params["interaction"], json!(serial));
    assert_eq!(params["shape"], json!({"kind": "luminanceRange", "lo": 0.3, "hi": 0.75, "lo_feather": 0.1, "hi_feather": 0.15}));
    s.execute(id, &params).unwrap();
    assert_eq!(shape(&s, mask, component), MaskShape::LuminanceRange { lo: 0.3, hi: 0.75, lo_feather: 0.1, hi_feather: 0.15 });

    let end = range(photo, mask, component, "mask-range:0:luminance", RangeEvent::End, Some(serial));
    let command = runtime::command(&s, &end).unwrap().unwrap();
    assert_eq!(command, ("develop.endInteraction", json!({"interaction": serial})));
    s.execute(command.0, &command.1).unwrap();
    assert!(s.interaction_serial().is_none());

    let smooth = edit(
        photo,
        mask,
        EditTarget::ComponentScalar { component, field: ComponentField::Smoothness },
        "smoothness",
        EditEvent::Commit { value: 80.0 },
        false,
        None,
    );
    let (id, params) = runtime::command(&s, &smooth).unwrap().unwrap();
    assert_eq!(id, "mask.update");
    s.execute(id, &params).unwrap();
    assert_eq!(shape(&s, mask, component), MaskShape::LuminanceRange { lo: 0.3, hi: 0.75, lo_feather: 0.4, hi_feather: 0.4 });
    assert!(
        runtime::command(
            &s,
            &edit(
                photo,
                mask,
                EditTarget::ComponentScalar { component, field: ComponentField::Low },
                "lo",
                EditEvent::Commit { value: 0.8 },
                false,
                None
            )
        )
        .is_err()
    );
    assert!(
        runtime::command(
            &s,
            &edit(
                photo,
                mask,
                EditTarget::ComponentScalar { component: 9, field: ComponentField::Low },
                "lo",
                EditEvent::Commit { value: 0.3 },
                false,
                None
            )
        )
        .is_err()
    );
}

#[test]
fn depth_range_commands_require_owned_interactions_and_valid_shapes() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0], ids[1]], "active": ids[0]})).unwrap();
    let mask = add_mask(&mut s, "linear", "Range target");
    let photo = photo_ref(&s);
    let component = 0;

    update_shape(&mut s, mask, component, &MaskShape::DepthRange { lo: 0.2, hi: 0.75, feather: 0.1 });
    let model = Cache::default().read(&s, photo, mask).unwrap();
    assert!(matches!(model.components[0].shape, ComponentShape::Depth { available: false, .. }));
    let depth_start = range(photo, mask, component, "mask-range:0:depth", RangeEvent::Begin { label: "Depth Range" }, None);
    let (id, params) = runtime::command(&s, &depth_start).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    let serial = s.interaction_serial().unwrap();
    let depth = range(photo, mask, component, "mask-range:0:depth", RangeEvent::SetDepth { lo: 0.25, hi: 0.7, feather: 0.15 }, Some(serial));
    let (id, params) = runtime::command(&s, &depth).unwrap().unwrap();
    assert_eq!(id, "mask.update");
    assert_eq!(params["shape"], json!({"kind": "depthRange", "lo": 0.25, "hi": 0.7, "feather": 0.15}));
    s.execute(id, &params).unwrap();
    assert_eq!(shape(&s, mask, component), MaskShape::DepthRange { lo: 0.25, hi: 0.7, feather: 0.15 });
    assert!(
        runtime::command(
            &s,
            &range(photo, mask, component, "mask-range:0:depth", RangeEvent::SetDepth { lo: 0.7, hi: 0.25, feather: 0.15 }, Some(serial))
        )
        .is_err()
    );
    let cancel = range(photo, mask, component, "mask-range:0:depth", RangeEvent::Cancel, Some(serial));
    let command = runtime::command(&s, &cancel).unwrap().unwrap();
    assert_eq!(command, ("develop.cancelInteraction", json!({"interaction": serial})));
    s.execute(command.0, &command.1).unwrap();
    assert_eq!(shape(&s, mask, component), MaskShape::DepthRange { lo: 0.2, hi: 0.75, feather: 0.1 }, "cancel restores the snapshot");
}

#[test]
fn color_range_commands_map_samples_and_map_toggles() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0], ids[1]], "active": ids[0]})).unwrap();
    let mask = add_mask(&mut s, "linear", "Range target");
    let photo = photo_ref(&s);
    let other = PhotoRef { id: ids[1].0, ..photo };
    let foreign_library = PhotoRef { library: photo.library + 1, ..photo };
    let component = 0;

    update_shape(&mut s, mask, component, &MaskShape::ColorRange { samples: vec![[0.4, 0.1, 0.2], [0.2, 0.3, 0.4]], refine: 37.0 });
    let model = Cache::default().read(&s, photo, mask).unwrap();
    let Some(ComponentShape::ColorRange { samples, sample_count, refine }) = model.components.first().map(|c| &c.shape) else {
        panic!("the color range is visible to the workspace API");
    };
    assert_eq!((samples.len(), *sample_count, *refine), (2, 2, 37.0));
    assert_eq!(runtime::command(&s, &AdjustmentAction::SetColorPicking { photo, mask, component, on: true }).unwrap(), None);
    assert!(runtime::command(&s, &AdjustmentAction::SetColorPicking { photo: other, mask, component, on: true }).is_err());
    assert!(runtime::command(&s, &AdjustmentAction::SetColorPicking { photo, mask, component: 4, on: true }).is_err());
    assert_eq!(runtime::command(&s, &AdjustmentAction::SetLuminanceMap { photo, on: true }).unwrap(), None);
    assert!(runtime::command(&s, &AdjustmentAction::SetLuminanceMap { photo: other, on: true }).is_err());
    assert_eq!(runtime::command(&s, &AdjustmentAction::SetDepthMap { photo, on: true }).unwrap(), None);
    assert!(runtime::command(&s, &AdjustmentAction::SetDepthMap { photo: foreign_library, on: true }).is_err());
    let clear = range(photo, mask, component, "colorClear:0", RangeEvent::ClearColorSamples, None);
    let (id, params) = runtime::command(&s, &clear).unwrap().unwrap();
    assert_eq!(id, "mask.update");
    s.execute(id, &params).unwrap();
    assert_eq!(shape(&s, mask, component), MaskShape::ColorRange { samples: vec![], refine: 37.0 });
    let still_clear = range(photo, mask, component, "colorClear:0", RangeEvent::ClearColorSamples, None);
    assert_eq!(runtime::command(&s, &still_clear).unwrap(), None, "clearing an empty sample list is a no-op");
    let invert = range(photo, mask, component, "invert:0", RangeEvent::Invert, None);
    let (id, params) = runtime::command(&s, &invert).unwrap().unwrap();
    assert_eq!((id, &params), ("mask.component", &json!({"id": mask, "component": component, "action": "invert"})));
    s.execute(id, &params).unwrap();
    assert!(s.develop_of(s.active().unwrap()).unwrap().masks.iter().find(|m| m.id == mask).unwrap().components[0].invert);
}

#[test]
fn object_bounds_and_radial_feather_map_and_guard_their_component() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0], ids[1]], "active": ids[0]})).unwrap();
    let mask = add_mask(&mut s, "linear", "Object target");
    let photo = photo_ref(&s);
    let other = PhotoRef { id: ids[1].0, ..photo };
    let component = 0;
    let object = MaskShape::Object { bounds: Some([0.1, 0.2, 0.6, 0.7]), hint: vec![], exclude: vec![], seg: None, detail: vec![], edge: 12.0 };
    update_shape(&mut s, mask, component, &object);
    let model = Cache::default().read(&s, photo, mask).unwrap();
    assert!(matches!(model.components[0].shape, ComponentShape::Object { bounds: Some([0.1, 0.2, 0.6, 0.7]), edge } if edge == 12.0));

    let bounds = range(photo, mask, component, "objectSelect:0", RangeEvent::SetObjectBounds { bounds: [0.2, 0.3, 0.8, 0.9] }, None);
    let command = runtime::command(&s, &bounds).unwrap().unwrap();
    assert_eq!(command, ("mask.objectBox", json!({"id": mask, "component": component, "bounds": [0.2, 0.3, 0.8, 0.9]})));
    assert!(
        runtime::command(&s, &range(photo, mask, component, "objectSelect:0", RangeEvent::SetObjectBounds { bounds: [0.8, 0.3, 0.2, 0.9] }, None))
            .is_err()
    );
    assert!(
        runtime::command(&s, &range(photo, mask, component, "objectSelect:0", RangeEvent::SetObjectBounds { bounds: [0.2, 0.3, 1.2, 0.9] }, None))
            .is_err()
    );
    assert!(runtime::command(&s, &range(other, mask, component, "objectSelect:0", RangeEvent::ClearObjectBounds, None)).is_err());
    assert!(runtime::command(&s, &range(photo, mask, 3, "objectSelect:0", RangeEvent::ClearObjectBounds, None)).is_err());

    let clear = range(photo, mask, component, "objectReset:0", RangeEvent::ClearObjectBounds, None);
    let (id, params) = runtime::command(&s, &clear).unwrap().unwrap();
    assert_eq!(id, "mask.update");
    s.execute(id, &params).unwrap();
    assert!(matches!(shape(&s, mask, component), MaskShape::Object { bounds: None, edge, .. } if edge == 12.0));
    assert_eq!(runtime::command(&s, &clear).unwrap(), None, "clearing absent bounds is a no-op");

    let edge = edit(
        photo,
        mask,
        EditTarget::ComponentScalar { component, field: ComponentField::Edge },
        "edge",
        EditEvent::Commit { value: -25.0 },
        false,
        None,
    );
    let (id, params) = runtime::command(&s, &edge).unwrap().unwrap();
    assert_eq!(id, "mask.update");
    s.execute(id, &params).unwrap();
    assert!(matches!(shape(&s, mask, component), MaskShape::Object { edge, .. } if edge == -25.0));

    let radial = add_mask(&mut s, "radial", "Radial target");
    let model = Cache::default().read(&s, photo, radial).unwrap();
    assert!(matches!(model.components[0].shape, ComponentShape::Radial { .. }));
    let radius_start =
        edit(photo, radial, EditTarget::RadialFeather { component }, "mask.feather", EditEvent::Begin { label: "Feather" }, true, None);
    let (id, params) = runtime::command(&s, &radius_start).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    let serial = s.interaction_serial().unwrap();
    let live = edit(photo, radial, EditTarget::RadialFeather { component }, "mask.feather", EditEvent::Live { value: 72.0 }, true, Some(serial));
    let (id, params) = runtime::command(&s, &live).unwrap().unwrap();
    assert_eq!(id, "mask.update");
    assert_eq!(params["interaction"], json!(serial));
    s.execute(id, &params).unwrap();
    let settings = s.develop_of(s.active().unwrap()).unwrap();
    assert!(
        matches!(settings.masks.iter().find(|m| m.id == radial).unwrap().components[0].shape, MaskShape::Radial { feather, .. } if feather == 72.0)
    );
    let end = edit(photo, radial, EditTarget::RadialFeather { component }, "mask.feather", EditEvent::End, true, Some(serial));
    let (id, params) = runtime::command(&s, &end).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert!(
        runtime::command(
            &s,
            &edit(photo, radial, EditTarget::RadialFeather { component: 7 }, "mask.feather", EditEvent::Commit { value: 50.0 }, false, None)
        )
        .is_err()
    );
    assert!(
        runtime::command(
            &s,
            &edit(other, radial, EditTarget::RadialFeather { component }, "mask.feather", EditEvent::Commit { value: 50.0 }, false, None)
        )
        .is_err()
    );
}

#[test]
fn mask_stack_snapshot_caches_rows_and_invalidates_on_selection_and_edits() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0], ids[1]], "active": ids[0]})).unwrap();
    let first = add_mask(&mut s, "linear", "First");
    let second = add_mask(&mut s, "radial", "Second");
    s.execute("mask.addComponent", &json!({"id": second, "op": "subtract", "kind": "linear", "start": [0.15, 0.25], "end": [0.85, 0.75]})).unwrap();
    s.execute("mask.component", &json!({"id": second, "component": 1, "action": "rename", "name": "Kept"})).unwrap();
    s.execute("mask.component", &json!({"id": second, "component": 1, "action": "invert"})).unwrap();
    let photo = photo_ref(&s);
    let other = PhotoRef { id: ids[1].0, ..photo };
    let foreign = PhotoRef { library: photo.library + 1, ..photo };
    let mut cache = Cache::default();

    let snapshot = cache.read_stack(&s, photo).unwrap();
    assert_stack_snapshot(&snapshot, photo, s.catalog.revision, first, second);
    assert!(Arc::ptr_eq(&snapshot, &cache.read_stack(&s, photo).unwrap()), "the same photo, selection and settings reuse the snapshot");
    assert_eq!(runtime::read_stack(&s, photo).unwrap(), *snapshot, "the uncached reader agrees with the cached model");

    s.execute("mask.select", &json!({"id": first})).unwrap();
    let selected = cache.read_stack(&s, photo).unwrap();
    assert!(!Arc::ptr_eq(&snapshot, &selected), "changing the active mask invalidates the stack");
    assert_eq!(selected.active_mask, Some(first));
    assert!(selected.mask(first).unwrap().selected && !selected.mask(second).unwrap().selected);
    assert_eq!(selected.component_target(second, 1), None);

    s.execute("mask.rename", &json!({"id": first, "name": "Renamed"})).unwrap();
    let renamed = cache.read_stack(&s, photo).unwrap();
    assert!(!Arc::ptr_eq(&selected, &renamed), "editing a mask invalidates the stack");
    assert_eq!(renamed.mask(first).unwrap().name, "Renamed");

    s.execute("library.select", &json!({"ids":[ids[1]], "active": ids[1]})).unwrap();
    let inactive = cache.read_stack(&s, photo).unwrap();
    assert!(!Arc::ptr_eq(&renamed, &inactive), "another active photo invalidates the selection fields");
    assert_eq!(inactive.active_mask, None);
    assert!(inactive.masks.iter().all(|m| !m.selected), "another active photo has no selected mask in this stack");
    assert!(cache.read_stack(&s, other).is_some(), "the active photo has its own stack snapshot");
    assert!(cache.read_stack(&s, foreign).is_none(), "another library generation never reuses a photo number");
}

fn assert_stack_snapshot(snapshot: &MaskStack, photo: PhotoRef, revision: u64, first: u32, second: u32) {
    assert_eq!(snapshot.photo, photo);
    assert_eq!(snapshot.revision, revision);
    assert_eq!(snapshot.active_mask, Some(second));
    assert_eq!(snapshot.masks.iter().map(|m| (m.id, m.selected)).collect::<Vec<_>>(), [(first, false), (second, true)]);
    let first_layer = snapshot.mask(first).unwrap();
    assert_eq!((first_layer.kind, first_layer.kind_label, first_layer.compact_label), (MaskKind::Linear, "Linear Gradient", "Linear"));
    assert_eq!(first_layer.components.len(), 1);
    assert_eq!(first_layer.components[0].index, 0);
    assert_eq!(first_layer.components[0].op, MaskOp::Add);
    let layer = snapshot.mask(second).unwrap();
    assert_eq!((layer.kind, layer.kind_label, layer.compact_label), (MaskKind::Radial, "Radial Gradient", "Radial"));
    assert_eq!(layer.components.len(), 2);
    assert_eq!(layer.components[0].mask, second);
    assert_eq!(layer.components[1].op, MaskOp::Subtract);
    assert_eq!(layer.components[1].name.as_deref(), Some("Kept"));
    assert!(layer.components[1].invert);
    assert_eq!(snapshot.selected().map(|m| m.id), Some(second));
    let target = snapshot.component_target(second, 1).unwrap();
    assert_eq!(target, ComponentTarget { library: photo.library, photo: photo.id, revision, mask: second, component: 1 });
    assert!(snapshot.component_target(first, 0).is_none(), "a non-active mask has no live component target");
}

#[test]
fn stack_actions_map_to_commands_execute_and_reject_stale_targets() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0], ids[1]], "active": ids[0]})).unwrap();
    let first = add_mask(&mut s, "linear", "First");
    let second = add_mask(&mut s, "radial", "Second");
    s.execute("mask.addComponent", &json!({"id": second, "op": "add", "kind": "linear", "start": [0.1, 0.2], "end": [0.8, 0.7]})).unwrap();
    let photo = photo_ref(&s);
    let target = runtime::read_stack(&s, photo).unwrap().component_target(second, 1).unwrap();

    let commands: Vec<(StackAction, runtime::Command)> = vec![
        (StackAction::Select { photo, mask: first }, ("mask.select", json!({"id": first}))),
        (StackAction::ToggleVisible { photo, mask: first }, ("mask.visible", json!({"id": first}))),
        (StackAction::Rename { photo, mask: first, name: "Renamed".into() }, ("mask.rename", json!({"id": first, "name": "Renamed"}))),
        (StackAction::Duplicate { photo, mask: first, invert: false }, ("mask.duplicate", json!({"id": first}))),
        (StackAction::Duplicate { photo, mask: first, invert: true }, ("mask.duplicate", json!({"id": first, "invert": true}))),
        (StackAction::Invert { photo, mask: first }, ("mask.invert", json!({"id": first}))),
        (StackAction::Move { photo, mask: first, delta: -1 }, ("mask.move", json!({"id": first, "delta": -1}))),
        (StackAction::Delete { photo, mask: first }, ("mask.delete", json!({"id": first}))),
        (StackAction::DeleteAll { photo }, ("mask.deleteAll", json!({}))),
        (StackAction::ToggleMaskEffects { photo }, ("view.maskEffects", json!({}))),
        (StackAction::ToggleOverlay { photo }, ("view.maskOverlay", json!({}))),
        (StackAction::ToggleOverlayAll { photo }, ("view.maskOverlayAll", json!({}))),
    ];
    for (action, expected) in commands {
        assert_eq!(runtime::stack_command(&s, &action).unwrap(), Some(expected), "{action:?}");
    }

    for action in [
        StackAction::BeginRename { photo, mask: first, name: "First".into() },
        StackAction::FocusComponent { photo, mask: second, component: 1, kind: MaskKind::Linear },
        StackAction::ClearFocus { photo },
        StackAction::BeginComponentRename { target, label: "Linear".into() },
    ] {
        assert_eq!(runtime::stack_command(&s, &action).unwrap(), None, "host-owned {action:?}");
    }

    let component_commands = [
        (ComponentAction::Invert, json!({"id": second, "component": 1, "action": "invert"})),
        (ComponentAction::Duplicate, json!({"id": second, "component": 1, "action": "duplicate"})),
        (ComponentAction::Delete, json!({"id": second, "component": 1, "action": "delete"})),
        (ComponentAction::Mode(MaskOp::Subtract), json!({"id": second, "component": 1, "action": "op", "op": "subtract"})),
    ];
    for (action, params) in component_commands {
        assert_eq!(runtime::stack_command(&s, &StackAction::Component { target, action }).unwrap(), Some(("mask.component", params)));
    }
    assert_eq!(
        runtime::stack_command(&s, &StackAction::RenameComponent { target, name: "New name".into() }).unwrap(),
        Some(("mask.component", json!({"id": second, "component": 1, "action": "rename", "name": "New name"})))
    );

    // Execute representative actions against the real engine to keep the parameter contract checked.
    s.execute("mask.select", &json!({"id": first})).unwrap();
    let (id, params) = runtime::stack_command(&s, &StackAction::Rename { photo, mask: first, name: "Renamed".into() }).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(s.develop_of(ids[0]).unwrap().masks.iter().find(|m| m.id == first).unwrap().name, "Renamed");
    let (id, params) = runtime::stack_command(&s, &StackAction::Duplicate { photo, mask: first, invert: true }).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(s.develop_of(ids[0]).unwrap().masks.len(), 3);
    assert_eq!(s.develop_of(ids[0]).unwrap().masks.iter().filter(|m| m.invert).count(), 1);
    s.execute("mask.select", &json!({"id": second})).unwrap();
    let current = runtime::read_stack(&s, photo).unwrap().component_target(second, 1).unwrap();
    let (id, params) =
        runtime::stack_command(&s, &StackAction::Component { target: current, action: ComponentAction::Mode(MaskOp::Subtract) }).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(
        s.develop_of(ids[0]).unwrap().masks.iter().find(|m| m.id == second).unwrap().components[1].op,
        lightcraft_engine::develop::MaskOp::Subtract
    );
    let (id, params) = runtime::stack_command(&s, &StackAction::DeleteAll { photo }).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert!(s.develop_of(ids[0]).unwrap().masks.is_empty());

    // Stale photo, library, revision, mask and component targets never map to a command.
    let mut stale_session = Session::with_demo();
    let stale_ids = stale_session.visible_shared().1;
    stale_session.execute("library.select", &json!({"ids":[stale_ids[0], stale_ids[1]], "active": stale_ids[0]})).unwrap();
    let first = add_mask(&mut stale_session, "linear", "First");
    let second = add_mask(&mut stale_session, "radial", "Second");
    stale_session
        .execute("mask.addComponent", &json!({"id": second, "op": "add", "kind": "linear", "start": [0.1, 0.2], "end": [0.8, 0.7]}))
        .unwrap();
    let photo = photo_ref(&stale_session);
    let other = PhotoRef { id: stale_ids[1].0, ..photo };
    let foreign = PhotoRef { library: photo.library + 1, ..photo };
    let good = runtime::read_stack(&stale_session, photo).unwrap().component_target(second, 1).unwrap();

    for bad in [
        ComponentTarget { library: good.library + 1, ..good },
        ComponentTarget { photo: good.photo + 100_000, ..good },
        ComponentTarget { revision: good.revision + 1, ..good },
        ComponentTarget { mask: good.mask + 100, ..good },
        ComponentTarget { component: good.component + 100, ..good },
    ] {
        assert!(
            runtime::stack_command(&stale_session, &StackAction::Component { target: bad, action: ComponentAction::Invert }).is_err(),
            "stale component target {bad:?}"
        );
        assert!(runtime::stack_command(&stale_session, &StackAction::RenameComponent { target: bad, name: "x".into() }).is_err());
        assert!(runtime::stack_command(&stale_session, &StackAction::BeginComponentRename { target: bad, label: "x".into() }).is_err());
    }
    for bad_photo in [other, foreign] {
        for action in [
            StackAction::Select { photo: bad_photo, mask: first },
            StackAction::DeleteAll { photo: bad_photo },
            StackAction::ToggleMaskEffects { photo: bad_photo },
            StackAction::ToggleOverlay { photo: bad_photo },
        ] {
            assert!(runtime::stack_command(&stale_session, &action).is_err(), "stale photo for {action:?}");
        }
    }
    assert!(runtime::stack_command(&stale_session, &StackAction::Select { photo, mask: first + 100 }).is_err());
    assert!(
        runtime::stack_command(&stale_session, &StackAction::FocusComponent { photo, mask: second, component: 9, kind: MaskKind::Linear }).is_err()
    );
    assert!(runtime::stack_command(&stale_session, &StackAction::BeginRename { photo, mask: first + 100, name: "x".into() }).is_err());

    stale_session.execute("mask.select", &json!({"id": first})).unwrap();
    assert!(
        runtime::stack_command(&stale_session, &StackAction::Component { target: good, action: ComponentAction::Invert }).is_err(),
        "selecting another mask retires the captured component"
    );
    stale_session.execute("mask.select", &json!({"id": second})).unwrap();
    stale_session.execute("mask.rename", &json!({"id": first, "name": "Revision bump"})).unwrap();
    assert!(
        runtime::stack_command(&stale_session, &StackAction::Component { target: good, action: ComponentAction::Invert }).is_err(),
        "a newer catalog revision retires the captured component"
    );
    let fresh = runtime::read_stack(&stale_session, photo).unwrap().component_target(second, 1).unwrap();
    stale_session.execute("mask.component", &json!({"id": second, "component": 1, "action": "delete"})).unwrap();
    assert!(
        runtime::stack_command(&stale_session, &StackAction::Component { target: fresh, action: ComponentAction::Invert }).is_err(),
        "deleting the component retires its captured target"
    );
}

#[test]
fn creation_describe_people_and_highlight_actions_map_and_guard_targets() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0], ids[1]], "active": ids[0]})).unwrap();
    let mask = add_mask(&mut s, "linear", "Target");
    let photo = photo_ref(&s);
    let other = PhotoRef { id: ids[1].0, ..photo };
    let foreign = PhotoRef { library: photo.library + 1, ..photo };
    assert_creation_commands(&s, photo, foreign);
    assert_people_commands(&s, photo, other, foreign);
    assert_highlight_commands(&mut s, mask, photo, other, foreign);
}

fn assert_creation_commands(s: &Session, photo: PhotoRef, foreign: PhotoRef) {
    let idle = runtime::read_creation(s, photo, false, false, true).unwrap();
    assert_eq!(idle.photo, photo);
    assert!(idle.workspace);
    assert_eq!(idle.segmenter_available, lightcraft_engine::segment::Segmenter::AVAILABLE);
    assert_eq!(idle.status, AiStatus::Idle);
    assert_eq!(idle.download, None);
    assert_eq!(runtime::read_creation(s, photo, true, false, false).unwrap().status, AiStatus::Refining);
    assert!(runtime::read_creation(s, foreign, false, false, false).is_none());
    assert!(runtime::person_parts().iter().any(|part| part.key == "face" && part.label == "Face"));

    let command = |action: &CreateAction| runtime::create_command(s, action);
    assert_eq!(command(&CreateAction::ClearPickedGradient { photo }).unwrap(), None);
    assert_eq!(
        command(&CreateAction::AddMask { photo, kind: CreateKind::Brush, surface: lightcraft_workspace_api::masking::Surface::Classic }).unwrap(),
        Some(("mask.add", json!({"kind": "brush"})))
    );
    for kind in [CreateKind::Highlights, CreateKind::FindPeople] {
        assert!(
            command(&CreateAction::AddMask { photo, kind, surface: lightcraft_workspace_api::masking::Surface::Workspace }).is_err(),
            "{kind:?} is a picker action, not a mask kind"
        );
    }
    assert_eq!(
        command(&CreateAction::AddComponent {
            photo,
            op: MaskOp::Subtract,
            kind: CreateKind::Linear,
            part: None,
            surface: lightcraft_workspace_api::masking::Surface::Workspace,
        })
        .unwrap(),
        Some(("mask.addComponent", json!({"op": "subtract", "kind": "linear"})))
    );
    assert_eq!(
        command(&CreateAction::AddComponent {
            photo,
            op: MaskOp::Intersect,
            kind: CreateKind::People,
            part: Some("face".into()),
            surface: lightcraft_workspace_api::masking::Surface::Classic,
        })
        .unwrap(),
        Some(("mask.addComponent", json!({"op": "intersect", "kind": "people", "part": "face"})))
    );
    assert_eq!(
        command(&CreateAction::StartGradient { photo, kind: GradientKind::Linear, op: None, placement: GradientPlacement::Draw }).unwrap(),
        Some(("tool.linear", json!({"draw": true})))
    );
    assert!(
        command(&CreateAction::StartGradient { photo, kind: GradientKind::Radial, op: Some(MaskOp::Add), placement: GradientPlacement::Place })
            .is_err(),
        "a placed gradient rejects a component operation"
    );
    assert_eq!(
        command(&CreateAction::StartGradient { photo, kind: GradientKind::Radial, op: Some(MaskOp::Intersect), placement: GradientPlacement::Draw })
            .unwrap(),
        Some(("tool.radial", json!({"draw": true, "op": "intersect"})))
    );
    assert_eq!(
        command(&CreateAction::StartBrush { photo, new_mask: true, op: None, surface: lightcraft_workspace_api::masking::Surface::Classic }).unwrap(),
        Some(("tool.brush", json!({"new": true})))
    );
    assert_eq!(
        command(&CreateAction::StartBrush {
            photo,
            new_mask: false,
            op: Some(MaskOp::Subtract),
            surface: lightcraft_workspace_api::masking::Surface::Workspace
        })
        .unwrap(),
        Some(("tool.brush", json!({"op": "subtract"})))
    );
    assert_eq!(
        command(&CreateAction::BeginObject { photo, op: lightcraft_workspace_api::masking::Combine::New }).unwrap(),
        Some(("mask.add", json!({"kind": "object"})))
    );
    assert_eq!(
        command(&CreateAction::BeginObject { photo, op: lightcraft_workspace_api::masking::Combine::Intersect }).unwrap(),
        Some(("mask.addComponent", json!({"op": "intersect", "kind": "object"})))
    );
    assert_eq!(command(&CreateAction::BeginDescribe { photo, op: lightcraft_workspace_api::masking::Combine::New }).unwrap(), None);
    assert_eq!(command(&CreateAction::BeginDescribe { photo, op: lightcraft_workspace_api::masking::Combine::Subtract }).unwrap(), None);
    assert_eq!(
        command(&CreateAction::SubmitDescribe { photo, op: lightcraft_workspace_api::masking::Combine::New, text: "sky".into() }).unwrap(),
        Some(("mask.add", json!({"kind": "prompt", "text": "sky"})))
    );
    assert_eq!(
        command(&CreateAction::SubmitDescribe { photo, op: lightcraft_workspace_api::masking::Combine::Add, text: "sky".into() }).unwrap(),
        Some(("mask.addComponent", json!({"op": "add", "kind": "prompt", "text": "sky"})))
    );
    for action in [
        CreateAction::AddMask { photo: foreign, kind: CreateKind::Sky, surface: lightcraft_workspace_api::masking::Surface::Classic },
        CreateAction::AddComponent {
            photo: foreign,
            op: MaskOp::Add,
            kind: CreateKind::Sky,
            part: None,
            surface: lightcraft_workspace_api::masking::Surface::Classic,
        },
        CreateAction::StartGradient { photo: foreign, kind: GradientKind::Linear, op: None, placement: GradientPlacement::Draw },
        CreateAction::StartBrush { photo: foreign, new_mask: true, op: None, surface: lightcraft_workspace_api::masking::Surface::Classic },
        CreateAction::BeginObject { photo: foreign, op: lightcraft_workspace_api::masking::Combine::New },
        CreateAction::BeginDescribe { photo: foreign, op: lightcraft_workspace_api::masking::Combine::New },
        CreateAction::SubmitDescribe { photo: foreign, op: lightcraft_workspace_api::masking::Combine::New, text: "sky".into() },
    ] {
        assert!(command(&action).is_err(), "stale photo rejects {action:?}");
    }
}

fn assert_people_commands(s: &Session, photo: PhotoRef, other: PhotoRef, foreign: PhotoRef) {
    let command = |action: &CreateAction| runtime::create_command(s, action);
    assert_eq!(command(&CreateAction::FindPeople { photo }).unwrap(), Some(("mask.findPeople", json!({}))));
    assert_eq!(
        command(&CreateAction::CreatePeople { photo, batch: "batch".into(), people: vec![1, 2], separate: false, part: Some("hair".into()) })
            .unwrap(),
        Some(("mask.createPeople", json!({"batch": "batch", "people": [1, 2], "separate": false, "part": "hair"})))
    );
    assert!(command(&CreateAction::CreatePeople { photo, batch: String::new(), people: vec![1], separate: true, part: None }).is_err());
    assert!(command(&CreateAction::CreatePeople { photo, batch: "batch".into(), people: vec![], separate: true, part: None }).is_err());
    assert_eq!(command(&CreateAction::DismissPeople { photo }).unwrap(), Some(("mask.dismissPeople", json!({}))));
    assert_eq!(command(&CreateAction::OpenSamDownload { photo }).unwrap(), None);
    for bad in [other, foreign] {
        for action in [
            CreateAction::FindPeople { photo: bad },
            CreateAction::CreatePeople { photo: bad, batch: "batch".into(), people: vec![1], separate: true, part: None },
            CreateAction::DismissPeople { photo: bad },
            CreateAction::OpenSamDownload { photo: bad },
        ] {
            assert!(command(&action).is_err(), "stale photo rejects {action:?}");
        }
    }
}

fn assert_highlight_commands(s: &mut Session, mask: u32, photo: PhotoRef, other: PhotoRef, foreign: PhotoRef) {
    let command = |action: &CreateAction| runtime::create_command(s, action);
    assert_eq!(command(&CreateAction::BeginHighlights { photo, op: lightcraft_workspace_api::masking::Combine::New }).unwrap(), None);
    assert_eq!(command(&CreateAction::BeginHighlights { photo, op: lightcraft_workspace_api::masking::Combine::Subtract }).unwrap(), None);
    assert_eq!(
        command(&CreateAction::ApplyHighlights { photo, target: None, lo: 0.2, feather: 0.1 }).unwrap(),
        Some(("mask.add", json!({"kind": "luminanceRange", "lo": 0.2, "hi": 1.0, "loFeather": 0.1, "hiFeather": 0.0})))
    );
    let target = HighlightTarget { mask, op: MaskOp::Intersect };
    assert_eq!(
        command(&CreateAction::ApplyHighlights { photo, target: Some(target), lo: 0.3, feather: 0.2 }).unwrap(),
        Some((
            "mask.addComponent",
            json!({
                "kind": "luminanceRange",
                "lo": 0.3,
                "hi": 1.0,
                "loFeather": 0.2,
                "hiFeather": 0.0,
                "id": mask,
                "op": "intersect"
            })
        ))
    );
    for (lo, feather) in [(-0.1, 0.1), (0.2, -0.1), (0.2, 1.1), (f64::NAN, 0.1)] {
        assert!(command(&CreateAction::ApplyHighlights { photo, target: None, lo, feather }).is_err(), "invalid highlight range ({lo}, {feather})");
    }
    assert_eq!(command(&CreateAction::CancelHighlights { photo }).unwrap(), None);

    assert!(runtime::highlight_target_current(s, photo, None));
    assert!(!runtime::highlight_target_current(s, other, None));
    assert!(!runtime::highlight_target_current(s, foreign, None));
    assert!(runtime::highlight_target_current(s, photo, Some(target)));
    assert!(runtime::highlight_target_current(s, photo, Some(HighlightTarget { mask, op: MaskOp::Subtract })));
    assert!(!runtime::highlight_target_current(s, photo, Some(HighlightTarget { mask: mask + 100, ..target })));
    for bad in [other, foreign] {
        for action in
            [CreateAction::ApplyHighlights { photo: bad, target: None, lo: 0.2, feather: 0.1 }, CreateAction::CancelHighlights { photo: bad }]
        {
            assert!(command(&action).is_err(), "stale photo rejects {action:?}");
        }
    }

    let replacement = add_mask(s, "radial", "Replacement target");
    assert!(!runtime::highlight_target_current(s, photo, Some(target)), "a changed active mask retires the preview target");
    assert!(runtime::highlight_target_current(s, photo, Some(HighlightTarget { mask: replacement, op: MaskOp::Add })));
    assert!(runtime::create_command(s, &CreateAction::ApplyHighlights { photo, target: Some(target), lo: 0.2, feather: 0.1 }).is_err());
    let (id, params) = runtime::create_command(
        s,
        &CreateAction::ApplyHighlights { photo, target: Some(HighlightTarget { mask: replacement, op: MaskOp::Subtract }), lo: 0.25, feather: 0.15 },
    )
    .unwrap()
    .unwrap();
    s.execute(id, &params).unwrap();
    let active = s.active().unwrap();
    let settings = s.develop_of(active).unwrap();
    assert!(matches!(
        settings.masks.iter().find(|m| m.id == replacement).unwrap().components.last().unwrap().shape,
        MaskShape::LuminanceRange { lo, hi, lo_feather, hi_feather } if (lo - 0.25).abs() < 1e-9 && (hi - 1.0).abs() < 1e-9 && (lo_feather - 0.15).abs() < 1e-9 && hi_feather.abs() < 1e-9
    ));
}
