//! Independent Detail canvas coverage: crop, Guided Upright, Info/Focus, Point Pick and pass purity.
use std::{cell::Cell, rc::Rc};

use super::import_forms::setup;
use egui::{Color32, Event, Id, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{
    Flag, PhotoRef,
    crop::{CropGeometry, CropOverlay, CropStyle},
    detail::{
        Bounds, InteractionOwner, Point, ScreenPoint,
        brush::{BrushGesture, BrushKind, Intent as BrushIntent, WheelDelta, WheelSnapshot, WheelSpot},
        crop::{CropSnapshot, CropTool, Guide, GuideHit},
        info::{InfoSnapshot, InfoState, Intent as InfoIntent},
        lens_blur::{BrushMode, BrushSnapshot, FocusEllipse, Handle, Intent as LensIntent, ShapeGesture, ShapeSnapshot},
        masks::{
            EditableShape, GradientGeometry, GradientKind, Intent as MaskIntent, Mask, MaskBrush, MaskComponent, MaskDrag, MaskOp, MaskShape,
            MaskSnapshot, MaskView, Orientation, Region, RegionEdit, RegionKind, RegionSnapshot,
        },
        point_pick::{Intent as PickIntent, Picker},
        retouch::{Eye, EyeSnapshot, Intent as RetouchIntent, SPOT_BODIES, Spot, SpotBodies, SpotBody, SpotMode, SpotSnapshot},
    },
    dialogs::faces::{Editor, Setup},
    settings::{InfoOverlay, LoupeInfo},
    tool_overlay::Mode as OverlayMode,
};
use lightcraft_workspace_ui::detail::{
    BrushPainter, BrushPreview, CropProjection, DefaultCanvasKeys, Projection, brush as brush_view, lens_blur as lens_view, masks as mask_view,
    point_pick::{DefaultKeys, FocusHost},
    retouch as retouch_view,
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
    fn mask_screen(&self, point: Point) -> Pos2 {
        self.screen(Point::new(1.0 - point.x, point.y))
    }
    fn try_mask_screen(&self, point: Point) -> Option<Pos2> {
        Some(self.mask_screen(point))
    }
}

#[derive(Clone)]
struct WarpedMap {
    rect: Rect,
}

impl Projection for WarpedMap {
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
        self.norm(at)
    }
    fn mask_point(&self, at: Pos2) -> Point {
        let n = self.norm(at);
        Point::new(1.0 - n.x, n.y)
    }
    fn try_screen(&self, point: Point) -> Option<Pos2> {
        (0.2..=0.8).contains(&point.x).then(|| self.screen(point))
    }
    fn warped(&self) -> bool {
        true
    }
    fn mask_screen(&self, point: Point) -> Pos2 {
        self.screen(Point::new(1.0 - point.x, point.y))
    }
    fn try_mask_screen(&self, point: Point) -> Option<Pos2> {
        (0.2..=0.8).contains(&point.x).then(|| self.mask_screen(point))
    }
    fn mask_warped(&self) -> bool {
        true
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

fn run_input(
    ctx: &egui::Context,
    pass: Pass,
    size: Vec2,
    time: Option<f64>,
    events: Vec<Event>,
    mut draw: impl FnMut(&mut Ui),
) -> (egui::FullOutput, Probe) {
    use lightcraft_workspace_ui::registry;
    let _ = registry::take_registries(ctx);
    let mut probe = Probe::default();
    let mut input = raw_size(size);
    input.time = time;
    input.events = events;
    let mut out = ctx.run_ui(input, |ui| {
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

fn run_raw(ctx: &egui::Context, pass: Pass, size: Vec2, draw: impl FnMut(&mut Ui)) -> (egui::FullOutput, Probe) {
    run_input(ctx, pass, size, None, Vec::new(), draw)
}

fn run_events(ctx: &egui::Context, pass: Pass, size: Vec2, events: Vec<Event>, draw: impl FnMut(&mut Ui)) -> (egui::FullOutput, Probe) {
    run_input(ctx, pass, size, None, events, draw)
}

fn pointer_moved(at: Pos2) -> Vec<Event> {
    vec![Event::PointerMoved(at)]
}

fn pointer_button(at: Pos2, pressed: bool) -> Vec<Event> {
    vec![Event::PointerMoved(at), Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]
}

fn has_fill_color(shape: &egui::Shape, color: Color32) -> bool {
    match shape {
        egui::Shape::Circle(circle) if circle.fill == color => true,
        egui::Shape::Vec(shapes) => shapes.iter().any(|shape| has_fill_color(shape, color)),
        _ => false,
    }
}

fn has_stroke_color(shape: &egui::Shape, color: Color32, width: f32) -> bool {
    let same = |stroke: &egui::Stroke| stroke.color == color && (stroke.width - width).abs() < 1e-3;
    match shape {
        egui::Shape::Circle(circle) if same(&circle.stroke) => true,
        egui::Shape::Ellipse(ellipse) if same(&ellipse.stroke) => true,
        egui::Shape::LineSegment { stroke, .. } if same(stroke) => true,
        egui::Shape::Vec(shapes) => shapes.iter().any(|shape| has_stroke_color(shape, color, width)),
        _ => false,
    }
}

fn has_ellipse(shape: &egui::Shape) -> bool {
    match shape {
        egui::Shape::Ellipse(_) => true,
        egui::Shape::Vec(shapes) => shapes.iter().any(has_ellipse),
        _ => false,
    }
}

fn has_closed_path(shape: &egui::Shape) -> bool {
    match shape {
        egui::Shape::Path(path) => path.closed && path.points.len() >= 3,
        egui::Shape::Vec(shapes) => shapes.iter().any(has_closed_path),
        _ => false,
    }
}

#[derive(Clone, Debug)]
struct StoredPaint {
    radius: f32,
    hard: f32,
    flow: f32,
    density: f32,
    color: [u8; 3],
    opacity: f32,
    points: Vec<Pos2>,
    pressure: Vec<f32>,
}

#[derive(Default)]
struct RecordingPainter {
    paints: Vec<StoredPaint>,
    clears: usize,
}

impl BrushPainter for RecordingPainter {
    fn paint(&mut self, _ui: &Ui, _painter: &egui::Painter, preview: BrushPreview<'_>) {
        self.paints.push(StoredPaint {
            radius: preview.radius,
            hard: preview.hard,
            flow: preview.flow,
            density: preview.density,
            color: preview.color,
            opacity: preview.opacity,
            points: preview.points.to_vec(),
            pressure: preview.pressure.to_vec(),
        });
    }

    fn clear(&mut self) {
        self.clears += 1;
    }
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

// ------------------------------------------------------------------------ detail canvas overlays: regions & masks

fn region_snapshot() -> RegionSnapshot {
    RegionSnapshot {
        photo: PHOTO,
        library_generation: 77,
        revision: 4,
        orientation: Orientation::Normal,
        regions: vec![
            Region { rect: Bounds::new(0.2, 0.2, 0.45, 0.4), kind: RegionKind::Face, name: Some("Ana".into()), description: None },
            Region { rect: Bounds::new(0.32, 0.22, 0.56, 0.42), kind: RegionKind::Face, name: Some("Bea".into()), description: None },
            Region { rect: Bounds::new(0.65, 0.65, 0.8, 0.8), kind: RegionKind::Focus, name: None, description: Some("camera focus".into()) },
        ],
        focus_box: Some(Bounds::new(0.5, 0.5, 0.56, 0.56)),
        movable: true,
    }
}

struct RegionNames {
    calls: Rc<Cell<usize>>,
}

impl mask_view::NameEditorHost for RegionNames {
    fn edit(&mut self, _ctx: &egui::Context, request: mask_view::NameEditorRequest<'_>) -> Editor {
        self.calls.set(self.calls.get() + 1);
        *request.text = "Cara".into();
        *request.fresh = false;
        Editor::Submit("Cara".into())
    }
}

#[test]
fn region_overlay_lays_out_controls_labels_and_keeps_measure_passes_pure() {
    let ctx = context();
    let size = vec2(760.0, 540.0);
    let clip = Rect::from_min_size(Pos2::ZERO, size);
    let map = LinearMap { rect: Rect::from_min_size(pos2(40.0, 40.0), vec2(600.0, 400.0)) };
    let snapshot = region_snapshot();
    let view = mask_view::RegionView { snapshot: &snapshot, hints: None, people: &[], setup: Setup::Running };
    let calls = Rc::new(Cell::new(0));
    let mut names = RegionNames { calls: calls.clone() };
    let mut editing: Option<mask_view::NameEdit> = None;
    let mut edited = None;

    let (_, probe) = run_events(&ctx, Pass::Real, size, pointer_moved(pos2(200.0, 160.0)), |ui| {
        let p = ui.painter_at(clip);
        edited = mask_view::region_overlay(ui, &p, &map, &view, &mut editing, &mut names, &WORDS);
    });
    assert!(edited.is_none());
    for index in 0..3 {
        assert!(probe.has_rect(&format!("regionBody:{index}")), "body {index}");
        assert!(probe.has_hit(&format!("regionBody:{index}")), "body hit {index}");
    }
    for handle in 0..8 {
        assert!(probe.has_rect(&format!("regionHandle:0:{handle}")), "handle {handle}");
        assert!(probe.has_hit(&format!("regionHandle:0:{handle}")), "handle hit {handle}");
    }
    let remove = probe.rect("regionRemove:0");
    assert!(probe.has_hit("regionRemove:0"));
    assert!(clip.contains_rect(remove), "remove button stays inside the pane");
    for handle in 0..8 {
        assert!(!remove.intersects(probe.rect(&format!("regionHandle:0:{handle}"))), "remove button {remove:?} overlaps handle {handle}");
    }
    let labels = [probe.rect("regionLabel:0"), probe.rect("regionLabel:1")];
    assert!(!labels[0].intersects(labels[1]), "labels overlap: {labels:?}");
    assert!(labels.iter().all(|label| clip.contains_rect(*label)), "labels outside the pane: {labels:?}");
    assert!(probe.has_hit("regionLabel:0") && probe.has_hit("regionLabel:1"));
    assert!(!probe.has_rect("regionLabel:2"), "a focus region has no name editor");

    // Clicking the smart remove button reports the region edit.
    let at = remove.center();
    let mut run_frame = |events: Vec<Event>| {
        let mut out = None;
        let (_, probe) = run_events(&ctx, Pass::Real, size, events, |ui| {
            let p = ui.painter_at(clip);
            out = mask_view::region_overlay(ui, &p, &map, &view, &mut editing, &mut names, &WORDS);
        });
        (out, probe)
    };
    let (_, hovered) = run_frame(pointer_moved(at));
    assert!(hovered.has_rect("regionRemove:0"));
    run_frame(pointer_button(at, true));
    let (removed, _) = run_frame(pointer_button(at, false));
    assert_eq!(removed, Some(RegionEdit::Remove(0)));

    // The host's name editor callback only runs on the real pass.
    editing = Some(mask_view::NameEdit { photo: PHOTO.id, index: 0, text: "Ann".into(), fresh: true });
    let calls_before = calls.get();
    let mut named = None;
    let (_, _) = run_raw(&ctx, Pass::Real, size, |ui| {
        let p = ui.painter_at(clip);
        named = mask_view::region_overlay(ui, &p, &map, &view, &mut editing, &mut names, &WORDS);
    });
    assert_eq!(named, Some(RegionEdit::Name(0, "Cara".into())));
    assert_eq!(calls.get(), calls_before + 1);
    let editing_before = editing.clone();
    for pass in [Pass::Sizing, Pass::Measure] {
        let calls_before = calls.get();
        let mut result = None;
        let (_, probe) = run_raw(&ctx, pass, size, |ui| {
            let p = ui.painter_at(clip);
            result = mask_view::region_overlay(ui, &p, &map, &view, &mut editing, &mut names, &WORDS);
        });
        assert!(result.is_none(), "{pass:?} submitted a region edit");
        assert_eq!(calls.get(), calls_before, "{pass:?} called the name editor");
        assert_eq!(editing, editing_before, "{pass:?} mutated the open name editor");
        assert!(probe.rects.is_empty() && probe.hits.is_empty(), "{pass:?} published controls");
        assert_eq!(probe.focus_before, probe.focus_after, "{pass:?} changed focus");
        assert_eq!(probe.repaint_before, probe.repaint_after, "{pass:?} requested repaint");
    }
}

const OTHER_PHOTO: PhotoRef = PhotoRef { library: PHOTO.library, id: PHOTO.id + 1 };

#[derive(Default)]
struct MaskCalls {
    intents: Vec<MaskIntent>,
    focus: Vec<(u32, usize)>,
    hover: Vec<Option<u32>>,
    clear_tool_calls: usize,
    toasts: Vec<String>,
    current: Option<EditableShape>,
    on_photo: Option<bool>,
    created: Option<(u32, usize, EditableShape)>,
}

struct MaskRecorder<'a> {
    calls: &'a mut MaskCalls,
}

impl mask_view::Host for MaskRecorder<'_> {
    fn apply(&mut self, intent: &MaskIntent) -> Result<mask_view::Applied, String> {
        self.calls.intents.push(intent.clone());
        Ok(match intent {
            MaskIntent::BeginInteraction { .. } => mask_view::Applied::Interaction(Some(InteractionOwner { photo: intent.photo(), serial: 101 })),
            _ => mask_view::Applied::Done,
        })
    }

    fn current_shape(&self, photo: PhotoRef, _mask: u32, _component: usize) -> Option<EditableShape> {
        (photo == PHOTO).then(|| self.calls.current.clone()).flatten()
    }

    fn current_on_photo(&self, photo: PhotoRef, _mask: u32) -> Option<bool> {
        (photo == PHOTO).then_some(self.calls.on_photo).flatten()
    }

    fn created_component(&self, photo: PhotoRef) -> Option<(u32, usize, EditableShape)> {
        (photo == PHOTO).then(|| self.calls.created.clone()).flatten()
    }

    fn focus_component(&mut self, mask: u32, component: usize) {
        self.calls.focus.push((mask, component));
    }

    fn hover_mask(&mut self, mask: Option<u32>) {
        self.calls.hover.push(mask);
    }

    fn clear_tool(&mut self) {
        self.calls.clear_tool_calls += 1;
    }

    fn toast(&mut self, _ctx: &egui::Context, message: &str) {
        self.calls.toasts.push(message.to_owned());
    }

    fn toast_error(&mut self, _ctx: &egui::Context, message: &str) {
        self.calls.toasts.push(message.to_owned());
    }
}

fn mixed_mask_snapshot(on_photo: bool, rx: f64) -> MaskSnapshot {
    MaskSnapshot {
        photo: PHOTO,
        library_generation: PHOTO.library,
        revision: 6,
        active: Some(3),
        masks: vec![Mask {
            id: 3,
            name: "Subject".into(),
            visible: true,
            invert: false,
            on_photo,
            components: vec![
                MaskComponent {
                    name: Some("Radial".into()),
                    op: MaskOp::Add,
                    invert: false,
                    shape: MaskShape::Radial { center: Point::new(0.5, 0.5), rx, ry: 0.15, angle: 20.0, feather: 50.0, invert: false },
                },
                MaskComponent {
                    name: Some("Object".into()),
                    op: MaskOp::Add,
                    invert: false,
                    shape: MaskShape::Object {
                        bounds: Some(Bounds::new(0.15, 0.15, 0.85, 0.85)),
                        hint: vec![Point::new(0.15, 0.2)],
                        exclude: vec![Point::new(0.85, 0.2)],
                        seg: None,
                    },
                },
            ],
        }],
        pending: None,
    }
}

#[derive(Clone, Copy)]
struct MaskFrame<'a> {
    projection: &'a dyn Projection,
    clip: Rect,
}

fn paint_mask(
    ui: &mut Ui,
    mask_frame: MaskFrame<'_>,
    snapshot: &MaskSnapshot,
    view: &MaskView<'_>,
    gesture: &mut Option<mask_view::Gesture>,
    painter: &mut dyn BrushPainter,
    host: &mut dyn mask_view::Host,
) {
    let response = ui.interact(mask_frame.projection.rect(), Id::unique("detail-mask-canvas"), Sense::click_and_drag());
    let mut keys = DefaultCanvasKeys;
    let mut canvas = mask_view::Canvas {
        ui,
        resp: &response,
        projection: mask_frame.projection,
        snapshot,
        view,
        clip: mask_frame.clip,
        gesture,
        painter,
        host,
        keys: &mut keys,
        words: &WORDS,
    };
    mask_view::mask_overlay(&mut canvas);
}

#[test]
fn mask_overlay_paints_warped_handles_sam_marks_and_keeps_measure_passes_pure() {
    let ctx = context();
    let size = vec2(760.0, 540.0);
    let clip = Rect::from_min_size(Pos2::ZERO, size);
    let map = WarpedMap { rect: Rect::from_min_size(pos2(40.0, 40.0), vec2(600.0, 400.0)) };
    let mask_frame = MaskFrame { projection: &map, clip };
    let snapshot = mixed_mask_snapshot(true, 0.35);
    let view = MaskView {
        tool: "",
        mask_pins: true,
        mask_overlay_all: true,
        tool_overlay: OverlayMode::Always,
        pins_live: true,
        adjusting: false,
        workflow_active: false,
        component_preview: None,
        focused_component: None,
        tint: None,
        brush: MaskBrush::default(),
    };
    let mut calls = MaskCalls::default();
    let mut gesture = None;
    let mut painter = RecordingPainter::default();
    let (out, probe) = run_events(&ctx, Pass::Real, size, pointer_moved(pos2(340.0, 240.0)), |ui| {
        let mut host = MaskRecorder { calls: &mut calls };
        paint_mask(ui, mask_frame, &snapshot, &view, &mut gesture, &mut painter, &mut host);
    });
    assert!(calls.intents.is_empty(), "a hover selects nothing");
    for id in ["maskPin:3:0", "maskPin:3:1", "maskHandle:3:0:2", "maskHandle:3:0:4"] {
        assert!(probe.has_rect(id), "missing {id}");
        assert!(probe.has_hit(id), "missing hit {id}");
    }
    for cut in ["maskHandle:3:0:1", "maskHandle:3:0:3", "maskHandle:3:0:5"] {
        assert!(!probe.has_rect(cut), "{cut} is outside the warp domain");
    }
    assert!(out.shapes.iter().any(|c| has_fill_color(&c.shape, Color32::from_rgb(40, 200, 90))), "green SAM hint");
    assert!(out.shapes.iter().any(|c| has_fill_color(&c.shape, Color32::from_rgb(230, 60, 60))), "red SAM exclusion");

    let projected = lightcraft_workspace_ui::detail::mask_projection(&map, true);
    let outline = mask_view::radial_outline(&projected, Point::new(0.5, 0.5), 0.35, 0.15, 20.0);
    assert!(!outline.is_empty());
    assert!(outline.iter().map(Vec::len).sum::<usize>() < 96, "the warp cuts the outline instead of joining folds");
    assert!(outline.iter().flatten().all(|q| map.rect.expand(1.0).contains(*q)));
    let guide = mask_view::linear_guide(&projected, Point::new(0.3, 0.2), Point::new(0.7, 0.8), Point::new(0.3, 0.2));
    assert!(!guide.is_empty(), "the warped linear guide still maps onto the pane");
    let warp_x = map.rect.left() + 0.2 * map.rect.width()..=map.rect.right() - 0.2 * map.rect.width();
    assert!(guide.iter().flatten().all(|q| warp_x.contains(&q.x)), "guide samples use only the warp's inverse domain");

    let stale = mask_view::Gesture::Handle(MaskDrag {
        photo: OTHER_PHOTO,
        mask: 3,
        component: 0,
        handle: 0,
        original: EditableShape::Radial { center: Point::new(0.5, 0.5), rx: 0.2, ry: 0.15, angle: 20.0, feather: 50.0, invert: false },
        owner: None,
    });
    gesture = Some(stale.clone());
    for pass in [Pass::Sizing, Pass::Measure] {
        let before = calls.intents.len();
        let (out, probe) = run_events(&ctx, pass, size, pointer_moved(pos2(340.0, 240.0)), |ui| {
            let mut host = MaskRecorder { calls: &mut calls };
            paint_mask(ui, mask_frame, &snapshot, &view, &mut gesture, &mut painter, &mut host);
        });
        assert_eq!(calls.intents.len(), before, "{pass:?} applied an intent");
        assert!(probe.rects.is_empty() && probe.hits.is_empty(), "{pass:?} published controls or hits");
        assert_eq!(probe.focus_before, probe.focus_after, "{pass:?} changed focus");
        assert_eq!(probe.repaint_before, probe.repaint_after, "{pass:?} requested repaint");
        assert_eq!(gesture, Some(stale.clone()), "{pass:?} mutated the gesture");
        if pass == Pass::Measure {
            assert!(out.shapes.iter().any(|c| has_fill_color(&c.shape, Color32::from_rgb(40, 200, 90))), "measure still paints marks");
        }
    }
    assert!(calls.focus.is_empty() && calls.hover.is_empty() && calls.clear_tool_calls == 0 && calls.toasts.is_empty());
    let _ = run_raw(&ctx, Pass::Real, size, |ui| {
        let mut host = MaskRecorder { calls: &mut calls };
        paint_mask(ui, mask_frame, &snapshot, &view, &mut gesture, &mut painter, &mut host);
    });
    assert_eq!(gesture, None, "the real pass drops a gesture from another photo");
}

#[test]
fn mask_overlay_drags_handles_and_dispatches_color_range_object_and_brush_intents() {
    let size = vec2(760.0, 540.0);
    let clip = Rect::from_min_size(Pos2::ZERO, size);
    let map = LinearMap { rect: Rect::from_min_size(pos2(40.0, 40.0), vec2(600.0, 400.0)) };
    let mask_frame = MaskFrame { projection: &map, clip };
    let radial = EditableShape::Radial { center: Point::new(0.5, 0.5), rx: 0.2, ry: 0.15, angle: 20.0, feather: 50.0, invert: false };
    let snapshot = mixed_mask_snapshot(false, 0.2);
    let mut calls = MaskCalls { current: Some(radial.clone()), on_photo: Some(false), ..Default::default() };
    let mut gesture = None;
    let mut painter = RecordingPainter::default();
    let view = MaskView {
        tool: "",
        mask_pins: true,
        mask_overlay_all: false,
        tool_overlay: OverlayMode::Always,
        pins_live: true,
        adjusting: false,
        workflow_active: false,
        component_preview: None,
        focused_component: None,
        tint: None,
        brush: MaskBrush::default(),
    };

    let ctx = context();
    let (_, probe) = run_raw(&ctx, Pass::Real, size, |ui| {
        let mut host = MaskRecorder { calls: &mut calls };
        paint_mask(ui, mask_frame, &snapshot, &view, &mut gesture, &mut painter, &mut host);
    });
    let start = probe.rect("maskHandle:3:0:1").center();
    let moved = start + vec2(40.0, 10.0);
    for events in [pointer_moved(start), pointer_button(start, true), pointer_moved(moved), pointer_moved(moved + vec2(4.0, 2.0))] {
        let _ = run_events(&ctx, Pass::Real, size, events, |ui| {
            let mut host = MaskRecorder { calls: &mut calls };
            paint_mask(ui, mask_frame, &snapshot, &view, &mut gesture, &mut painter, &mut host);
        });
    }
    let _ = run_events(&ctx, Pass::Real, size, pointer_button(moved + vec2(4.0, 2.0), false), |ui| {
        let mut host = MaskRecorder { calls: &mut calls };
        paint_mask(ui, mask_frame, &snapshot, &view, &mut gesture, &mut painter, &mut host);
    });
    assert!(matches!(calls.intents.first(), Some(MaskIntent::BeginInteraction { photo, .. }) if *photo == PHOTO));
    let updated = calls
        .intents
        .iter()
        .find_map(|intent| match intent {
            MaskIntent::UpdateShape { shape: EditableShape::Radial { rx, .. }, owner, .. } => Some((*rx, *owner)),
            _ => None,
        })
        .expect("a radial handle update");
    assert!((updated.0 - 0.2).abs() > 1e-4, "the dragged radius changed");
    assert!(updated.1.is_some(), "the update carries the interaction owner");
    assert!(calls.intents.iter().any(|intent| matches!(intent, MaskIntent::EndInteraction { photo, owner: Some(_) } if *photo == PHOTO)));

    calls.intents.clear();
    let ctx = context();
    let color_view = MaskView { tool: "colorRange", focused_component: Some(0), ..view };
    let at = pos2(220.0, 180.0);
    for events in [pointer_moved(at), pointer_button(at, true), pointer_button(at, false)] {
        let _ = run_events(&ctx, Pass::Real, size, events, |ui| {
            let mut host = MaskRecorder { calls: &mut calls };
            paint_mask(ui, mask_frame, &snapshot, &color_view, &mut gesture, &mut painter, &mut host);
        });
    }
    assert!(calls.intents.iter().any(|intent| matches!(
        intent,
        MaskIntent::SampleColor { photo: p, mask: Some(3), component: Some(0), point, add: false }
            if *p == PHOTO && (point.x - map.norm(at).x).abs() < 1e-6 && (point.y - map.norm(at).y).abs() < 1e-6
    )));

    calls.intents.clear();
    let ctx = context();
    let object_view = MaskView { tool: "object", focused_component: None, ..view };
    let click = pos2(260.0, 230.0);
    for events in [pointer_moved(click), pointer_button(click, true), pointer_button(click, false)] {
        let _ = run_events(&ctx, Pass::Real, size, events, |ui| {
            let mut host = MaskRecorder { calls: &mut calls };
            paint_mask(ui, mask_frame, &snapshot, &object_view, &mut gesture, &mut painter, &mut host);
        });
    }
    assert!(calls.intents.iter().any(|intent| matches!(
        intent,
        MaskIntent::ObjectPoint { photo: p, mask: Some(3), point, exclude: false }
            if *p == PHOTO && (point.x - map.norm(click).x).abs() < 1e-6 && (point.y - map.norm(click).y).abs() < 1e-6
    )));

    calls.intents.clear();
    let ctx = context();
    let (from, to) = (pos2(120.0, 120.0), pos2(300.0, 260.0));
    for events in [pointer_moved(from), pointer_button(from, true), pointer_moved(to), pointer_moved(to + vec2(2.0, 1.0))] {
        let _ = run_events(&ctx, Pass::Real, size, events, |ui| {
            let mut host = MaskRecorder { calls: &mut calls };
            paint_mask(ui, mask_frame, &snapshot, &object_view, &mut gesture, &mut painter, &mut host);
        });
    }
    let _ = run_events(&ctx, Pass::Real, size, pointer_button(to + vec2(2.0, 1.0), false), |ui| {
        let mut host = MaskRecorder { calls: &mut calls };
        paint_mask(ui, mask_frame, &snapshot, &object_view, &mut gesture, &mut painter, &mut host);
    });
    assert!(calls.intents.iter().any(|intent| matches!(
        intent,
        MaskIntent::ObjectBox { photo: p, mask: Some(3), bounds, .. }
            if *p == PHOTO && bounds.finite() && bounds.x0 < bounds.x1 && bounds.y0 < bounds.y1
    )));

    calls.intents.clear();
    let brush_snapshot =
        MaskSnapshot { photo: PHOTO, library_generation: PHOTO.library, revision: 7, active: None, masks: Vec::new(), pending: None };
    let brush_view = MaskView {
        tool: "brush",
        mask_pins: false,
        mask_overlay_all: false,
        tool_overlay: OverlayMode::Auto,
        pins_live: true,
        adjusting: false,
        workflow_active: false,
        component_preview: None,
        focused_component: None,
        tint: Some(([36, 180, 230], 0.45)),
        brush: MaskBrush { size: 0.05, feather: 40.0, flow: 80.0, density: 70.0, ..MaskBrush::default() },
    };
    let tint = (36, 180, 230);
    let mut brush_gesture = None;
    let ctx = context();
    let (from, mid, to) = (pos2(180.0, 180.0), pos2(220.0, 200.0), pos2(260.0, 210.0));
    for events in [pointer_moved(from), pointer_button(from, true), pointer_moved(mid)] {
        let _ = run_events(&ctx, Pass::Real, size, events, |ui| {
            let mut host = MaskRecorder { calls: &mut calls };
            paint_mask(ui, mask_frame, &brush_snapshot, &brush_view, &mut brush_gesture, &mut painter, &mut host);
        });
    }
    let paint = painter.paints.last().expect("the tinted stroke preview");
    assert!((paint.radius - 30.0).abs() < 1e-3 && paint.color == [tint.0, tint.1, tint.2] && (paint.opacity - 0.45).abs() < 1e-6);
    assert!(!paint.points.is_empty() && paint.pressure.is_empty(), "a mouse stroke records points without pen pressure");
    let (out, _) = run_events(&ctx, Pass::Real, size, pointer_moved(to), |ui| {
        let mut host = MaskRecorder { calls: &mut calls };
        paint_mask(ui, mask_frame, &brush_snapshot, &brush_view, &mut brush_gesture, &mut painter, &mut host);
    });
    assert!(out.shapes.iter().any(|c| has_stroke_color(&c.shape, Color32::WHITE, 1.0)), "the brush cursor circle");
    let _ = run_events(&ctx, Pass::Real, size, pointer_button(to, false), |ui| {
        let mut host = MaskRecorder { calls: &mut calls };
        paint_mask(ui, mask_frame, &brush_snapshot, &brush_view, &mut brush_gesture, &mut painter, &mut host);
    });
    let stroke = calls
        .intents
        .iter()
        .find_map(|intent| match intent {
            MaskIntent::BrushStroke { photo, stroke, continue_stroke: false, .. } if *photo == PHOTO => Some(stroke),
            _ => None,
        })
        .expect("a committed brush stroke");
    assert!(stroke.points.len() >= 2 && stroke.size == 0.05 && stroke.feather == 40.0 && stroke.density == 70.0);

    let before = calls.intents.len();
    brush_gesture = Some(mask_view::Gesture::Brush(mask_view::BrushState {
        photo: OTHER_PHOTO,
        points: vec![Point::new(0.4, 0.4), Point::new(0.5, 0.5)],
        pressure: vec![1.0, 1.0],
        live: None,
        owner: None,
    }));
    let _ = run_raw(&ctx, Pass::Real, size, |ui| {
        let mut host = MaskRecorder { calls: &mut calls };
        paint_mask(ui, mask_frame, &brush_snapshot, &brush_view, &mut brush_gesture, &mut painter, &mut host);
    });
    assert_eq!(brush_gesture, None, "the real pass drops another photo's brush gesture");
    assert_eq!(calls.intents.len(), before);

    for pass in [Pass::Sizing, Pass::Measure] {
        brush_gesture = Some(mask_view::Gesture::Brush(mask_view::BrushState {
            photo: PHOTO,
            points: vec![Point::new(0.4, 0.4), Point::new(0.5, 0.5)],
            pressure: vec![1.0, 1.0],
            live: None,
            owner: None,
        }));
        painter.paints.clear();
        let before = calls.intents.len();
        let (_, probe) = run_events(&ctx, pass, size, pointer_moved(mid), |ui| {
            let mut host = MaskRecorder { calls: &mut calls };
            paint_mask(ui, mask_frame, &brush_snapshot, &brush_view, &mut brush_gesture, &mut painter, &mut host);
        });
        assert_eq!(calls.intents.len(), before, "{pass:?} applied a brush intent");
        assert!(painter.paints.is_empty(), "{pass:?} invoked the live painter");
        assert!(probe.rects.is_empty() && probe.hits.is_empty(), "{pass:?} published targets");
        assert_eq!(probe.focus_before, probe.focus_after, "{pass:?} changed focus");
        assert_eq!(probe.repaint_before, probe.repaint_after, "{pass:?} requested repaint");
        assert!(brush_gesture.is_some(), "{pass:?} dropped the gesture");
    }
}

#[test]
fn mask_overlay_gradient_drag_places_a_shape_and_ends_the_interaction() {
    let ctx = context();
    let size = vec2(760.0, 540.0);
    let clip = Rect::from_min_size(Pos2::ZERO, size);
    let map = LinearMap { rect: Rect::from_min_size(pos2(40.0, 40.0), vec2(600.0, 400.0)) };
    let mask_frame = MaskFrame { projection: &map, clip };
    let snapshot = mixed_mask_snapshot(false, 0.2);
    let created = EditableShape::Radial { center: Point::new(0.4, 0.4), rx: 0.25, ry: 0.18, angle: 0.0, feather: 50.0, invert: false };
    let mut calls = MaskCalls { created: Some((3, 1, created)), on_photo: Some(false), ..Default::default() };
    let mut gesture = None;
    let mut painter = RecordingPainter::default();
    let mut tool = "draw:radial";
    let start = pos2(200.0, 170.0);
    let end = pos2(290.0, 230.0);
    let mut frame = |ctx: &egui::Context, events: Vec<Event>, tool: &str, calls: &mut MaskCalls, gesture: &mut Option<mask_view::Gesture>| {
        let view = MaskView {
            tool,
            mask_pins: true,
            mask_overlay_all: false,
            tool_overlay: OverlayMode::Always,
            pins_live: true,
            adjusting: false,
            workflow_active: true,
            component_preview: None,
            focused_component: Some(0),
            tint: None,
            brush: MaskBrush::default(),
        };
        run_events(ctx, Pass::Real, size, events, |ui| {
            let mut host = MaskRecorder { calls };
            paint_mask(ui, mask_frame, &snapshot, &view, gesture, &mut painter, &mut host);
        });
    };
    frame(&ctx, pointer_moved(start), tool, &mut calls, &mut gesture);
    frame(&ctx, pointer_button(start, true), tool, &mut calls, &mut gesture);
    frame(&ctx, pointer_moved(end), tool, &mut calls, &mut gesture);
    assert_eq!(calls.clear_tool_calls, 1);
    let placed = calls
        .intents
        .iter()
        .find_map(|intent| match intent {
            MaskIntent::DrawGradient {
                photo,
                kind: GradientKind::Radial,
                op: None,
                geometry: Some(GradientGeometry::Radial { center, rx, ry }),
                owner,
                ..
            } if *photo == PHOTO => Some((*center, *rx, *ry, *owner)),
            _ => None,
        })
        .expect("a radial gradient placement");
    assert!(placed.1 > 0.0 && placed.2 > 0.0 && placed.3.is_some());
    assert!(matches!(gesture, Some(mask_view::Gesture::Handle(ref drag)) if drag.handle == 6 && drag.photo == PHOTO));
    tool = "";
    frame(&ctx, pointer_button(end, false), tool, &mut calls, &mut gesture);
    assert!(calls.intents.iter().any(|intent| matches!(intent, MaskIntent::EndInteraction { photo, owner: Some(_) } if *photo == PHOTO)));
    assert_eq!(gesture, None);
}

#[derive(Default)]
struct RetouchCalls {
    intents: Vec<RetouchIntent>,
    errors: Vec<String>,
}

struct RetouchRecorder<'a> {
    calls: &'a mut RetouchCalls,
}

impl retouch_view::Host for RetouchRecorder<'_> {
    fn apply(&mut self, intent: &RetouchIntent) -> Result<retouch_view::Applied, String> {
        self.calls.intents.push(intent.clone());
        Ok(match intent {
            RetouchIntent::BeginSpotEdit { .. } | RetouchIntent::BeginEyeEdit { .. } => {
                retouch_view::Applied::Interaction(Some(InteractionOwner { photo: intent.photo(), serial: 202 }))
            }
            _ => retouch_view::Applied::Done,
        })
    }

    fn toast_error(&mut self, message: &str) {
        self.calls.errors.push(message.to_owned());
    }
}

fn paint_remove(
    ui: &mut Ui,
    projection: &dyn Projection,
    view: &retouch_view::SpotView<'_>,
    gesture: &mut Option<retouch_view::Gesture>,
    host: &mut dyn retouch_view::Host,
) {
    let response = ui.interact(projection.rect(), Id::unique("detail-remove-canvas"), Sense::click_and_drag());
    let mut keys = DefaultCanvasKeys;
    retouch_view::remove_overlay(ui, &response, projection, view, gesture, &mut retouch_view::RemoveContext { host, keys: &mut keys, text: &WORDS });
}

fn paint_eye(
    ui: &mut Ui,
    projection: &dyn Projection,
    snapshot: &EyeSnapshot,
    gesture: &mut Option<retouch_view::EyeGesture>,
    host: &mut dyn retouch_view::Host,
) {
    let response = ui.interact(projection.rect(), Id::unique("detail-eye-canvas"), Sense::click_and_drag());
    retouch_view::eye_overlay(ui, &response, projection, snapshot, gesture, host, &WORDS);
}

fn spot_snapshot() -> SpotSnapshot {
    SpotSnapshot {
        photo: PHOTO,
        library_generation: PHOTO.library,
        revision: 8,
        active: Some(0),
        spots: vec![Spot {
            mode: SpotMode::Heal,
            points: vec![Point::new(0.35, 0.4)],
            size: 0.05,
            feather: 40.0,
            opacity: 85.0,
            source_offset: Some(Point::new(0.2, 0.1)),
            auto_source: None,
        }],
    }
}

#[test]
fn remove_overlay_hits_spots_drags_source_and_target_paints_and_keeps_measure_passes_pure() {
    let ctx = context();
    let size = vec2(760.0, 540.0);
    let map = LinearMap { rect: Rect::from_min_size(pos2(40.0, 40.0), vec2(600.0, 400.0)) };
    let snapshot = spot_snapshot();
    let view = retouch_view::SpotView {
        snapshot: &snapshot,
        tool: "remove",
        tool_overlay: OverlayMode::Always,
        pins_live: true,
        brush_size: 0.05,
        brush_feather: 30.0,
        brush_opacity: 95.0,
        canvas: map.rect,
    };
    let target = map.screen(Point::new(0.35, 0.4));
    let source = map.screen(Point::new(0.55, 0.5));
    let mut calls = RetouchCalls::default();
    let mut gesture = None;
    let (out, probe) = run_events(&ctx, Pass::Real, size, pointer_moved(target), |ui| {
        let mut host = RetouchRecorder { calls: &mut calls };
        paint_remove(ui, &map, &view, &mut gesture, &mut host);
    });
    for id in ["spotPin:0", "spotSource:0"] {
        assert!(probe.has_rect(id), "missing {id}");
        assert!(probe.has_hit(id), "missing hit {id}");
    }
    assert!(out.shapes.iter().any(|c| has_stroke_color(&c.shape, Color32::from_black_alpha(110), 2.5)), "source-to-target arrow");
    assert!(out.shapes.iter().any(|c| has_stroke_color(&c.shape, Color32::from_white_alpha(200), 1.0)), "light arrow line");
    let bodies = ctx.data(|d| d.get_temp::<SpotBodies>(Id::unique(SPOT_BODIES))).expect("rendered spot bodies for hover and wheel");
    assert_eq!(bodies.photo, Some(PHOTO));
    assert_eq!(bodies.bodies.len(), 2);
    assert_eq!(
        lightcraft_workspace_api::detail::retouch::spot_under(&bodies.bodies, bodies.active, ScreenPoint::new(target.x, target.y))
            .map(|(i, source, _)| (i, source)),
        Some((0, false)),
        "the target pin is hit through the rendered spot bodies"
    );
    assert_eq!(
        lightcraft_workspace_api::detail::retouch::spot_under(&bodies.bodies, bodies.active, ScreenPoint::new(source.x, source.y))
            .map(|(i, source, _)| (i, source)),
        Some((0, true)),
        "the source is separately grabbable"
    );

    for (start, moved, source_drag) in [(target, target + vec2(40.0, 20.0), false), (source, source + vec2(-30.0, 15.0), true)] {
        calls.intents.clear();
        let ctx = context();
        let mut frames = vec![pointer_moved(start), pointer_button(start, true), pointer_moved(moved), pointer_moved(moved + vec2(3.0, 1.0))];
        for events in frames.drain(..) {
            let _ = run_events(&ctx, Pass::Real, size, events, |ui| {
                let mut host = RetouchRecorder { calls: &mut calls };
                paint_remove(ui, &map, &view, &mut gesture, &mut host);
            });
        }
        let _ = run_events(&ctx, Pass::Real, size, pointer_button(moved + vec2(3.0, 1.0), false), |ui| {
            let mut host = RetouchRecorder { calls: &mut calls };
            paint_remove(ui, &map, &view, &mut gesture, &mut host);
        });
        assert!(calls.intents.iter().any(|intent| matches!(intent, RetouchIntent::BeginSpotEdit { photo, index: 0 } if *photo == PHOTO)));
        let update = calls
            .intents
            .iter()
            .find_map(|intent| match intent {
                RetouchIntent::UpdateSpot { photo, owner: Some(owner), index: 0, update } if *photo == PHOTO => Some((*owner, update)),
                _ => None,
            })
            .expect("the dragged spot update");
        assert_eq!(update.0.photo, PHOTO);
        if source_drag {
            assert!(update.1.move_source.is_some_and(|(dx, dy)| dx != 0.0 && dy != 0.0));
        } else {
            assert!(update.1.move_by.is_some_and(|(dx, dy)| dx != 0.0 && dy != 0.0));
        }
        assert!(calls.intents.iter().any(|intent| matches!(intent, RetouchIntent::EndSpotEdit { photo, owner: Some(_) } if *photo == PHOTO)));
        assert_eq!(gesture, None);
    }

    let empty = SpotSnapshot { spots: Vec::new(), active: None, ..spot_snapshot() };
    let paint_view = retouch_view::SpotView { snapshot: &empty, tool: "heal", ..view };
    calls.intents.clear();
    let ctx = context();
    let (from, mid, to) = (pos2(180.0, 150.0), pos2(220.0, 160.0), pos2(260.0, 170.0));
    for events in [pointer_moved(from), pointer_button(from, true), pointer_moved(mid), pointer_moved(to)] {
        let _ = run_events(&ctx, Pass::Real, size, events, |ui| {
            let mut host = RetouchRecorder { calls: &mut calls };
            paint_remove(ui, &map, &paint_view, &mut gesture, &mut host);
        });
    }
    let _ = run_events(&ctx, Pass::Real, size, pointer_button(to, false), |ui| {
        let mut host = RetouchRecorder { calls: &mut calls };
        paint_remove(ui, &map, &paint_view, &mut gesture, &mut host);
    });
    let added = calls
        .intents
        .iter()
        .find_map(|intent| match intent {
            RetouchIntent::AddSpot { photo, mode, points, size, feather, opacity } if *photo == PHOTO => {
                Some((*mode, points, *size, *feather, *opacity))
            }
            _ => None,
        })
        .expect("a painted spot");
    assert_eq!(added.0, SpotMode::Heal);
    assert!(added.1.len() >= 2 && added.1.iter().all(|p| p.finite()));
    assert_eq!((added.2, added.3, added.4), (0.05, 30.0, 95.0));

    let live = retouch_view::Gesture::Paint { photo: PHOTO, points: vec![Point::new(0.4, 0.4), Point::new(0.5, 0.5)] };
    gesture = Some(live.clone());
    for pass in [Pass::Sizing, Pass::Measure] {
        let before = calls.intents.len();
        let (_, probe) = run_events(&ctx, pass, size, pointer_moved(pos2(260.0, 300.0)), |ui| {
            let mut host = RetouchRecorder { calls: &mut calls };
            paint_remove(ui, &map, &view, &mut gesture, &mut host);
        });
        assert_eq!(calls.intents.len(), before, "{pass:?} applied a spot intent");
        assert!(probe.rects.is_empty() && probe.hits.is_empty(), "{pass:?} published controls or hits");
        assert_eq!(probe.focus_before, probe.focus_after, "{pass:?} changed focus");
        assert_eq!(probe.repaint_before, probe.repaint_after, "{pass:?} requested repaint");
        assert_eq!(gesture, Some(live.clone()), "{pass:?} mutated the gesture");
    }
    gesture = Some(retouch_view::Gesture::Paint { photo: OTHER_PHOTO, points: vec![Point::new(0.3, 0.3)] });
    let _ = run_raw(&ctx, Pass::Real, size, |ui| {
        let mut host = RetouchRecorder { calls: &mut calls };
        paint_remove(ui, &map, &view, &mut gesture, &mut host);
    });
    assert_eq!(gesture, None, "a real pass drops another photo's spot gesture");
}

fn eye_snapshot() -> EyeSnapshot {
    EyeSnapshot {
        photo: PHOTO,
        library_generation: PHOTO.library,
        revision: 9,
        eyes: vec![
            Eye { center: Point::new(0.3, 0.4), rx: 0.05, ry: 0.03, pupil_size: 0.5, darken: 50.0, pet: false, catchlight: None },
            Eye { center: Point::new(0.65, 0.5), rx: 0.06, ry: 0.04, pupil_size: 0.4, darken: 40.0, pet: false, catchlight: None },
        ],
        selected: Some(0),
        pet: false,
    }
}

#[test]
fn eye_overlay_draws_pins_selects_drags_creates_and_keeps_measure_passes_pure() {
    let ctx = context();
    let size = vec2(760.0, 540.0);
    let map = LinearMap { rect: Rect::from_min_size(pos2(40.0, 40.0), vec2(600.0, 400.0)) };
    let snapshot = eye_snapshot();
    let eye0 = map.screen(snapshot.eyes[0].center);
    let eye1 = map.screen(snapshot.eyes[1].center);
    let mut calls = RetouchCalls::default();
    let mut gesture = None;
    let (out, probe) = run_events(&ctx, Pass::Real, size, pointer_moved(eye0), |ui| {
        let mut host = RetouchRecorder { calls: &mut calls };
        paint_eye(ui, &map, &snapshot, &mut gesture, &mut host);
    });
    for id in ["eyePin:0", "eyePin:1"] {
        assert!(probe.has_rect(id), "missing {id}");
        assert!(probe.has_hit(id), "missing hit {id}");
    }
    assert!(out.shapes.iter().any(|c| has_ellipse(&c.shape)), "the eye ellipses are painted");

    calls.intents.clear();
    for events in [pointer_moved(eye1), pointer_button(eye1, true), pointer_button(eye1, false)] {
        let _ = run_events(&ctx, Pass::Real, size, events, |ui| {
            let mut host = RetouchRecorder { calls: &mut calls };
            paint_eye(ui, &map, &snapshot, &mut gesture, &mut host);
        });
    }
    assert!(calls.intents.iter().any(|intent| matches!(intent, RetouchIntent::SelectEye { photo, index: 1 } if *photo == PHOTO)));

    calls.intents.clear();
    let ctx = context();
    let moved = eye1 + vec2(30.0, 20.0);
    for events in [pointer_moved(eye1), pointer_button(eye1, true), pointer_moved(moved), pointer_moved(moved + vec2(2.0, 1.0))] {
        let _ = run_events(&ctx, Pass::Real, size, events, |ui| {
            let mut host = RetouchRecorder { calls: &mut calls };
            paint_eye(ui, &map, &snapshot, &mut gesture, &mut host);
        });
    }
    let _ = run_events(&ctx, Pass::Real, size, pointer_button(moved + vec2(2.0, 1.0), false), |ui| {
        let mut host = RetouchRecorder { calls: &mut calls };
        paint_eye(ui, &map, &snapshot, &mut gesture, &mut host);
    });
    assert!(calls.intents.iter().any(|intent| matches!(intent, RetouchIntent::SelectEye { photo, index: 1 } if *photo == PHOTO)));
    assert!(calls.intents.iter().any(|intent| matches!(intent, RetouchIntent::BeginEyeEdit { photo, index: 1 } if *photo == PHOTO)));
    let moved_eye = calls
        .intents
        .iter()
        .find_map(|intent| match intent {
            RetouchIntent::MoveEye { photo, owner: Some(_), index: 1, center } if *photo == PHOTO => Some(*center),
            _ => None,
        })
        .expect("a moved red eye");
    assert!(moved_eye.finite() && (moved_eye.x - 0.65).abs() > 1e-4 && (moved_eye.y - 0.5).abs() > 1e-4);
    assert!(calls.intents.iter().any(|intent| matches!(intent, RetouchIntent::EndEyeEdit { photo, owner: Some(_) } if *photo == PHOTO)));
    assert_eq!(gesture, None);

    calls.intents.clear();
    let ctx = context();
    let (from, to) = (pos2(520.0, 150.0), pos2(590.0, 190.0));
    for events in [pointer_moved(from), pointer_button(from, true), pointer_moved(to), pointer_moved(to + vec2(2.0, 1.0))] {
        let _ = run_events(&ctx, Pass::Real, size, events, |ui| {
            let mut host = RetouchRecorder { calls: &mut calls };
            paint_eye(ui, &map, &snapshot, &mut gesture, &mut host);
        });
    }
    let _ = run_events(&ctx, Pass::Real, size, pointer_button(to + vec2(2.0, 1.0), false), |ui| {
        let mut host = RetouchRecorder { calls: &mut calls };
        paint_eye(ui, &map, &snapshot, &mut gesture, &mut host);
    });
    let added = calls
        .intents
        .iter()
        .find_map(|intent| match intent {
            RetouchIntent::AddEye { photo, center, rx, ry, pet } if *photo == PHOTO => Some((*center, *rx, *ry, *pet)),
            _ => None,
        })
        .expect("a newly drawn red eye");
    assert!(added.0.finite() && added.1 > 0.002 && added.2 > 0.002 && !added.3);
    assert_eq!(gesture, None);

    let live = retouch_view::EyeGesture::Draw { photo: PHOTO, a: Point::new(0.4, 0.4) };
    gesture = Some(live);
    for pass in [Pass::Sizing, Pass::Measure] {
        let before = calls.intents.len();
        let (_, probe) = run_events(&ctx, pass, size, pointer_moved(pos2(520.0, 150.0)), |ui| {
            let mut host = RetouchRecorder { calls: &mut calls };
            paint_eye(ui, &map, &snapshot, &mut gesture, &mut host);
        });
        assert_eq!(calls.intents.len(), before, "{pass:?} applied a red eye intent");
        assert!(probe.rects.is_empty() && probe.hits.is_empty(), "{pass:?} published pin targets");
        assert_eq!(probe.focus_before, probe.focus_after, "{pass:?} changed focus");
        assert_eq!(probe.repaint_before, probe.repaint_after, "{pass:?} requested repaint");
        assert_eq!(gesture, Some(live), "{pass:?} mutated the eye gesture");
    }
    gesture = Some(retouch_view::EyeGesture::Move { photo: OTHER_PHOTO, index: 0, owner: None });
    let _ = run_raw(&ctx, Pass::Real, size, |ui| {
        let mut host = RetouchRecorder { calls: &mut calls };
        paint_eye(ui, &map, &snapshot, &mut gesture, &mut host);
    });
    assert_eq!(gesture, None, "a real pass drops another photo's red eye gesture");
    assert!(calls.errors.is_empty());
}

#[derive(Default)]
struct LensCalls {
    intents: Vec<LensIntent>,
    toasts: Vec<String>,
}

struct LensRecorder<'a> {
    calls: &'a mut LensCalls,
}

