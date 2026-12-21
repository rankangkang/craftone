//! Independent Detail canvas coverage: crop, Guided Upright, Info/Focus, Point Pick and pass purity.
use std::{cell::Cell, rc::Rc};

use super::import_forms::setup;
use egui::{Color32, Event, Id, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{
    Flag, PhotoRef,
    crop::{CropGeometry, CropOverlay, CropStyle},
    detail::{
        Bounds, Point,
        crop::{CropSnapshot, CropTool, Guide, GuideHit},
        info::{InfoSnapshot, InfoState, Intent as InfoIntent},
        point_pick::{Intent as PickIntent, Picker},
    },
    settings::{InfoOverlay, LoupeInfo},
};
use lightcraft_workspace_ui::detail::{
    CropProjection, Projection,
    point_pick::{DefaultKeys, FocusHost},
};

const PHOTO: PhotoRef = PhotoRef { library: 77, id: 9 };

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pass {
    #[default]
    Real,
    Sizing,
    Measure,
}

#[derive(Default)]
struct Probe {
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, lightcraft_workspace_ui::registry::WidgetHit)>,
    focus_before: Option<Id>,
    focus_after: Option<Id>,
    repaint_before: bool,
    repaint_after: bool,
}

impl Probe {
    fn rect(&self, id: &str) -> Rect {
        self.rects
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("missing rect {id}; have {:?}", self.rects.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
    }
    fn has_rect(&self, id: &str) -> bool {
        self.rects.iter().any(|(name, _)| name == id)
    }
    fn has_hit(&self, id: &str) -> bool {
        self.hits.iter().any(|(name, _)| name == id)
    }
}

#[derive(Clone)]
struct LinearMap {
    rect: Rect,
}

impl Projection for LinearMap {
    fn rect(&self) -> Rect {
        self.rect
    }
    fn norm(&self, at: Pos2) -> Point {
        Point::new(f64::from((at.x - self.rect.left()) / self.rect.width()), f64::from((at.y - self.rect.top()) / self.rect.height()))
    }
    fn screen(&self, point: Point) -> Pos2 {
        pos2(self.rect.left() + point.x as f32 * self.rect.width(), self.rect.top() + point.y as f32 * self.rect.height())
    }
    fn photo_point(&self, at: Pos2) -> Point {
        let n = self.norm(at);
        Point::new(n.x * 0.5 + 0.1, n.y * 0.5 + 0.2)
    }
    fn mask_point(&self, at: Pos2) -> Point {
        let n = self.norm(at);
        Point::new(1.0 - n.x, n.y)
    }
}

impl CropProjection for LinearMap {
    fn to_straight(&self, point: Point, angle: f64) -> Point {
        lightcraft_workspace_api::detail::crop::to_straight(point, angle, f64::from(self.rect.width()), f64::from(self.rect.height()))
    }
    fn crop_quad(&self, geometry: CropGeometry) -> [Pos2; 4] {
        let [x0, y0, x1, y1] = geometry.rect;
        let centre = Point::new((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let (sin, cos) = geometry.angle.to_radians().sin_cos();
        [Point::new(x0, y0), Point::new(x1, y0), Point::new(x1, y1), Point::new(x0, y1)].map(|p| {
            let (dx, dy) = (p.x - centre.x, p.y - centre.y);
            self.screen(Point::new(centre.x + dx * cos - dy * sin, centre.y + dx * sin + dy * cos))
        })
    }
    fn corrected_to_transformed(&self, point: Point) -> Point {
        Point::new(point.x * 0.8 + 0.1, point.y * 0.8 + 0.1)
    }
    fn transformed_to_corrected(&self, point: Point) -> Point {
        Point::new((point.x - 0.1) / 0.8, (point.y - 0.1) / 0.8)
    }
}

#[derive(Clone, Copy, Default)]
struct Words;

impl lightcraft_workspace_ui::text::Text for Words {
    fn label<'a>(&'a self, key: &'a str) -> &'a str {
        match key {
            "Camera Info" => "Camera metadata",
            "Filters" => "Active filters",
            "Click to clear these filters" => "Clear active filters",
            "Camera preview" => "Embedded preview",
            "Original offline · no smart preview" => "Offline original",
            "White Balance selector point" => "Balanced selector point",
            _ => key,
        }
    }
}

const WORDS: Words = Words;

fn context() -> egui::Context {
    let ctx = egui::Context::default();
    setup(&ctx);
    ctx
}

fn raw_size(size: Vec2) -> RawInput {
    RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() }
}

fn run_raw(ctx: &egui::Context, pass: Pass, size: Vec2, mut draw: impl FnMut(&mut Ui)) -> (egui::FullOutput, Probe) {
    use lightcraft_workspace_ui::registry;
    let _ = registry::take_registries(ctx);
    let mut probe = Probe::default();
    let mut out = ctx.run_ui(raw_size(size), |ui| {
        let anchor = ui.interact(Rect::from_min_size(Pos2::ZERO, vec2(10.0, 10.0)), Id::unique("detail-purity-anchor"), Sense::click());
        anchor.request_focus();
        let before_focus = ui.ctx().memory(|memory| memory.focused());
        let before_repaint = ui.ctx().has_requested_repaint();
        let ctx = ui.ctx().clone();
        match pass {
            Pass::Real => draw(ui),
            Pass::Sizing => {
                let mut child = ui.new_child(UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
                draw(&mut child);
            }
            Pass::Measure => craft::ui::runtime::measure::run(&ctx, || draw(ui)),
        }
        probe.focus_before = before_focus;
        probe.focus_after = ui.ctx().memory(|memory| memory.focused());
        probe.repaint_before = before_repaint;
        probe.repaint_after = ui.ctx().has_requested_repaint();
    });
    out.textures_delta.clear();
    let (rects, hits) = registry::take_registries(ctx);
    probe.rects = rects;
    probe.hits = hits;
    (out, probe)
}

fn crop_snapshot(style: CropStyle, tool: CropTool) -> CropSnapshot {
    let geometry = CropGeometry { rect: [0.2, 0.2, 0.8, 0.8], angle: 5.0 };
    CropSnapshot {
        photo: PHOTO,
        library_generation: 77,
        revision: 3,
        tool,
        style,
        geometry,
        stored_geometry: geometry,
        flip_h: false,
        flip_v: false,
        overlay: CropOverlay::Thirds,
        overlay_orientation: 0,
        pan: [0.04, -0.03],
        guides: vec![Guide::new(Point::new(0.25, 0.3), Point::new(0.75, 0.3)), Guide::new(Point::new(0.25, 0.7), Point::new(0.75, 0.7))],
        selected_guide: Some(1),
        size: Some("900 × 600 px".into()),
        angle_label: "+5.00°".into(),
    }
}

fn shapes_have_mesh(shape: &egui::Shape) -> bool {
    match shape {
        egui::Shape::Mesh(mesh) => !mesh.indices.is_empty(),
        egui::Shape::Vec(shapes) => shapes.iter().any(shapes_have_mesh),
        _ => false,
    }
}

fn draw_crop(ui: &mut Ui, snapshot: &CropSnapshot, projection: &LinearMap, guided: &mut Option<lightcraft_workspace_ui::detail::crop::GuidedScreen>) {
    use lightcraft_workspace_ui::detail::crop::{self as view, CursorPresentation, GuidedPreview};
    let geometry = view::screen_geometry(snapshot, projection);
    let clip = projection.rect.expand(40.0);
    view::draw_box(ui, snapshot, projection, &geometry, clip);
    view::draw_straighten_grid(ui, &geometry, clip);
    *guided = Some(view::draw_guided(
        ui,
        snapshot,
        projection,
        clip,
        snapshot.selected_guide,
        GuidedPreview::Endpoint { index: 0, end: 1, pointer: pos2(610.0, 180.0) },
    ));
    view::draw_guided_preview(ui, snapshot, projection, clip, GuidedPreview::Draw { start: Point::new(0.3, 0.5), pointer: pos2(560.0, 220.0) });
    let centre = pos2(geometry.centre.x, geometry.centre.y);
    view::paint_angle_readout(ui, centre, &snapshot.angle_label, projection.rect);
    view::paint_size_readout(ui, centre + vec2(20.0, 20.0), snapshot.size.as_deref().unwrap_or(""), projection.rect);
    view::apply_cursor(ui, CursorPresentation::Rotate { at: centre, turn: 0.5 }, true);
}

#[test]
fn crop_and_guided_overlays_paint_both_styles_publish_ids_and_keep_measure_passes_pure() {
    use lightcraft_workspace_api::detail::crop::{dim_outside_box, outside_crop_mesh, straighten_grid};
    use lightcraft_workspace_ui::detail::{api_rect, crop::screen_geometry};

    let ctx = context();
    let projection = LinearMap { rect: Rect::from_min_size(pos2(40.0, 40.0), vec2(600.0, 400.0)) };
    for style in [CropStyle::Lightroom, CropStyle::Photoshop] {
        let snapshot = crop_snapshot(style, CropTool::Crop);
        let mut guided = None;
        let (out, probe) = run_raw(&ctx, Pass::Real, vec2(760.0, 540.0), |ui| draw_crop(ui, &snapshot, &projection, &mut guided));
        for i in 0..8 {
            assert!(probe.has_rect(&format!("cropHandle:{i}")), "{style:?} handle {i}");
        }
        for id in ["cropStraightenGrid", "uprightGuide:0", "uprightGuide:1", "cropAngleReadout", "cropSizeReadout", "cropRotateCursor"] {
            assert!(probe.has_rect(id), "{style:?}: missing {id}");
            assert!(probe.has_hit(id), "{style:?}: missing hit {id}");
        }
        assert!(probe.has_hit("cropHandle:0"));
        assert!(out.shapes.iter().any(|clipped| shapes_have_mesh(&clipped.shape)), "{style:?} should paint an outside-crop dimming mesh");

        let screen = guided.expect("guided drawing result");
        assert_eq!(screen.guides.len(), 2);
        assert_eq!(screen.selected, Some(1));
        let guide0 = snapshot.guides[0];
        let fixed = projection.screen(projection.corrected_to_transformed(guide0.start));
        assert_eq!(screen.preview, Some([fixed, pos2(610.0, 180.0)]), "end=1 keeps the first endpoint and drags the second");

        let geometry = screen_geometry(&snapshot, &projection);
        assert_eq!(geometry.handles.len(), 8);
        let quad = *geometry.quad().expect("four crop corners");
        assert_eq!(straighten_grid(&quad).len(), 6);
        let bx = Rect::from_two_pos(pos2(160.0, 120.0), pos2(520.0, 360.0));
        assert!(!dim_outside_box(quad, api_rect(bx)).is_empty());
        assert!(!outside_crop_mesh(api_rect(projection.rect), &quad).is_empty());
        for overlay in CropOverlay::ALL.into_iter().filter(|o| *o != CropOverlay::None) {
            let paths = lightcraft_workspace_api::detail::crop::guide_paths(overlay, 0, 400.0, 300.0);
            assert!(!paths.is_empty(), "{overlay:?}");
        }
        let flipped = lightcraft_workspace_api::detail::crop::flipped_corners(&quad, true, false);
        assert_eq!([flipped[0], flipped[1]], [quad[1], quad[0]]);

        for pass in [Pass::Sizing, Pass::Measure] {
            let mut measured_guided = None;
            let (_, measured) = run_raw(&ctx, pass, vec2(760.0, 540.0), |ui| draw_crop(ui, &snapshot, &projection, &mut measured_guided));
            assert!(measured.rects.is_empty() && measured.hits.is_empty(), "{style:?} {pass:?} published targets");
            assert_eq!(measured.focus_before, measured.focus_after, "{style:?} {pass:?} changed focus");
            assert_eq!(measured.repaint_before, measured.repaint_after, "{style:?} {pass:?} requested repaint");
            assert!(measured_guided.is_some(), "{style:?} {pass:?} still computes the overlay geometry");
        }
    }
}

#[test]
fn guided_upright_selection_preview_and_hit_testing_follow_the_projection() {
    use lightcraft_workspace_ui::detail::crop::{GuidedPreview, draw_guided, guide_hit};

    let ctx = context();
    let projection = LinearMap { rect: Rect::from_min_size(pos2(40.0, 40.0), vec2(600.0, 400.0)) };
    let snapshot = crop_snapshot(CropStyle::Photoshop, CropTool::GuidedUpright);
    let pointer = pos2(560.0, 210.0);
    let start = Point::new(0.3, 0.4);
    let mut screen = None;
    let (out, probe) = run_raw(&ctx, Pass::Real, vec2(760.0, 540.0), |ui| {
        screen = Some(draw_guided(ui, &snapshot, &projection, projection.rect.expand(30.0), Some(0), GuidedPreview::Draw { start, pointer }));
    });
    let screen = screen.expect("screen geometry");
    assert!(probe.has_rect("uprightGuide:0") && probe.has_rect("uprightGuide:1"));
    assert_eq!(screen.selected, Some(0));
    assert_eq!(
        screen.guides[0],
        [
            projection.screen(projection.corrected_to_transformed(snapshot.guides[0].start)),
            projection.screen(projection.corrected_to_transformed(snapshot.guides[0].end)),
        ]
    );
    assert_eq!(screen.preview, Some([projection.screen(start), pointer]));

    assert_eq!(guide_hit(&screen.guides, screen.guides[0][0] + vec2(2.0, 1.0)), Some(GuideHit::Endpoint { index: 0, end: 0 }));
    assert_eq!(guide_hit(&screen.guides, screen.guides[0][1] + vec2(-1.0, 2.0)), Some(GuideHit::Endpoint { index: 0, end: 1 }));
    let mid = screen.guides[1][0].lerp(screen.guides[1][1], 0.5);
    assert_eq!(guide_hit(&screen.guides, mid), Some(GuideHit::Line { index: 1 }));
    assert_eq!(guide_hit(&screen.guides, pos2(8.0, 8.0)), None);

    let mut selected_core = 0;
    let mut other_core = 0;
    fn walk(shape: &egui::Shape, selected: &mut usize, other: &mut usize) {
        match shape {
            egui::Shape::LineSegment { stroke, .. } if stroke.width == 2.5 && stroke.color == Color32::WHITE => *selected += 1,
            egui::Shape::LineSegment { stroke, .. } if stroke.width == 1.5 && stroke.color == Color32::from_rgb(255, 196, 40) => *other += 1,
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, selected, other)),
            _ => {}
        }
    }
    for clipped in &out.shapes {
        walk(&clipped.shape, &mut selected_core, &mut other_core);
    }
    assert_eq!(selected_core, 1, "the selected guide is painted white");
    assert_eq!(other_core, 2, "the unselected guide and live preview use the amber line");
}

fn info_snapshot() -> InfoSnapshot {
    InfoSnapshot {
        photo: PHOTO,
        library_generation: 77,
        revision: 4,
        file_name: "DSC_0001.ARW".into(),
        format: "ARW".into(),
        camera: "Camera Corp".into(),
        camera_name: "Camera Corp Model".into(),
        exposure_parts: vec!["1/125 s".into(), "f/2.8".into(), "ISO 100".into(), "35 mm".into()],
        info1: vec!["DSC_0001.ARW".into(), "2026-09-28 09:30".into(), "6000 × 4000".into()],
        info2: vec!["DSC_0001.ARW".into(), "1/125 s  f/2.8  ISO 100".into(), "Camera Corp · Lens".into()],
        rating: 3,
        flag: Flag::Pick,
        focus_box: Some(Bounds::new(0.4, 0.4, 0.6, 0.6)),
        preview_only: None,
        soft_proof: false,
        vignette: true,
        filters: vec!["Search: test".into()],
    }
}

fn info_state() -> InfoState {
    InfoState { overlay: InfoOverlay::Basic, loupe: LoupeInfo::default(), filter_shown: true, ..Default::default() }
}

fn collect_texts(shape: &egui::Shape, out: &mut Vec<egui::epaint::TextShape>) {
    match shape {
        egui::Shape::Text(text) => out.push(text.clone()),
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect_texts(shape, out)),
        _ => {}
    }
}

