//! Deferred pointer input belongs to the photo and list revision that accepted its press.
use super::import_forms::setup;
use egui::{Event, Modifiers, PointerButton, Rect, vec2};
use egui_kittest::Harness;
use lightcraft_workspace_api::{PhotoRef, saved as v};
use lightcraft_workspace_ui::{profiles, registry, timeline};
fn pointer(h: &mut Harness<'_, ProfileState>, at: egui::Pos2, pressed: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(2);
}
struct ProfileState {
    model: v::ProfileBrowser,
    requests: Vec<v::ProfileRequest>,
    rects: Vec<(String, Rect)>,
}
#[test]
fn a_profile_press_cannot_apply_to_a_photo_that_replaced_its_owner() {
    let model = v::ProfileBrowser {
        stamp: v::Stamp { photo: PhotoRef { library: 42, id: 1 }, revision: 1 },
        groups: vec![v::Profiles {
            title: "Synthetic".into(),
            tag: "",
            imported: false,
            entries: vec![("synthetic".into(), "Synthetic profile".into(), "Synthetic".into())],
        }],
        favorites: vec![],
        recent: vec![],
        applied: "other".into(),
        applied_name: Some("Color".into()),
        style: None,
        shown_size: (1.0, 1.0),
    };
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(400., 600.)).build_ui_state(
        |ui, s: &mut ProfileState| {
            let _ = registry::take_registries(ui.ctx());
            let shown = profiles::browser(ui, &s.model, &Default::default());
            s.requests.extend(shown.requests);
            s.rects = registry::take_registries(ui.ctx()).0;
        },
        ProfileState { model, requests: vec![], rects: vec![] },
    );
    h.run_steps(3);
    let at = h.state().rects.iter().find(|(id, _)| id == "profileCell:synthetic").unwrap().1.center();
    pointer(&mut h, at, true);
    h.state_mut().model.stamp.photo.id = 2;
    h.run_steps(2);
    pointer(&mut h, at, false);
    assert!(h.state().requests.is_empty());
    pointer(&mut h, at, true);
    pointer(&mut h, at, false);
    assert_eq!(h.state().requests.len(), 1);
    assert_eq!(h.state().requests[0].stamp.photo.id, 2);
}
struct TimelineState {
    model: v::Timeline,
    actions: Vec<v::TimelineOperation>,
    rects: Vec<(String, Rect)>,
}
#[test]
fn a_held_version_menu_action_cannot_delete_a_replacement_row() {
    let model = v::Timeline {
        stamp: v::Stamp { photo: PhotoRef { library: 42, id: 1 }, revision: 1 },
        history: vec![],
        earlier_edits: vec![],
        cursor: None,
        versions: vec![v::Version { name: "Original".into(), created: "2026-01-01".into(), auto: false, current: true }],
    };
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(500., 600.)).build_ui_state(
        |ui, s: &mut TimelineState| {
            let _ = registry::take_registries(ui.ctx());
            let shown = timeline::versions(ui, &s.model, &Default::default(), timeline::Options { instrument: true, active: true });
            s.actions.extend(shown.actions);
            s.rects = registry::take_registries(ui.ctx()).0;
        },
        TimelineState { model, actions: vec![], rects: vec![] },
    );
    h.run_steps(3);
    use egui_kittest::kittest::Queryable;
    h.get_by_label("Original — Version 1").focus();
    h.run_steps(2);
    h.state_mut().model.stamp.revision += 1;
    h.run_steps(2);
    assert!(h.get_by_label("Original — Version 1").is_focused());
    let at = h.state().rects.iter().find(|(id, _)| id == "version:0").unwrap().1.center();
    h.event(Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(2);
    }
    let at = h.state().rects.iter().find(|(id, _)| id == "versionMenu:0:delete").unwrap().1.center();
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.state_mut().model.stamp.revision += 1;
    h.state_mut().model.versions[0].name = "Replacement".into();
    h.run_steps(2);
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    assert!(h.state().actions.is_empty());
}