impl lens_view::Host for LensRecorder<'_> {
    fn apply(&mut self, intent: &LensIntent) -> Result<lens_view::Applied, String> {
        self.calls.intents.push(intent.clone());
        Ok(match intent {
            LensIntent::BeginShape { .. } => lens_view::Applied::Interaction(Some(InteractionOwner { photo: intent.photo(), serial: 303 })),
            _ => lens_view::Applied::Done,
        })
    }

    fn toast(&mut self, message: &str) {
        self.calls.toasts.push(message.to_owned());
    }
}

fn paint_lens_shape(
    ui: &mut Ui,
    projection: &dyn Projection,
    snapshot: &ShapeSnapshot,
    clip: Rect,
    gesture: &mut Option<ShapeGesture>,
    host: &mut dyn lens_view::Host,
) {
    let response = ui.interact(projection.rect(), Id::unique("detail-lens-shape-canvas"), Sense::click_and_drag());
    lens_view::shape_overlay(ui, &response, projection, snapshot, clip, gesture, host);
}

fn paint_lens_brush(
    ui: &mut Ui,
    projection: &dyn Projection,
    snapshot: &BrushSnapshot,
    clip: Rect,
    gesture: &mut Option<BrushGesture>,
    painter: &mut dyn BrushPainter,
    host: &mut dyn lens_view::Host,
) {
    let response = ui.interact(projection.rect(), Id::unique("detail-lens-brush-canvas"), Sense::click_and_drag());
    lens_view::brush_overlay(ui, &response, projection, lens_view::BrushOverlay { snapshot, clip, gesture, painter, host });
}