fn click_at<S>(h: &mut Harness<'_, S>, at: Pos2) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

#[test]
fn info_overlay_focus_point_and_status_pills_publish_ids_and_use_injected_text() {
    use lightcraft_workspace_ui::detail::info::{self as view, Failed};

    let ctx = context();
    let snapshot = info_snapshot();
    let state = info_state();
    let canvas = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
    let image = Rect::from_min_max(pos2(100.0, 80.0), pos2(700.0, 520.0));
    let mut intent = None;
    let mut extent = 0.0;
    let (out, probe) = run_raw(&ctx, Pass::Real, vec2(800.0, 600.0), |ui| {
        view::info_overlay_in(ui, ui.painter(), canvas, &snapshot, &state);
        view::draw_focus_point_in(ui, ui.painter(), image, snapshot.focus_box, "canvas:focusPoint");
        intent = view::filter_pill(ui, canvas, &snapshot.filters, snapshot.library_generation, &WORDS);
        view::camera_preview_badge(ui, canvas, image, &WORDS);
        view::preview_only_pill(ui, canvas, "Nikon High Efficiency NEF (test)", &WORDS);
        view::failed_pill(ui, Failed { canvas, over: image, navigator: None, id: "loupe:renderFailed", error: "boom", offline: true }, &WORDS);
        extent = view::info_overlay_extent(ui.painter(), &snapshot, &state);
    });
    assert!(intent.is_none(), "nothing was clicked");
    let overlay = probe.rect("canvas:infoOverlay");
    let badges = probe.rect("canvas:infoOverlayBadges");
    assert!(overlay.width() >= 320.0 && overlay.contains_rect(badges), "{overlay:?} vs {badges:?}");
    assert!(extent >= badges.bottom() - canvas.top(), "extent {extent} clears badges {badges:?}");
    let focus = probe.rect("canvas:focusPoint");
    assert!(image.contains_rect(focus), "focus box {focus:?} stays in the image");
    assert!(focus.width() >= 14.0 && focus.height() >= 14.0);
    for id in ["loupe:filters", "loupe:cameraPreview", "notice:previewOnly:loupe", "loupe:renderFailed"] {
        probe.rect(id);
    }

    let mut texts = Vec::new();
    for clipped in &out.shapes {
        collect_texts(&clipped.shape, &mut texts);
    }
    let texts: Vec<&str> = texts.iter().map(|text| text.galley.job.text.as_str()).collect();
    assert_eq!(texts.iter().filter(|text| **text == snapshot.file_name).count(), 2, "file name and its shadow");
    assert!(texts.contains(&"Embedded preview"), "camera preview uses the injected translation: {texts:?}");
    assert!(texts.contains(&"Offline original"), "offline pill uses the injected translation: {texts:?}");
    assert!(texts.iter().any(|text| text.contains("Nikon High Efficiency NEF")), "preview-only explanation uses the translated label");
}

struct ReadoutState {
    snapshot: InfoSnapshot,
    readout: lightcraft_workspace_ui::detail::info::Readout,
    calls: usize,
    filter_intent: Option<InfoIntent>,
    rects: Vec<(String, Rect)>,
}

impl ReadoutState {
    fn rect(&self, id: &str) -> Rect {
        self.rects
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("missing rect {id}; have {:?}", self.rects.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
    }
}

#[test]
fn canvas_readout_embeds_the_camera_card_callback_and_filter_pill_emits_clear_intent() {
    use lightcraft_workspace_ui::detail::info::{self as view, Readout};
    use lightcraft_workspace_ui::registry;

    let snapshot = info_snapshot();
    let library = snapshot.library_generation;
    let readout = Readout {
        canvas: Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)),
        image: Rect::from_min_max(pos2(100.0, 80.0), pos2(700.0, 520.0)),
        occupied: 0.0,
        develop: true,
        panels: true,
        split: false,
        fullscreen: false,
        right_is_tool: false,
        tool_empty: true,
        soft_proof: false,
    };
    let initial = ReadoutState { snapshot, readout, calls: 0, filter_intent: None, rects: Vec::new() };
    let mut h =
        Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(800.0, 600.0)).with_step_dt(1.0 / 60.0).build_ui_state(
            |ui, state: &mut ReadoutState| {
                let _ = registry::take_registries(ui.ctx());
                view::canvas_readout(ui, &state.snapshot, state.readout, &WORDS, &mut |ui| {
                    state.calls += 1;
                    ui.label("Embedded camera card");
                });
                if let Some(intent) = view::filter_pill(ui, state.readout.canvas, &state.snapshot.filters, state.snapshot.library_generation, &WORDS)
                {
                    state.filter_intent = Some(intent);
                }
                state.rects = registry::take_registries(ui.ctx()).0;
            },
            initial,
        );
    h.run_steps(3);
    assert_eq!(h.state().calls, 0, "the camera card callback runs only for its open popup");
    let file = h.state().rect("edit:camera");
    let capture = h.state().rect("canvas:capture");
    assert!(file.bottom() <= h.state().readout.image.top());
    assert!(capture.top() >= h.state().readout.image.bottom());
    assert!(h.state().readout.canvas.contains_rect(file) && h.state().readout.canvas.contains_rect(capture));
    h.get_by_label("DSC_0001.ARW · ARW · Camera metadata");
    h.get_by_label("Active filters");

    click_at(&mut h, file.center());
    assert!(h.state().calls >= 1, "opening the filename menu embeds the camera card callback");
    h.get_by_label("Embedded camera card");
    h.key_press(Key::Escape);
    h.run_steps(2);

    h.state_mut().filter_intent = None;
    let filter = h.state().rect("loupe:filters");
    click_at(&mut h, filter.center());
    assert_eq!(h.state().filter_intent, Some(InfoIntent::ClearFilters { library }));
}