/// Deferred profile pictures must not apply the painter's opacity a second time to their captured face.
#[test]
fn resolving_a_profile_picture_preserves_the_captured_face_opacity() {
    use egui::{Color32, Shape, pos2};
    fn fill(shape: &Shape, rect: Rect) -> Option<Color32> {
        match shape {
            Shape::Rect(r) if r.rect == rect => Some(r.fill),
            Shape::Vec(shapes) => shapes.iter().find_map(|s| fill(s, rect)),
            _ => None,
        }
    }
    let ctx = egui::Context::default();
    setup(&ctx);
    let mut output =
        ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(400., 600.))), ..Default::default() }, |ui| {
            ui.set_opacity(0.5);
            let color = lightcraft_workspace_ui::theme::Tokens::get(ui.ctx()).canvas;
            let reference = Rect::from_min_size(pos2(380., 0.), vec2(10., 10.));
            ui.painter().rect_filled(reference, 0., color);
            let model = v::ProfileBrowser {
                stamp: v::Stamp { photo: PhotoRef { library: 42, id: 1 }, revision: 1 },
                groups: vec![v::Profiles {
                    title: "Synthetic".into(),
                    tag: "",
                    imported: false,
                    entries: vec![("synthetic".into(), "Synthetic profile".into(), "Synthetic".into())],
                }],
                favorites: vec![],
                recent: vec![],
                applied: "other".into(),
                applied_name: Some("Color".into()),
                style: None,
                shown_size: (1.0, 1.0),
            };
            let mut shown = profiles::Shown::default();
            profiles::groups(ui, &model, &Default::default(), true, &mut shown);
            for picture in shown.pictures {
                for texture in [None, Some((egui::TextureId::User(1), [2, 2]))] {
                    picture.resolve(texture);
                    let (mut expected, mut actual) = (None, None);
                    ui.painter().for_each_shape(|s| {
                        expected = expected.or_else(|| fill(&s.shape, reference));
                        actual = actual.or_else(|| fill(&s.shape, picture.rect));
                    });
                    assert!(expected.is_some());
                    assert_eq!(actual, expected);
                }
            }
        });
    output.textures_delta.clear();
}

#[test]
fn an_applied_profile_outside_the_current_groups_can_still_be_favorited_once() {
    let model = v::ProfileBrowser {
        stamp: v::Stamp { photo: PhotoRef { library: 42, id: 1 }, revision: 1 },
        groups: vec![],
        favorites: vec![],
        recent: vec![],
        applied: "synthetic-camera".into(),
        applied_name: Some("Synthetic camera profile".into()),
        style: None,
        shown_size: (1.0, 1.0),
    };
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(500., 600.)).build_ui_state(
        |ui, s: &mut ProfileState| {
            let _ = registry::take_registries(ui.ctx());
            let picker = profiles::picker(ui, &s.model, &Default::default(), true, false);
            if let Some(menu) = picker.menu {
                s.requests.extend(menu.shown.requests);
            }
            s.rects = registry::take_registries(ui.ctx()).0;
        },
        ProfileState { model, requests: vec![], rects: vec![] },
    );
    h.run_steps(3);
    let at = h.state().rects.iter().find(|(id, _)| id == "dropdown:profile").unwrap().1.center();
    pointer(&mut h, at, true);
    pointer(&mut h, at, false);
    h.run_steps(3);
    let favorite = h.state().rects.iter().find(|(id, _)| id == "profileMenu:toggleFavorite").unwrap().1;
    let browse = h.state().rects.iter().find(|(id, _)| id == "profileMenu:browse").unwrap().1;
    assert!(browse.width() >= favorite.width(), "the menu must stretch the shorter row to the same edge");
    let at = favorite.center();
    pointer(&mut h, at, true);
    h.state_mut().model.stamp.photo.library += 1;
    h.run_steps(2);
    pointer(&mut h, at, false);
    assert!(h.state().requests.is_empty());
    pointer(&mut h, at, true);
    pointer(&mut h, at, false);
    h.run_steps(3);
    assert_eq!(h.state().requests.len(), 1);
    assert!(matches!(&h.state().requests[0].operation, v::ProfileOperation::Favorite(id) if id == "synthetic-camera"));
}