fn lens_area() -> FocusEllipse {
    FocusEllipse { center: Point::new(0.5, 0.5), rx: 0.2, ry: 0.15 }
}

fn lens_shape_snapshot() -> ShapeSnapshot {
    ShapeSnapshot { photo: PHOTO, library_generation: PHOTO.library, revision: 11, area: Some(lens_area()) }
}

fn lens_brush_snapshot(mode: BrushMode) -> BrushSnapshot {
    BrushSnapshot {
        photo: PHOTO,
        library_generation: PHOTO.library,
        revision: 11,
        mode,
        size: 0.05,
        feather: 40.0,
        flow: 80.0,
        amount: 70.0,
        auto_mask: false,
        pressure: true,
    }
}

#[test]
fn lens_blur_shape_overlay_hits_handles_updates_one_interaction_and_keeps_measure_passes_pure() {
    let ctx = context();
    let size = vec2(760.0, 540.0);
    let map = LinearMap { rect: Rect::from_min_size(pos2(40.0, 40.0), vec2(600.0, 400.0)) };
    let snapshot = lens_shape_snapshot();
    let clip = map.rect;
    let area = lens_area();
    let mut calls = LensCalls::default();
    let mut gesture = None;
    let (out, probe) = run_raw(&ctx, Pass::Real, size, |ui| {
        let mut host = LensRecorder { calls: &mut calls };
        paint_lens_shape(ui, &map, &snapshot, clip, &mut gesture, &mut host);
    });
    for name in ["center", "width", "height"] {
        let id = format!("lensBlurArea:{name}");
        assert!(probe.has_rect(&id), "missing {id}");
        assert!(probe.has_hit(&id), "missing hit {id}");
    }
    assert!(out.shapes.iter().any(|c| has_closed_path(&c.shape)), "the focus ellipse outline is painted");

    let width = lens_view::handle_position(area, &map, Handle::Width);
    let moved = width + vec2(45.0, 0.0);
    for events in [pointer_moved(width), pointer_button(width, true), pointer_moved(moved), pointer_moved(moved + vec2(3.0, 0.0))] {
        let _ = run_events(&ctx, Pass::Real, size, events, |ui| {
            let mut host = LensRecorder { calls: &mut calls };
            paint_lens_shape(ui, &map, &snapshot, clip, &mut gesture, &mut host);
        });
    }
    let _ = run_events(&ctx, Pass::Real, size, pointer_button(moved + vec2(3.0, 0.0), false), |ui| {
        let mut host = LensRecorder { calls: &mut calls };
        paint_lens_shape(ui, &map, &snapshot, clip, &mut gesture, &mut host);
    });
    assert!(matches!(calls.intents.first(), Some(LensIntent::BeginShape { photo }) if *photo == PHOTO));
    let widened = calls
        .intents
        .iter()
        .find_map(|intent| match intent {
            LensIntent::UpdateShape { photo, owner: Some(_), area } if *photo == PHOTO => Some(*area),
            _ => None,
        })
        .expect("a resized focus ellipse");
    assert!(widened.rx > area.rx && (widened.ry - area.ry).abs() < 1e-9);
    assert!(calls.intents.iter().any(|intent| matches!(intent, LensIntent::EndShape { photo, owner: Some(_) } if *photo == PHOTO)));
    assert_eq!(gesture, None);

    calls.intents.clear();
    let center = lens_view::handle_position(area, &map, Handle::Move);
    let now = center + vec2(24.0, 16.0);
    let ctx = context();
    for events in [pointer_moved(center), pointer_button(center, true), pointer_moved(now), pointer_moved(now + vec2(2.0, 1.0))] {
        let _ = run_events(&ctx, Pass::Real, size, events, |ui| {
            let mut host = LensRecorder { calls: &mut calls };
            paint_lens_shape(ui, &map, &snapshot, clip, &mut gesture, &mut host);
        });
    }
    let _ = run_events(&ctx, Pass::Real, size, pointer_button(now + vec2(2.0, 1.0), false), |ui| {
        let mut host = LensRecorder { calls: &mut calls };
        paint_lens_shape(ui, &map, &snapshot, clip, &mut gesture, &mut host);
    });
    let moved_area = calls
        .intents
        .iter()
        .find_map(|intent| match intent {
            LensIntent::UpdateShape { area, owner: Some(_), .. } => Some(*area),
            _ => None,
        })
        .expect("a moved focus ellipse");
    assert!(moved_area.center.x > area.center.x && moved_area.center.y > area.center.y);
    assert!((moved_area.rx - area.rx).abs() < 1e-9 && (moved_area.ry - area.ry).abs() < 1e-9);

    let live = ShapeGesture { photo: PHOTO, handle: Handle::Width, original: area, owner: Some(InteractionOwner { photo: PHOTO, serial: 303 }) };
    gesture = Some(live);
    for pass in [Pass::Sizing, Pass::Measure] {
        let before = calls.intents.len();
        let (_, probe) = run_events(&ctx, pass, size, pointer_moved(width), |ui| {
            let mut host = LensRecorder { calls: &mut calls };
            paint_lens_shape(ui, &map, &snapshot, clip, &mut gesture, &mut host);
        });
        assert_eq!(calls.intents.len(), before, "{pass:?} applied a lens blur intent");
        assert!(probe.rects.is_empty() && probe.hits.is_empty(), "{pass:?} published shape controls");
        assert_eq!(probe.focus_before, probe.focus_after, "{pass:?} changed focus");
        assert_eq!(probe.repaint_before, probe.repaint_after, "{pass:?} requested repaint");
        assert_eq!(gesture, Some(live), "{pass:?} mutated the shape gesture");
    }
    gesture = Some(ShapeGesture { photo: OTHER_PHOTO, handle: Handle::Move, original: area, owner: None });
    let _ = run_raw(&ctx, Pass::Real, size, |ui| {
        let mut host = LensRecorder { calls: &mut calls };
        paint_lens_shape(ui, &map, &snapshot, clip, &mut gesture, &mut host);
    });
    assert_eq!(gesture, None, "a real pass drops another photo's lens blur gesture");
    assert!(calls.toasts.is_empty());
}