#[test]
fn info_and_focus_overlays_keep_sizing_and_measurement_passes_pure() {
    use lightcraft_workspace_ui::detail::info::{self as view, Failed, Readout};

    let ctx = context();
    let snapshot = info_snapshot();
    let state = info_state();
    let canvas = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
    let image = Rect::from_min_max(pos2(100.0, 80.0), pos2(700.0, 520.0));
    let readout = Readout {
        canvas,
        image,
        occupied: 0.0,
        develop: true,
        panels: true,
        split: false,
        fullscreen: false,
        right_is_tool: false,
        tool_empty: true,
        soft_proof: false,
    };
    for pass in [Pass::Sizing, Pass::Measure] {
        let mut calls = 0;
        let mut intent = None;
        let (_, probe) = run_raw(&ctx, pass, vec2(800.0, 600.0), |ui| {
            view::canvas_readout(ui, &snapshot, readout, &WORDS, &mut |ui| {
                calls += 1;
                ui.label("Embedded camera card");
            });
            view::info_overlay_in(ui, ui.painter(), canvas, &snapshot, &state);
            view::draw_focus_point_in(ui, ui.painter(), image, snapshot.focus_box, "canvas:focusPoint");
            intent = view::filter_pill(ui, canvas, &snapshot.filters, snapshot.library_generation, &WORDS);
            view::camera_preview_badge(ui, canvas, image, &WORDS);
            view::preview_only_pill(ui, canvas, "Nikon High Efficiency NEF (test)", &WORDS);
            view::failed_pill(ui, Failed { canvas, over: image, navigator: None, id: "loupe:renderFailed", error: "boom", offline: true }, &WORDS);
        });
        assert_eq!(calls, 0, "{pass:?} invoked the camera-card callback");
        assert!(intent.is_none(), "{pass:?} emitted a filter intent");
        assert!(probe.rects.is_empty() && probe.hits.is_empty(), "{pass:?} published controls or hits");
        assert_eq!(probe.focus_before, probe.focus_after, "{pass:?} changed focus");
        assert_eq!(probe.repaint_before, probe.repaint_after, "{pass:?} requested repaint");
    }
}

struct TestFocus {
    button: Id,
    calls: Rc<Cell<usize>>,
}

impl FocusHost for TestFocus {
    fn button_id(&self, _picker: Picker) -> Option<Id> {
        Some(self.button)
    }
    fn request_focus(&self, ctx: &egui::Context, id: Id) {
        self.calls.set(self.calls.get() + 1);
        ctx.memory_mut(|memory| memory.request_focus(id));
    }
}

struct PickState {
    picker: Option<Picker>,
    projection: LinearMap,
    visible: Rect,
    button_id: Id,
    focus_calls: Rc<Cell<usize>>,
    pass: Pass,
    forget: bool,
    intents: Vec<PickIntent>,
    probe: Probe,
}

fn draw_picker_ui(ui: &mut Ui, state: &mut PickState) {
    use lightcraft_workspace_ui::detail::point_pick as view;
    use lightcraft_workspace_ui::registry;

    let _ = registry::take_registries(ui.ctx());
    let PickState { picker, projection, visible, button_id, focus_calls, pass, forget, intents, probe } = state;
    let button_id = *button_id;
    let _button = ui.interact(Rect::from_min_size(Pos2::ZERO, vec2(18.0, 18.0)), button_id, Sense::click());
    let ctx = ui.ctx().clone();
    let before_focus = ctx.memory(|memory| memory.focused());
    let before_repaint = ctx.has_requested_repaint();
    let mut forget = std::mem::take(forget);
    let mut produced = None;
    let mut draw = |ui: &mut Ui| {
        if forget {
            view::forget_focus(ui);
            forget = false;
        }
        if let Some(picker) = *picker {
            let mut keys = DefaultKeys;
            produced = view::cursor(ui, PHOTO, picker, projection, *visible, &mut keys, &WORDS);
        } else {
            let host = TestFocus { button: button_id, calls: focus_calls.clone() };
            view::restore_focus(ui, &host);
        }
    };
    match *pass {
        Pass::Real => draw(ui),
        Pass::Sizing => {
            let mut child = ui.new_child(UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
            draw(&mut child);
        }
        Pass::Measure => craft::ui::runtime::measure::run(&ctx, || draw(ui)),
    }
    if let Some(intent) = produced {
        intents.push(intent);
        if !matches!(intent, PickIntent::Move { .. }) {
            *picker = None;
        }
    }
    let (rects, hits) = registry::take_registries(ui.ctx());
    probe.rects = rects;
    probe.hits = hits;
    probe.focus_before = before_focus;
    probe.focus_after = ctx.memory(|memory| memory.focused());
    probe.repaint_before = before_repaint;
    probe.repaint_after = ctx.has_requested_repaint();
}

fn pick_harness(state: PickState) -> Harness<'static, PickState> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(800.0, 600.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut PickState| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| draw_picker_ui(ui, state));
        },
        state,
    )
}