#[test]
fn lens_blur_brush_overlay_previews_circles_commits_strokes_and_keeps_measure_passes_pure() {
    let ctx = context();
    let size = vec2(760.0, 540.0);
    let map = LinearMap { rect: Rect::from_min_size(pos2(40.0, 40.0), vec2(600.0, 400.0)) };
    let clip = map.rect;
    let focus = lens_brush_snapshot(BrushMode::Focus);
    let blur = lens_brush_snapshot(BrushMode::Blur);
    let mut calls = LensCalls::default();
    let mut painter = RecordingPainter::default();
    let mut gesture = None;
    let at = pos2(220.0, 180.0);
    let _ = run_events(&ctx, Pass::Real, size, pointer_moved(at), |ui| {
        let mut host = LensRecorder { calls: &mut calls };
        paint_lens_brush(ui, &map, &focus, clip, &mut gesture, &mut painter, &mut host);
    });
    let (out, _) = run_events(&ctx, Pass::Real, size, pointer_moved(at), |ui| {
        let mut host = LensRecorder { calls: &mut calls };
        paint_lens_brush(ui, &map, &focus, clip, &mut gesture, &mut painter, &mut host);
    });
    assert!(out.shapes.iter().any(|c| has_stroke_color(&c.shape, Color32::WHITE, 1.0)), "the lens blur cursor circle");

    for (snapshot, expected) in [(&focus, [70, 200, 120]), (&blur, [230, 70, 70])] {
        painter.paints.clear();
        let live = BrushGesture { photo: PHOTO, points: vec![Point::new(0.3, 0.4), Point::new(0.5, 0.6)], pressure: vec![0.5, 1.0], live: None };
        gesture = Some(live.clone());
        let before = calls.intents.len();
        let _ = run_events(&ctx, Pass::Real, size, pointer_moved(at + vec2(10.0, 5.0)), |ui| {
            let mut host = LensRecorder { calls: &mut calls };
            paint_lens_brush(ui, &map, snapshot, clip, &mut gesture, &mut painter, &mut host);
        });
        let preview = painter.paints.last().expect("a lens blur live brush preview");
        assert_eq!(preview.color, expected);
        assert!((preview.radius - 30.0).abs() < 1e-3 && (preview.hard - 18.0).abs() < 1e-3);
        assert!((preview.flow - 0.8).abs() < 1e-6 && (preview.density - 0.7).abs() < 1e-6 && (preview.opacity - 0.45).abs() < 1e-6);
        assert_eq!(preview.points.len(), 2);
        assert_eq!(preview.pressure, [0.5, 1.0]);
        assert_eq!(calls.intents.len(), before);
        assert_eq!(gesture, Some(live));
    }

    for pass in [Pass::Sizing, Pass::Measure] {
        painter.paints.clear();
        let before = calls.intents.len();
        let (_, probe) = run_events(&ctx, pass, size, pointer_moved(at), |ui| {
            let mut host = LensRecorder { calls: &mut calls };
            paint_lens_brush(ui, &map, &focus, clip, &mut gesture, &mut painter, &mut host);
        });
        assert_eq!(calls.intents.len(), before, "{pass:?} applied a lens blur stroke");
        assert!(painter.paints.is_empty(), "{pass:?} invoked the host live painter");
        assert!(probe.rects.is_empty() && probe.hits.is_empty(), "{pass:?} published controls");
        assert_eq!(probe.focus_before, probe.focus_after, "{pass:?} changed focus");
        assert_eq!(probe.repaint_before, probe.repaint_after, "{pass:?} requested repaint");
        assert!(gesture.is_some(), "{pass:?} dropped the gesture");
    }

    gesture = None;
    calls.intents.clear();
    let ctx = context();
    let click = pos2(260.0, 210.0);
    for events in [pointer_moved(click), pointer_button(click, true), pointer_button(click, false)] {
        let _ = run_events(&ctx, Pass::Real, size, events, |ui| {
            let mut host = LensRecorder { calls: &mut calls };
            paint_lens_brush(ui, &map, &focus, clip, &mut gesture, &mut painter, &mut host);
        });
    }
    let stroke = calls
        .intents
        .iter()
        .find_map(|intent| match intent {
            LensIntent::BrushStroke { photo, owner: None, mode: BrushMode::Focus, points, erase: false, .. } if *photo == PHOTO => Some(points),
            _ => None,
        })
        .expect("a committed focus stroke");
    assert!(!stroke.is_empty() && stroke.iter().all(|p| p.finite()));
    assert_eq!(gesture, None);

    gesture = Some(BrushGesture { photo: OTHER_PHOTO, points: vec![Point::new(0.3, 0.3)], pressure: vec![1.0], live: None });
    let _ = run_raw(&ctx, Pass::Real, size, |ui| {
        let mut host = LensRecorder { calls: &mut calls };
        paint_lens_brush(ui, &map, &focus, clip, &mut gesture, &mut painter, &mut host);
    });
    assert_eq!(gesture, None, "a real pass drops another photo's lens blur stroke");
    assert!(calls.toasts.is_empty());
}

#[derive(Default)]
struct WheelCalls {
    intents: Vec<BrushIntent>,
}

struct WheelRecorder<'a> {
    calls: &'a mut WheelCalls,
}

impl brush_view::Host for WheelRecorder<'_> {
    fn apply(&mut self, intent: &BrushIntent) -> Result<brush_view::Applied, String> {
        self.calls.intents.push(intent.clone());
        Ok(match intent {
            BrushIntent::BeginSpotEdit { .. } => brush_view::Applied::Interaction(Some(InteractionOwner { photo: intent.photo(), serial: 404 })),
            _ => brush_view::Applied::Done,
        })
    }
}

fn wheel_event(delta: Vec2, modifiers: Modifiers) -> Event {
    Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers }
}

fn wheel_snapshot(photo: PhotoRef) -> WheelSnapshot {
    WheelSnapshot {
        photo,
        library_generation: photo.library,
        revision: 12,
        spots: vec![WheelSpot { index: 0, size: 0.05, feather: 40.0, mode: SpotMode::Heal }],
        active_spot: Some(0),
    }
}

struct WheelScene<'a> {
    ctx: &'a egui::Context,
    size: Vec2,
    map: &'a LinearMap,
    snapshot: &'a SpotSnapshot,
    wheel: &'a WheelSnapshot,
}