fn sample_map(visible: Rect) -> PickState {
    PickState {
        picker: Some(Picker::WhiteBalance),
        projection: LinearMap { rect: Rect::from_min_size(pos2(100.0, 100.0), vec2(400.0, 300.0)) },
        visible,
        button_id: Id::unique("picker-test-button"),
        focus_calls: Rc::new(Cell::new(0)),
        pass: Pass::Real,
        forget: false,
        intents: Vec::new(),
        probe: Probe::default(),
    }
}

fn assert_near_point(actual: Point, expected: Point, what: &str) {
    assert!((actual.x - expected.x).abs() < 1e-5 && (actual.y - expected.y).abs() < 1e-5, "{what}: {actual:?} != {expected:?}");
}

#[test]
fn point_picker_keyboard_moves_within_visible_bounds_samples_by_picker_and_restores_focus() {
    use lightcraft_workspace_ui::detail::point_pick as view;

    let visible = Rect::from_min_max(pos2(220.0, 120.0), pos2(580.0, 380.0));
    let state = sample_map(visible);
    let projection = state.projection.clone();
    let button_id = state.button_id;
    let focus_calls = state.focus_calls.clone();
    let mut h = pick_harness(state);
    h.run_steps(3);
    h.get_by_label("Balanced selector point");

    let at = pos2(320.0, 250.0);
    assert_eq!(view::sample_point(Picker::WhiteBalance, &projection, at), projection.photo_point(at));
    assert_eq!(view::sample_point(Picker::MixerNeutral, &projection, at), projection.photo_point(at));
    assert_eq!(view::sample_point(Picker::PointColor, &projection, at), projection.norm(at));
    assert_eq!(view::sample_point(Picker::NegativeBase, &projection, at), projection.mask_point(at));
    assert_eq!(view::sample_point(Picker::NegativeGray, &projection, at), projection.mask_point(at));
    assert_eq!(view::picker_for_tool("negGray"), Some(Picker::NegativeGray));
    assert!(view::is_picker("pointColor") && !view::is_picker("brush"));

    let cursor_id = view::cursor_id(view::CURSOR_KEY);
    h.ctx.memory_mut(|memory| memory.request_focus(cursor_id));
    h.run_steps(2);
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(cursor_id));

    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
    h.run_steps(1);
    match h.state().intents.last().cloned().expect("a move intent") {
        PickIntent::Move { photo, picker, point } => {
            assert_eq!((photo, picker), (PHOTO, Picker::WhiteBalance));
            assert_near_point(point, Point::new(0.375, 0.45), "Shift+Right");
        }
        other => panic!("expected a move, got {other:?}"),
    }

    h.key_press(Key::ArrowDown);
    h.run_steps(1);
    match h.state().intents.last().cloned().expect("a move intent") {
        PickIntent::Move { point, .. } => assert_near_point(point, Point::new(0.375, 0.4525), "ArrowDown"),
        other => panic!("expected a move, got {other:?}"),
    }

    for _ in 0..7 {
        h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowLeft);
        h.run_steps(1);
    }
    match h.state().intents.last().cloned().expect("a clamped move") {
        PickIntent::Move { point, .. } => assert_near_point(point, Point::new(0.25, 0.4525), "clamped to the visible left edge"),
        other => panic!("expected a move, got {other:?}"),
    }

    h.key_press(Key::Enter);
    h.run_steps(1);
    match h.state().intents.last().cloned().expect("confirm intent") {
        PickIntent::Confirm { photo, picker, point } => {
            assert_eq!((photo, picker), (PHOTO, Picker::WhiteBalance));
            assert_near_point(point, Point::new(0.25, 0.4525), "keyboard pick");
        }
        other => panic!("expected a pick, got {other:?}"),
    }
    assert!(h.state().picker.is_none(), "a confirm ends the picker");
    assert_eq!(focus_calls.get(), 1, "focus returns once the picker has ended");
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(button_id));

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert_eq!(focus_calls.get(), 1, "{pass:?} restored focus");
        assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(button_id), "{pass:?} moved focus");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert_eq!(focus_calls.get(), 1, "focus returns to the button that armed the picker");
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(button_id));
}

#[test]
fn point_picker_keeps_sizing_and_measurement_passes_pure() {
    use lightcraft_workspace_ui::detail::point_pick as view;

    let visible = Rect::from_min_max(pos2(220.0, 120.0), pos2(580.0, 380.0));
    let state = sample_map(visible);
    let mut h = pick_harness(state);
    h.run_steps(2);
    let cursor_id = view::cursor_id(view::CURSOR_KEY);
    h.ctx.memory_mut(|memory| memory.request_focus(cursor_id));
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
    h.run_steps(1);
    assert!(matches!(h.state().intents.last(), Some(PickIntent::Move { .. })));
    h.state_mut().intents.clear();
    let before = h.state().probe.rect("canvasHandle:pick").center();

    for pass in [Pass::Sizing, Pass::Measure] {
        h.ctx.memory_mut(|memory| memory.request_focus(cursor_id));
        h.run_steps(2);
        assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(cursor_id), "{pass:?} precondition");
        h.state_mut().pass = pass;
        h.state_mut().forget = true;
        h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowLeft);
        h.key_press(Key::Enter);
        h.run_steps(1);
        let state = h.state();
        assert!(state.intents.is_empty(), "{pass:?} emitted {:?}", state.intents);
        assert!(state.picker.is_some(), "{pass:?} confirmed the pick");
        assert!(state.probe.rects.is_empty() && state.probe.hits.is_empty(), "{pass:?} published cursor targets");
        assert_eq!(state.probe.focus_before, state.probe.focus_after, "{pass:?} changed focus");
        assert_eq!(state.probe.repaint_before, state.probe.repaint_after, "{pass:?} requested repaint");
        h.state_mut().pass = Pass::Real;
        h.ctx.memory_mut(|memory| memory.request_focus(cursor_id));
        h.run_steps(2);
        let state = h.state();
        assert!(state.intents.is_empty(), "{pass:?} moved or sampled the cursor: {:?}", state.intents);
        assert!((state.probe.rect("canvasHandle:pick").center() - before).length() < 0.5, "{pass:?} moved the drawn cursor");
    }

    h.key_press(Key::Enter);
    h.run_steps(1);
    match h.state().intents.last().cloned().expect("a pick after measurement") {
        PickIntent::Confirm { point, .. } => {
            assert_near_point(point, Point::new(0.375, 0.45), "measuring passes preserved the cursor position");
        }
        other => panic!("expected a pick, got {other:?}"),
    }
}