impl WheelScene<'_> {
    fn frame(&self, calls: &mut WheelCalls, pass: Pass, time: f64, events: Vec<Event>) -> (bool, Vec2, Probe) {
        let mut consumed = false;
        let mut smooth = Vec2::ZERO;
        let (_, probe) = run_input(self.ctx, pass, self.size, Some(time), events, |ui| {
            let long = f64::from(self.map.rect.width().max(self.map.rect.height()));
            let bodies = SpotBodies {
                photo: Some(self.snapshot.photo),
                active: self.snapshot.active,
                long,
                bodies: self
                    .snapshot
                    .spots
                    .iter()
                    .enumerate()
                    .map(|(index, spot)| {
                        let points = spot
                            .points
                            .iter()
                            .map(|p| {
                                let q = self.map.screen(*p);
                                ScreenPoint::new(q.x, q.y)
                            })
                            .collect();
                        SpotBody { spot: index, source: false, points, radius: lightcraft_workspace_api::detail::retouch::grab_radius(spot, long) }
                    })
                    .collect(),
            };
            ui.data_mut(|d| d.insert_temp(Id::unique(SPOT_BODIES), bodies));
            let response = ui.interact(self.map.rect, Id::unique("detail-wheel-canvas"), Sense::click_and_drag());
            let view =
                brush_view::WheelView { snapshot: self.wheel, kind: Some(BrushKind::Remove), remove: true, brush_size: 0.04, brush_feather: 40.0 };
            let mut host = WheelRecorder { calls: &mut *calls };
            brush_view::brush_wheel(ui, &response, &view, &mut host);
            consumed = !ui.input(|i| i.events.iter().any(|e| matches!(e, Event::MouseWheel { .. })));
            smooth = ui.input(|i| i.smooth_scroll_delta);
        });
        (consumed, smooth, probe)
    }
}

fn wheel_over_hovered_spot_resizes_then_settles(scene: &WheelScene<'_>, calls: &mut WheelCalls, target: Pos2) {
    scene.frame(calls, Pass::Real, 0.9, vec![Event::PointerMoved(target)]);
    assert!(calls.intents.is_empty());

    let (consumed, smooth, _) = scene.frame(calls, Pass::Real, 1.0, vec![Event::PointerMoved(target), wheel_event(vec2(0.0, 1.0), Modifiers::NONE)]);
    assert!(consumed, "the wheel event was consumed over the photo");
    assert_eq!(smooth, Vec2::ZERO, "none of the consumed scroll leaks into pan or zoom");
    assert_eq!(calls.intents.len(), 2);
    assert!(matches!(calls.intents[0], BrushIntent::BeginSpotEdit { photo, index: 0 } if photo == PHOTO));
    let owner = InteractionOwner { photo: PHOTO, serial: 404 };
    match &calls.intents[1] {
        BrushIntent::UpdateSpot { photo, owner: got, index: 0, size, feather } => {
            assert_eq!((*photo, *got), (PHOTO, Some(owner)));
            assert!(size.is_some_and(|s| (s - 0.055).abs() < 1e-6));
            assert_eq!(*feather, None);
        }
        other => panic!("expected a spot size update, got {other:?}"),
    }

    calls.intents.clear();
    scene.frame(calls, Pass::Real, 1.2, vec![Event::PointerMoved(target)]);
    assert!(calls.intents.is_empty(), "a quiet frame keeps the same spot interaction open");

    let (consumed, _, _) = scene.frame(calls, Pass::Real, 1.3, vec![Event::PointerMoved(target), wheel_event(vec2(0.0, 1.0), Modifiers::SHIFT)]);
    assert!(consumed);
    match calls.intents.as_slice() {
        [BrushIntent::UpdateSpot { photo, owner: got, index: 0, size: None, feather: Some(feather) }] => {
            assert_eq!((*photo, *got), (PHOTO, Some(owner)));
            assert!((*feather - 45.0).abs() < 1e-9);
        }
        other => panic!("expected a feather-only spot update, got {other:?}"),
    }

    calls.intents.clear();
    let _ = scene.frame(calls, Pass::Real, 1.95, vec![Event::PointerMoved(target)]);
    assert!(matches!(calls.intents.as_slice(), [BrushIntent::EndSpotEdit { photo, owner: Some(got) }] if *photo == PHOTO && *got == owner));
}

fn wheel_off_spot_switches_to_brush_and_settles_across_photos(scene: &WheelScene<'_>, calls: &mut WheelCalls, target: Pos2) {
    let owner = InteractionOwner { photo: PHOTO, serial: 404 };
    calls.intents.clear();
    let away = pos2(520.0, 350.0);
    let (consumed, _, _) = scene.frame(calls, Pass::Real, 2.0, vec![Event::PointerMoved(away), wheel_event(vec2(0.0, 1.0), Modifiers::NONE)]);
    assert!(consumed);
    assert!(matches!(calls.intents[0], BrushIntent::SelectSpot { photo, index: None } if photo == PHOTO));
    match &calls.intents[1] {
        BrushIntent::ResizeBrush { photo, kind: BrushKind::Remove, size, feather, delta } => {
            assert_eq!(*photo, PHOTO);
            assert!((*size - 0.044).abs() < 1e-6);
            assert!((*feather - 40.0).abs() < 1e-9);
            assert_eq!(*delta, WheelDelta { size: 1.0, feather: 0.0 });
        }
        other => panic!("expected the global Remove brush to resize, got {other:?}"),
    }

    calls.intents.clear();
    scene.frame(calls, Pass::Real, 3.0, vec![Event::PointerMoved(target), wheel_event(vec2(0.0, 1.0), Modifiers::NONE)]);
    assert!(matches!(calls.intents.first(), Some(BrushIntent::BeginSpotEdit { photo, index: 0 }) if *photo == PHOTO));
    calls.intents.clear();
    let other_snapshot = SpotSnapshot { photo: OTHER_PHOTO, library_generation: OTHER_PHOTO.library, ..spot_snapshot() };
    let other_wheel = wheel_snapshot(OTHER_PHOTO);
    let other_scene = WheelScene { ctx: scene.ctx, size: scene.size, map: scene.map, snapshot: &other_snapshot, wheel: &other_wheel };
    let _ = other_scene.frame(calls, Pass::Real, 3.1, vec![Event::PointerMoved(target)]);
    assert!(
        calls.intents.iter().any(|intent| matches!(intent, BrushIntent::EndSpotEdit { photo, owner: Some(got) } if *photo == PHOTO && *got == owner)),
        "switching photos ends the previous photo's wheel edit"
    );

    calls.intents.clear();
    scene.frame(calls, Pass::Real, 4.0, vec![Event::PointerMoved(target), wheel_event(vec2(0.0, 1.0), Modifiers::NONE)]);
    calls.intents.clear();
    let (_, probe) = run_input(scene.ctx, Pass::Real, scene.size, Some(4.1), Vec::new(), |ui| {
        let mut host = WheelRecorder { calls: &mut *calls };
        brush_view::settle_wheel_edit(ui.ctx(), false, &mut host);
    });
    assert!(probe.rects.is_empty() && probe.hits.is_empty());
    assert!(matches!(calls.intents.as_slice(), [BrushIntent::EndSpotEdit { photo, owner: Some(got) }] if *photo == PHOTO && *got == owner));
}

#[test]
fn brush_wheel_prefers_the_hovered_spot_consumes_scroll_and_settles_across_photos() {
    let ctx = context();
    let size = vec2(760.0, 540.0);
    let map = LinearMap { rect: Rect::from_min_size(pos2(40.0, 40.0), vec2(600.0, 400.0)) };
    let snapshot = spot_snapshot();
    let wheel = wheel_snapshot(PHOTO);
    let target = map.screen(Point::new(0.35, 0.4));
    let mut calls = WheelCalls::default();
    let scene = WheelScene { ctx: &ctx, size, map: &map, snapshot: &snapshot, wheel: &wheel };
    wheel_over_hovered_spot_resizes_then_settles(&scene, &mut calls, target);
    wheel_off_spot_switches_to_brush_and_settles_across_photos(&scene, &mut calls, target);
    calls.intents.clear();
    for pass in [Pass::Sizing, Pass::Measure] {
        let (_, _, probe) = scene.frame(&mut calls, pass, 5.0, vec![Event::PointerMoved(target), wheel_event(vec2(0.0, 1.0), Modifiers::NONE)]);
        assert!(calls.intents.is_empty(), "{pass:?} applied a wheel intent");
        assert!(probe.rects.is_empty() && probe.hits.is_empty(), "{pass:?} published controls");
        assert_eq!(probe.focus_before, probe.focus_after, "{pass:?} changed focus");
        assert_eq!(probe.repaint_before, probe.repaint_after, "{pass:?} requested repaint");
    }
}

#[test]
fn brush_drag_resizes_the_next_stroke_and_stays_pure_in_measure_passes() {
    let ctx = context();
    let size = vec2(760.0, 540.0);
    let map = LinearMap { rect: Rect::from_min_size(pos2(40.0, 40.0), vec2(600.0, 400.0)) };
    let view = brush_view::DragView {
        photo: PHOTO,
        kind: Some(BrushKind::Mask),
        remove: false,
        fill: false,
        brush_size: 0.04,
        brush_feather: 40.0,
        canvas: map.rect,
        projection: &map,
    };
    let mut calls = WheelCalls::default();
    let origin = pos2(200.0, 180.0);
    let moved = origin + vec2(100.0, 60.0);
    let mods = Modifiers { alt: true, ctrl: true, ..Modifiers::NONE };
    let mut frames = vec![
        (Pass::Real, 1.0, vec![Event::PointerMoved(origin)]),
        (
            Pass::Real,
            1.1,
            vec![
                Event::ModifiersChanged(mods),
                Event::PointerMoved(origin),
                Event::PointerButton { pos: origin, button: PointerButton::Primary, pressed: true, modifiers: mods },
            ],
        ),
        (Pass::Real, 1.2, vec![Event::ModifiersChanged(mods), Event::PointerMoved(moved)]),
    ];
    let mut claimed = Vec::new();
    for (pass, time, events) in frames.drain(..) {
        let mut did = false;
        let _ = run_input(&ctx, pass, size, Some(time), events, |ui| {
            let response = ui.interact(map.rect, Id::unique("detail-brush-drag-canvas"), Sense::click_and_drag());
            let mut host = WheelRecorder { calls: &mut calls };
            did = brush_view::brush_drag(ui, &response, &view, &mut host, &WORDS);
        });
        claimed.push(did);
    }
    assert_eq!(claimed, [false, false, true]);
    let resize = calls
        .intents
        .iter()
        .find_map(|intent| match intent {
            BrushIntent::ResizeBrush { photo, kind: BrushKind::Mask, size, feather, delta } if *photo == PHOTO => Some((*size, *feather, *delta)),
            _ => None,
        })
        .expect("an Alt+Ctrl brush resize");
    assert!((resize.0 - 0.04 * 0.5_f64.exp()).abs() < 1e-9);
    assert!((resize.1 - 58.0).abs() < 1e-9);
    assert_eq!(resize.2, WheelDelta::default());

    let _ = run_input(
        &ctx,
        Pass::Real,
        size,
        Some(1.3),
        vec![
            Event::ModifiersChanged(Modifiers::NONE),
            Event::PointerMoved(moved),
            Event::PointerButton { pos: moved, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE },
        ],
        |ui| {
            let response = ui.interact(map.rect, Id::unique("detail-brush-drag-canvas"), Sense::click_and_drag());
            let mut host = WheelRecorder { calls: &mut calls };
            assert!(brush_view::brush_drag(ui, &response, &view, &mut host, &WORDS));
        },
    );

    let before = calls.intents.len();
    for pass in [Pass::Sizing, Pass::Measure] {
        let mut did = true;
        let (_, probe) = run_input(&ctx, pass, size, Some(2.0), vec![Event::PointerMoved(origin)], |ui| {
            let response = ui.interact(map.rect, Id::unique("detail-brush-drag-canvas"), Sense::click_and_drag());
            let mut host = WheelRecorder { calls: &mut calls };
            did = brush_view::brush_drag(ui, &response, &view, &mut host, &WORDS);
        });
        assert!(!did, "{pass:?} started a brush drag");
        assert_eq!(calls.intents.len(), before, "{pass:?} resized the brush");
        assert!(probe.rects.is_empty() && probe.hits.is_empty(), "{pass:?} published controls");
        assert_eq!(probe.focus_before, probe.focus_after, "{pass:?} changed focus");
        assert_eq!(probe.repaint_before, probe.repaint_after, "{pass:?} requested repaint");
    }
}
