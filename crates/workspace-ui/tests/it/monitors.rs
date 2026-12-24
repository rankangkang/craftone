//! Headless monitor views: histogram, scopes and pixel values receive display data only.
use super::import_forms::setup;
use egui::{Color32, Event, Key, Modifiers, PointerButton, Pos2, Rect, Shape, TextureId, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{
    PhotoRef,
    histogram::{
        Action as HistogramAction, CameraSummary, Clipping, ClippingSide, HDR_BANDS, HdrBins, Histogram, ZONES, ZoneActionKind, ZoneControl,
        ZoneState,
    },
    pixel_values::{PixelFormat, Readout},
    scopes::{
        ColumnGridData, ScopeAction, ScopeKind, ScopeSpace, ScopeSpaceId, ScopeStack, VectorscopeChange, VectorscopeData, VectorscopeOrientation,
        VectorscopeSettings, WaveformChange, WaveformChannels, WaveformData, WaveformSettings,
    },
};
use lightcraft_workspace_ui::{
    histogram as histogram_view,
    labels::Labels,
    pixel_values as pixel_view,
    registry::{self, WidgetHit},
    scopes::{self as scope_view, Data, Hover, Measurement, TraceTexture},
};

const PHOTO: PhotoRef = PhotoRef { library: 7, id: 42 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    Real,
    Sizing,
    Measure,
}

trait Capture {
    fn rects(&self) -> &[(String, Rect)];
    fn hits(&self) -> &[(String, WidgetHit)];
    fn set_capture(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>);

    fn has(&self, id: &str) -> bool {
        self.rects().iter().any(|(name, _)| name == id)
    }

    fn rect(&self, id: &str) -> Rect {
        self.rects()
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("missing rect {id}; have {:?}", self.rects().iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
    }
}

fn pointer<S: Capture>(h: &mut Harness<'_, S>, at: Pos2, button: PointerButton, down: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button, pressed: down, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn click_at<S: Capture>(h: &mut Harness<'_, S>, at: Pos2) {
    pointer(h, at, PointerButton::Primary, true);
    pointer(h, at, PointerButton::Primary, false);
    h.run_steps(1);
}

fn click_id<S: Capture>(h: &mut Harness<'_, S>, id: &str) {
    let at = h.state().rect(id).center();
    click_at(h, at);
}

fn double_click_at<S: Capture>(h: &mut Harness<'_, S>, at: Pos2) {
    for _ in 0..2 {
        h.event(Event::PointerMoved(at));
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.run_steps(1);
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(2);
}

fn right_click_at<S: Capture>(h: &mut Harness<'_, S>, at: Pos2) {
    pointer(h, at, PointerButton::Secondary, true);
    pointer(h, at, PointerButton::Secondary, false);
    h.run_steps(2);
}

fn visit_shape(shape: &Shape, f: &mut impl FnMut(&Shape)) {
    match shape {
        Shape::Vec(shapes) => {
            for shape in shapes {
                visit_shape(shape, f);
            }
        }
        other => f(other),
    }
}

fn visit_shapes<S: Capture>(h: &Harness<'_, S>, f: &mut impl FnMut(&Shape)) {
    for clipped in &h.output().shapes {
        visit_shape(&clipped.shape, f);
    }
}

fn painted_text(shape: &Shape, out: &mut Vec<String>) {
    match shape {
        Shape::Text(text) => out.push(text.galley.text().to_string()),
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| painted_text(shape, out)),
        _ => {}
    }
}

fn painted<S: Capture>(h: &Harness<'_, S>) -> Vec<String> {
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        painted_text(&clipped.shape, &mut out);
    }
    out
}

fn has_text<S: Capture>(h: &Harness<'_, S>, text: &str) -> bool {
    painted(h).iter().any(|line| line == text)
}

fn has_text_containing<S: Capture>(h: &Harness<'_, S>, needle: &str) -> bool {
    painted(h).iter().any(|line| line.contains(needle))
}

fn circle_count<S: Capture>(h: &Harness<'_, S>) -> usize {
    let mut count = 0;
    visit_shapes(h, &mut |shape| {
        if matches!(shape, Shape::Circle(_)) {
            count += 1;
        }
    });
    count
}

fn mesh_height<S: Capture>(h: &Harness<'_, S>, area: Rect) -> f32 {
    let mut bounds: Option<Rect> = None;
    visit_shapes(h, &mut |shape| {
        if let Shape::Mesh(mesh) = shape {
            let b = mesh.calc_bounds();
            if area.intersects(b) {
                bounds = Some(bounds.map_or(b, |old| old.union(b)));
            }
        }
    });
    bounds.map_or(0.0, |b| b.height())
}

fn has_mesh_texture<S: Capture>(h: &Harness<'_, S>, texture: TextureId, area: Rect) -> bool {
    let mut found = false;
    visit_shapes(h, &mut |shape| {
        if let Shape::Mesh(mesh) = shape
            && mesh.texture_id == texture
            && area.intersects(mesh.calc_bounds())
        {
            found = true;
        }
    });
    found
}

fn has_fill<S: Capture>(h: &Harness<'_, S>, area: Rect, color: Color32) -> bool {
    let mut found = false;
    visit_shapes(h, &mut |shape| {
        if let Shape::Rect(rect) = shape
            && rect.fill == color
            && area.intersects(rect.rect)
        {
            found = true;
        }
    });
    found
}

// ---------------------------------------------------------------------------------------------
// Histogram

struct HistUi {
    workspace: bool,
    hdr: bool,
    visualize: bool,
    clipping: Clipping,
    clipped: Option<(bool, bool)>,
    zones: [ZoneState; 5],
    state: histogram_view::State,
    actions: Vec<HistogramAction>,
    pass: Pass,
    height: f32,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
}

impl Capture for HistUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
    fn hits(&self) -> &[(String, WidgetHit)] {
        &self.hits
    }
    fn set_capture(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>) {
        self.rects = rects;
        self.hits = hits;
    }
}

fn sample_histogram(hdr: bool) -> Histogram {
    let mut h = Histogram { total: 10_000, ..Histogram::default() };
    for i in 0..256 {
        let v = if i == 64 {
            4_000
        } else if (40..=96).contains(&i) {
            600
        } else {
            0
        };
        h.r[i] = v;
        h.g[i] = v / 2;
        h.b[i] = v / 3;
        h.luma[i] = v;
    }
    if hdr {
        h.hdr = Some(HdrBins { from: 128, stops: 4.0 });
        h.hdr_union = Some(500);
        h.r[200] = 3_000;
        h.g[200] = 1_500;
        h.b[200] = 400;
        h.luma[200] = 2_000;
    }
    h
}

fn zone_states(exposure: f64) -> [ZoneState; 5] {
    ZONES.map(|zone| {
        let is_exposure = zone.control == "light.exposure";
        let label = match zone.control {
            "light.blacks" => "Blacks",
            "light.shadows" => "Shadows",
            "light.exposure" => "Exposure",
            "light.highlights" => "Highlights",
            _ => "Whites",
        };
        ZoneState {
            zone,
            label,
            control: ZoneControl {
                min: if is_exposure { -5.0 } else { -100.0 },
                max: if is_exposure { 5.0 } else { 100.0 },
                default: 0.0,
                step: if is_exposure { 0.01 } else { 1.0 },
                decimals: if is_exposure { 2 } else { 0 },
            },
            value: if is_exposure { exposure } else { 0.0 },
        }
    })
}

fn draw_histogram(ui: &mut egui::Ui, state: &mut HistUi) {
    let (sdr, hdr) = (sample_histogram(false), sample_histogram(true));
    let exif = CameraSummary { iso: Some(100), focal_mm: Some(35.0), aperture: Some(2.8), shutter: "1/125".into() };
    let curve = if state.hdr {
        histogram_view::Curve {
            current: Some(&hdr),
            sdr: Some(&sdr),
            hdr: Some(&hdr),
            leaving: None,
            morph: 1.0,
            from: 128.0,
            hdr_bins: Some(HdrBins { from: 128, stops: 4.0 }),
            headroom: Some(3.0),
            visualize_hdr: state.visualize,
        }
    } else {
        histogram_view::Curve {
            current: Some(&sdr),
            sdr: Some(&sdr),
            hdr: None,
            leaving: None,
            morph: 0.0,
            from: 255.0,
            hdr_bins: None,
            headroom: None,
            visualize_hdr: false,
        }
    };
    let model = histogram_view::Model {
        photo: PHOTO,
        workspace: state.workspace,
        height: 120.0,
        curve,
        zones: &state.zones,
        clipping: state.clipping,
        clipped: state.clipped,
        exif: Some(&exif),
        scopes: [true, false],
    };
    let top = ui.cursor().top();
    let out = histogram_view::show(ui, &model, &mut state.state, &Labels::default());
    state.actions.extend(out.actions);
    state.height = ui.cursor().top() - top;
}

fn hist_harness(workspace: bool) -> Harness<'static, HistUi> {
    let state = HistUi {
        workspace,
        hdr: false,
        visualize: false,
        clipping: Clipping { show: true, side: None },
        clipped: Some((true, false)),
        zones: zone_states(0.0),
        state: histogram_view::State::default(),
        actions: Vec::new(),
        pass: Pass::Real,
        height: 0.0,
        rects: Vec::new(),
        hits: Vec::new(),
    };
    Harness::builder().with_context_setup(setup).with_size(vec2(420., 420.)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut HistUi| {
            let _ = registry::take_registries(ui.ctx());
            let pass = state.pass;
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| match pass {
                Pass::Real => draw_histogram(ui, state),
                Pass::Sizing => {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
                    draw_histogram(&mut child, state);
                }
                Pass::Measure => {
                    let ctx = ui.ctx().clone();
                    craft::ui::runtime::measure::run(&ctx, || draw_histogram(ui, state));
                }
            });
            let (rects, hits) = registry::take_registries(ui.ctx());
            state.set_capture(rects, hits);
        },
        state,
    )
}

fn histogram_plot(rect: Rect, workspace: bool, legend: f32) -> Rect {
    let inset = if workspace { 4.0 } else { 0.0 };
    Rect::from_min_max(egui::pos2(rect.left() + inset, rect.top() + 6.0), egui::pos2(rect.right() - inset, rect.bottom() - 26.0 - legend))
}

#[test]
fn histogram_renders_sdr_hdr_exif_clipping_and_scope_menu() {
    let mut h = hist_harness(false);
    h.run_steps(3);
    assert!(h.state().has("histogram"));
    assert!(h.state().has("histogram:shadows") && h.state().has("histogram:highlights"));
    assert!(has_text(&h, "ISO 100 · 35mm · f/2.8 · 1/125"), "EXIF strip: {:?}", painted(&h));
    assert!(!has_text(&h, "SDR") && !has_text(&h, "HDR"), "an SDR histogram has no HDR legend");
    let sdr = h.state().rect("histogram");
    let plot = histogram_plot(sdr, false, 0.0);
    assert!(mesh_height(&h, sdr) > plot.height() * 0.2, "the SDR curve is drawn");

    h.state_mut().actions.clear();
    click_id(&mut h, "histogram:shadows");
    assert_eq!(h.state_mut().actions.pop(), Some(HistogramAction::Clipping(None)), "a classic warning corner toggles both");
    h.state_mut().actions.clear();
    click_at(&mut h, plot.center());
    assert_eq!(h.state_mut().actions.pop(), Some(HistogramAction::Clipping(None)), "a plot click toggles the classic warnings");

    h.state_mut().hdr = true;
    h.run_steps(3);
    let hdr = h.state().rect("histogram");
    assert!(hdr.height() > sdr.height() + 20.0, "the HDR legend row opens");
    assert!(h.query_by_label("About the HDR histogram").is_some(), "the HDR explanation is an accessible target");
    assert!(has_text(&h, "SDR") && has_text(&h, "HDR"), "legend labels: {:?}", painted(&h));
    assert!(mesh_height(&h, hdr) > histogram_plot(hdr, false, 26.0).height() * 0.2, "the HDR curve is drawn");
    let legend = Rect::from_min_max(egui::pos2(hdr.left(), histogram_plot(hdr, false, 26.0).bottom()), hdr.max);
    assert!(has_fill(&h, legend, Color32::from_rgb(228, 228, 230)), "the HDR bands are neutral when Visualize HDR is off");
    h.state_mut().visualize = true;
    h.run_steps(2);
    let first_band = HDR_BANDS[0];
    assert!(
        has_fill(&h, legend, Color32::from_rgb(first_band[0], first_band[1], first_band[2])),
        "Visualize HDR paints the legend bands in their colours"
    );

    h.state_mut().actions.clear();
    let histogram_center = h.state().rect("histogram").center();
    right_click_at(&mut h, histogram_center);
    assert!(h.state().has("histogramMenu:vectorscope") && h.state().has("histogramMenu:waveform"), "the scope menu opened");
    click_id(&mut h, "histogramMenu:vectorscope");
    assert!(
        h.state().actions.contains(&HistogramAction::ToggleScope(ScopeKind::Vectorscope)),
        "the menu row emits its typed scope toggle: {:?}",
        h.state().actions
    );
}

#[test]
fn histogram_zones_hover_drag_reset_and_workspace_clipping_emit_typed_actions() {
    let mut h = hist_harness(true);
    h.run_steps(3);
    let r = h.state().rect("histogram");
    let plot = histogram_plot(r, true, 0.0);
    let exposure = egui::pos2(plot.left() + plot.width() * 0.5, plot.center().y);

    h.event(Event::PointerMoved(exposure));
    h.run_steps(2);
    let zone = h.state().rect("histogram:zone");
    assert!(zone.width() > plot.width() * 0.25 && zone.width() < plot.width() * 0.35, "{zone:?} in {plot:?}");
    assert!(has_text(&h, "Exposure: 0.00 EV"), "{:?}", painted(&h));

    h.state_mut().actions.clear();
    pointer(&mut h, exposure, PointerButton::Primary, true);
    h.event(Event::PointerMoved(exposure + vec2(plot.width() * 0.1, 0.0)));
    h.run_steps(2);
    pointer(&mut h, exposure + vec2(plot.width() * 0.1, 0.0), PointerButton::Primary, false);
    h.run_steps(2);
    let zone_actions: Vec<_> = h
        .state()
        .actions
        .iter()
        .filter_map(|a| match a {
            HistogramAction::Zone(action) => Some(*action),
            _ => None,
        })
        .collect();
    assert!(zone_actions.iter().any(|a| matches!(a.kind, ZoneActionKind::Begin { control: "light.exposure", .. })), "{zone_actions:?}");
    assert!(
        zone_actions.iter().any(|a| matches!(a.kind, ZoneActionKind::Set { control: "light.exposure", value } if value > 0.4)),
        "{zone_actions:?}"
    );
    assert!(zone_actions.iter().any(|a| matches!(a.kind, ZoneActionKind::End { control: "light.exposure" })), "{zone_actions:?}");
    assert!(h.state().state.drag.is_none(), "the release clears the drag");

    h.state_mut().actions.clear();
    h.run_steps(5);
    double_click_at(&mut h, exposure);
    assert!(
        h.state().actions.iter().any(|a| matches!(a, HistogramAction::Zone(action) if matches!(action.kind, ZoneActionKind::Reset { control: "light.exposure", value } if value == 0.0))),
        "a double click resets the zone: {:?}",
        h.state().actions
    );

    h.state_mut().actions.clear();
    click_id(&mut h, "histogram:shadows");
    assert!(h.state().actions.contains(&HistogramAction::Clipping(Some(ClippingSide::Shadows))), "{:?}", h.state().actions);
    h.state_mut().actions.clear();
    click_id(&mut h, "histogram:highlights");
    assert!(h.state().actions.contains(&HistogramAction::Clipping(Some(ClippingSide::Highlights))), "{:?}", h.state().actions);
}

// ---------------------------------------------------------------------------------------------
// Scopes

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Feed {
    Vectorscope,
    Waveform,
    Measuring,
    Unavailable,
}

struct ScopeUi {
    stack: ScopeStack,
    vectorscope: VectorscopeSettings,
    waveform: WaveformSettings,
    space: ScopeSpaceId,
    feed: Feed,
    trace: bool,
    hover: Option<Hover>,
    hover_point: Option<[f32; 2]>,
    pass: Pass,
    actions: Vec<ScopeAction>,
    height: f32,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
}

impl Capture for ScopeUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
    fn hits(&self) -> &[(String, WidgetHit)] {
        &self.hits
    }
    fn set_capture(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>) {
        self.rects = rects;
        self.hits = hits;
    }
}

fn scope_grid<'a>(counts: &'a [u32], columns_pixels: &'a [u32], high: &'a [bool], low: &'a [bool]) -> ColumnGridData<'a> {
    ColumnGridData {
        columns: 8,
        levels: 4,
        counts,
        column_pixels: columns_pixels,
        total: 100,
        clipped_high: 25,
        clipped_low: 0,
        high_columns: high,
        low_columns: low,
    }
}

fn draw_scopes(ui: &mut egui::Ui, state: &mut ScopeUi) {
    let metrics = ScopeSpace::SRGB;
    let mut counts = vec![0u32; 16 * 16];
    counts[0] = 4;
    counts[5] = 2;
    let sums = vec![[200u32, 100, 50]; 16 * 16];
    let extents = vec![0.3f32; 72];
    let w_counts = {
        let mut values = vec![0u32; 8 * 4];
        values[0] = 4;
        values[1] = 2;
        values[9] = 3;
        values[18] = 1;
        values
    };
    let column_pixels = vec![4u32; 8];
    let w_sums = vec![[180u32, 90, 60]; 8 * 4];
    let high = {
        let mut values = vec![false; 8];
        values[0] = true;
        values
    };
    let low = vec![false; 8];
    let measurement = match state.feed {
        Feed::Vectorscope => Measurement::Measured {
            data: Data::Vectorscope(VectorscopeData { size: 16, counts: &counts, sums: &sums, total: 256, reach: 0.6, extents: &extents }),
            trace: state.trace.then_some(TraceTexture { id: TextureId::User(77), size: vec2(16.0, 16.0) }),
        },
        Feed::Waveform => Measurement::Measured {
            data: Data::Waveform(Box::new(WaveformData {
                luma: scope_grid(&w_counts, &column_pixels, &high, &low),
                sums: &w_sums,
                red: scope_grid(&w_counts, &column_pixels, &high, &low),
                green: scope_grid(&w_counts, &column_pixels, &high, &low),
                blue: scope_grid(&w_counts, &column_pixels, &high, &low),
            })),
            trace: state.trace.then_some(TraceTexture { id: TextureId::User(77), size: vec2(8.0, 4.0) }),
        },
        Feed::Measuring => Measurement::Measuring,
        Feed::Unavailable => Measurement::Unavailable,
    };
    let model = scope_view::Model {
        photo: PHOTO,
        stack: &state.stack,
        vectorscope: state.vectorscope,
        waveform: state.waveform,
        space: state.space,
        metrics: &metrics,
        measurement,
        hover: state.hover,
        hover_point: state.hover_point,
    };
    let top = ui.cursor().top();
    let out = scope_view::show(ui, &model, &Labels::default());
    state.actions.extend(out.actions);
    state.height = ui.cursor().top() - top;
}

fn scope_harness() -> Harness<'static, ScopeUi> {
    let state = ScopeUi {
        stack: ScopeStack::new(vec![ScopeKind::Vectorscope, ScopeKind::Waveform], Some(ScopeKind::Waveform)),
        vectorscope: VectorscopeSettings::default(),
        waveform: WaveformSettings::default(),
        space: ScopeSpaceId::Srgb,
        feed: Feed::Waveform,
        trace: true,
        hover: None,
        hover_point: None,
        pass: Pass::Real,
        actions: Vec::new(),
        height: 0.0,
        rects: Vec::new(),
        hits: Vec::new(),
    };
    Harness::builder().with_context_setup(setup).with_size(vec2(460., 900.)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut ScopeUi| {
            let _ = registry::take_registries(ui.ctx());
            let pass = state.pass;
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| match pass {
                Pass::Real => draw_scopes(ui, state),
                Pass::Sizing => {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
                    draw_scopes(&mut child, state);
                }
                Pass::Measure => {
                    let ctx = ui.ctx().clone();
                    craft::ui::runtime::measure::run(&ctx, || draw_scopes(ui, state));
                }
            });
            let (rects, hits) = registry::take_registries(ui.ctx());
            state.set_capture(rects, hits);
        },
        state,
    )
}

#[test]
fn scopes_render_tabs_vectorscope_waveform_menus_and_hover_markers() {
    let mut h = scope_harness();
    verify_scope_tabs_and_waveform(&mut h);
    verify_vectorscope_and_menu(&mut h);
    verify_waveform_menu_and_states(&mut h);
}

fn verify_scope_tabs_and_waveform(h: &mut Harness<'_, ScopeUi>) {
    h.run_steps(3);
    assert!(h.state().has("scopeTab:vectorscope") && h.state().has("scopeTab:waveform"), "two scopes make tabs");
    assert!(h.state().rect("scopeTab:vectorscope").left() < h.state().rect("scopeTab:waveform").left());
    assert!(h.state().has("waveform") && !h.state().has("vectorscope"), "only the front scope draws");
    assert!(has_text(h, "0") && has_text(h, "50") && has_text(h, "100"), "waveform graticule labels: {:?}", painted(h));
    assert!(has_text_containing(h, "Clipped:"), "the waveform clipping note is drawn: {:?}", painted(h));
    let waveform = h.state().rect("waveform");
    assert!(has_mesh_texture(h, TextureId::User(77), waveform), "the uploaded trace texture is drawn in the waveform's plot");

    let without_hover = circle_count(h);
    h.state_mut().hover = Some(Hover { rgb: [200, 80, 40], space: ScopeSpaceId::Srgb });
    h.state_mut().hover_point = Some([0.5, 0.5]);
    h.run_steps(2);
    assert!(circle_count(h) > without_hover, "the waveform hover marker draws its dots");
    h.state_mut().hover = Some(Hover { rgb: [200, 80, 40], space: ScopeSpaceId::DisplayP3 });
    h.run_steps(2);
    assert_eq!(circle_count(h), without_hover, "a marker from another colour space is not drawn");
    h.state_mut().hover = None;
    h.state_mut().hover_point = None;

    h.state_mut().actions.clear();
    click_id(h, "scopeTab:vectorscope");
    assert!(h.state().actions.contains(&ScopeAction::Front(ScopeKind::Vectorscope)), "clicking a tab brings it forward: {:?}", h.state().actions);
}

fn verify_vectorscope_and_menu(h: &mut Harness<'_, ScopeUi>) {
    h.state_mut().stack.bring_to_front(ScopeKind::Vectorscope);
    h.state_mut().feed = Feed::Vectorscope;
    h.state_mut().actions.clear();
    h.run_steps(3);
    assert!(h.state().has("vectorscope") && !h.state().has("waveform"));
    assert!(h.state().has("vectorscopeTarget:red") && h.state().has("vectorscopeSkin"));
    assert!(h.state().has("button:vectorscopeSettings"));
    let vectorscope = h.state().rect("vectorscope");
    assert!(has_mesh_texture(h, TextureId::User(77), vectorscope), "the uploaded vectorscope trace texture is drawn");
    let before = circle_count(h);
    h.state_mut().hover = Some(Hover { rgb: [200, 80, 40], space: ScopeSpaceId::Srgb });
    h.state_mut().hover_point = Some([0.5, 0.5]);
    h.run_steps(2);
    assert!(circle_count(h) > before, "the vectorscope hover marker draws its crosshair");
    h.state_mut().hover = None;
    h.state_mut().hover_point = None;
    h.run_steps(2);

    click_id(h, "button:vectorscopeSettings");
    h.run_steps(2);
    for heading in ["Points", "Guides", "Color Space", "Skin Tone Line", "Red on the Right"] {
        assert!(has_text(h, heading), "missing {heading}: {:?}", painted(h));
    }
    assert!(h.state().has("vectorscopeSpace:displayP3") && h.state().has("vectorscopeOrientation"));
    h.state_mut().actions.clear();
    click_id(h, "vectorscopeOrientation");
    assert!(
        h.state().actions.contains(&ScopeAction::Vectorscope(VectorscopeChange::Orientation(VectorscopeOrientation::RedRight))),
        "{:?}",
        h.state().actions
    );
    h.state_mut().actions.clear();
    click_id(h, "vectorscopeSpace:displayP3");
    assert!(h.state().actions.contains(&ScopeAction::Vectorscope(VectorscopeChange::Space(ScopeSpaceId::DisplayP3))), "{:?}", h.state().actions);
    h.state_mut().actions.clear();
    h.get_by_label("2×").click();
    h.run_steps(2);
    assert!(h.state().actions.contains(&ScopeAction::Vectorscope(VectorscopeChange::Zoom(2))), "{:?}", h.state().actions);
    h.key_press(Key::Escape);
    h.run_steps(2);
    h.state_mut().space = ScopeSpaceId::DisplayP3;
    h.run_steps(2);
    assert!(has_text(h, "Display P3"), "the scope header names a non-sRGB space: {:?}", painted(h));
}

fn verify_waveform_menu_and_states(h: &mut Harness<'_, ScopeUi>) {
    h.state_mut().stack.bring_to_front(ScopeKind::Waveform);
    h.state_mut().feed = Feed::Waveform;
    h.state_mut().actions.clear();
    h.run_steps(3);
    click_id(h, "button:waveformSettings");
    h.run_steps(2);
    for heading in ["Channels", "Points", "Guides", "Graticule", "Clipping", "Gain", "Color Space"] {
        assert!(has_text(h, heading), "missing {heading}: {:?}", painted(h));
    }
    assert!(h.state().has("waveformSpace:rec2020"));
    h.state_mut().actions.clear();
    h.get_by_label("RGB").click();
    h.run_steps(2);
    assert!(h.state().actions.contains(&ScopeAction::Waveform(WaveformChange::Channels(WaveformChannels::Rgb))), "{:?}", h.state().actions);
    h.state_mut().actions.clear();
    click_id(h, "waveformSpace:rec2020");
    assert!(h.state().actions.contains(&ScopeAction::Waveform(WaveformChange::Space(ScopeSpaceId::Rec2020))), "{:?}", h.state().actions);
    h.key_press(Key::Escape);
    h.run_steps(2);

    h.state_mut().feed = Feed::Measuring;
    h.run_steps(2);
    assert!(has_text(h, "Measuring…"), "a waiting scope says so: {:?}", painted(h));
    h.state_mut().feed = Feed::Unavailable;
    h.run_steps(2);
    assert!(has_text(h, "No waveform for this photo"));
    h.state_mut().feed = Feed::Measuring;
    h.state_mut().stack.bring_to_front(ScopeKind::Vectorscope);
    h.run_steps(2);
    assert!(has_text(h, "Measuring…"));
    h.state_mut().feed = Feed::Unavailable;
    h.run_steps(2);
    assert!(has_text(h, "No vectorscope for this photo"));

    h.state_mut().stack = ScopeStack::new(vec![ScopeKind::Vectorscope], Some(ScopeKind::Vectorscope));
    h.run_steps(2);
    assert!(!h.state().has("scopeTab:vectorscope") && !h.state().has("scopeTab:waveform"), "one scope has no tab strip");
}

// ---------------------------------------------------------------------------------------------
// Pixel values

struct PixelUi {
    format: PixelFormat,
    chosen_space: ScopeSpaceId,
    readout: Option<Readout>,
    picked: Vec<PixelFormat>,
    pass: Pass,
    height: f32,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
}

impl Capture for PixelUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
    fn hits(&self) -> &[(String, WidgetHit)] {
        &self.hits
    }
    fn set_capture(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>) {
        self.rects = rects;
        self.hits = hits;
    }
}

fn draw_pixels(ui: &mut egui::Ui, state: &mut PixelUi) {
    let model = pixel_view::Model { photo: PHOTO, format: state.format, chosen_space: state.chosen_space, readout: state.readout.as_ref() };
    let top = ui.cursor().top();
    let out = pixel_view::show(ui, &model, &Labels::default());
    if let Some(format) = out.format {
        state.picked.push(format);
        state.format = format;
    }
    state.height = ui.cursor().top() - top;
}

fn pixel_harness() -> Harness<'static, PixelUi> {
    let state = PixelUi {
        format: PixelFormat::Rgb,
        chosen_space: ScopeSpaceId::Srgb,
        readout: None,
        picked: Vec::new(),
        pass: Pass::Real,
        height: 0.0,
        rects: Vec::new(),
        hits: Vec::new(),
    };
    Harness::builder().with_context_setup(setup).with_size(vec2(420., 240.)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut PixelUi| {
            let _ = registry::take_registries(ui.ctx());
            let pass = state.pass;
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| match pass {
                Pass::Real => draw_pixels(ui, state),
                Pass::Sizing => {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
                    draw_pixels(&mut child, state);
                }
                Pass::Measure => {
                    let ctx = ui.ctx().clone();
                    craft::ui::runtime::measure::run(&ctx, || draw_pixels(ui, state));
                }
            });
            let (rects, hits) = registry::take_registries(ui.ctx());
            state.set_capture(rects, hits);
        },
        state,
    )
}

fn sample_readout(space: ScopeSpaceId) -> Readout {
    let values = "R 200  G 100  B 50".to_owned();
    Readout {
        format: PixelFormat::Rgb,
        accessible: if space == ScopeSpaceId::Srgb { values.clone() } else { format!("{values} in Display P3") },
        values,
        swatch: [214, 118, 63],
        space,
    }
}

#[test]
fn pixel_values_render_menu_swatch_and_non_srgb_space_line() {
    let mut h = pixel_harness();
    h.run_steps(3);
    assert!(h.state().has("dropdown:pixelFormat") && h.state().has("pixelValues"));
    assert_eq!(h.state().rect("pixelValues").height(), 30.0, "sRGB with no readout takes one line");
    assert!(has_text(&h, "RGB") && has_text(&h, "Point at the photo"), "{:?}", painted(&h));

    click_id(&mut h, "dropdown:pixelFormat");
    h.run_steps(2);
    for label in ["RGB", "RGB %", "HSL", "HSB", "Lab"] {
        assert!(has_text(&h, label), "missing format {label}: {:?}", painted(&h));
    }
    h.get_by_label("HSL").click();
    h.run_steps(2);
    assert_eq!(h.state().picked, [PixelFormat::Hsl]);
    assert!(has_text(&h, "HSL"), "the chosen format is shown on the button");

    h.state_mut().format = PixelFormat::Rgb;
    h.state_mut().chosen_space = ScopeSpaceId::DisplayP3;
    h.state_mut().readout = Some(sample_readout(ScopeSpaceId::DisplayP3));
    h.run_steps(3);
    assert!(h.state().rect("pixelValues").height() > 40.0, "a non-sRGB space gets a line of its own");
    let values = h.state().rect("pixelValues");
    assert!(has_text(&h, "R 200  G 100  B 50") && has_text(&h, "Display P3"), "{:?}", painted(&h));
    assert!(has_fill(&h, values, Color32::from_rgb(214, 118, 63)), "the swatch shows the sRGB conversion");
    assert!(h.query_by_label("R 200  G 100  B 50 in Display P3").is_some(), "the accessible target carries the full sentence");

    h.state_mut().readout = Some(sample_readout(ScopeSpaceId::Srgb));
    h.state_mut().chosen_space = ScopeSpaceId::Srgb;
    h.run_steps(3);
    assert_eq!(h.state().rect("pixelValues").height(), 30.0);
    assert!(!has_text(&h, "Display P3"), "sRGB needs no space line");
}

// ---------------------------------------------------------------------------------------------
// Sizing and measurement purity

#[test]
fn all_monitor_views_keep_sizing_and_measurement_passes_pure_and_stable() {
    verify_histogram_measurement_purity();
    verify_scope_measurement_purity();
    verify_pixel_measurement_purity();
}

fn verify_histogram_measurement_purity() {
    let mut hist = hist_harness(true);
    hist.state_mut().hdr = true;
    hist.run_steps(3);
    let real_hist = hist.state().height;
    assert!(hist.state().has("histogram") && hist.query_by_label("About the HDR histogram").is_some());
    let hist_center = hist.state().rect("histogram").center();
    let shadows = hist.state().rect("histogram:shadows").center();

    for pass in [Pass::Sizing, Pass::Measure] {
        hist.state_mut().pass = pass;
        hist.run_steps(2);
        assert!(hist.state().rects().is_empty() && hist.state().hits().is_empty(), "{pass:?} published histogram targets");
        assert!(hist.state().actions.is_empty(), "{pass:?} emitted a histogram action");
        if pass == Pass::Measure {
            assert!((hist.state().height - real_hist).abs() < 0.1, "measuring changed the histogram's layout");
        } else {
            assert!(hist.state().height > 0.0, "sizing collapsed the histogram");
        }
        if pass == Pass::Measure {
            assert!(has_text(&hist, "SDR") && has_text(&hist, "HDR"), "a measuring pass draws the histogram");
        }
        for at in [hist_center, shadows] {
            hist.event(Event::PointerMoved(at));
            hist.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
            hist.run_steps(1);
            hist.event(Event::PointerMoved(at + vec2(30.0, 0.0)));
            hist.run_steps(1);
            hist.event(Event::PointerButton {
                pos: at + vec2(30.0, 0.0),
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            });
            hist.run_steps(1);
        }
        assert!(hist.state().actions.is_empty(), "{pass:?} acted on histogram input");
        assert!(hist.state().rects().is_empty() && hist.state().hits().is_empty(), "{pass:?} published targets under input");
    }
    hist.state_mut().pass = Pass::Real;
    hist.run_steps(3);
    assert!(hist.state().has("histogram") && hist.state().actions.is_empty(), "no measurement action replays on a real pass");
}

fn verify_scope_measurement_purity() {
    let mut scopes = scope_harness();
    scopes.run_steps(3);
    let real_scopes = scopes.state().height;
    assert!(scopes.state().has("waveform") && scopes.state().has("button:waveformSettings"));
    let scope_center = scopes.state().rect("waveform").center();
    let settings = scopes.state().rect("button:waveformSettings").center();
    let tab = scopes.state().rect("scopeTab:vectorscope").center();
    for pass in [Pass::Sizing, Pass::Measure] {
        scopes.state_mut().pass = pass;
        scopes.run_steps(2);
        assert!(scopes.state().rects().is_empty() && scopes.state().hits().is_empty(), "{pass:?} published scope targets");
        assert!(scopes.state().actions.is_empty(), "{pass:?} emitted a scope action");
        if pass == Pass::Measure {
            assert!(
                (scopes.state().height - real_scopes).abs() < 0.1,
                "measuring changed the scope layout: {} vs {real_scopes}",
                scopes.state().height
            );
        } else {
            assert!(scopes.state().height > 0.0, "sizing collapsed the scope");
        }
        if pass == Pass::Measure {
            assert!(has_text(&scopes, "0") && has_text(&scopes, "50") && has_text(&scopes, "100"), "a measuring pass draws the scope");
        }
        for at in [scope_center, settings, tab] {
            click_at(&mut scopes, at);
        }
        assert!(scopes.state().actions.is_empty(), "{pass:?} acted on scope input");
        assert!(scopes.state().rects().is_empty() && scopes.state().hits().is_empty(), "{pass:?} published targets under input");
    }
    scopes.state_mut().pass = Pass::Real;
    scopes.run_steps(3);
    assert!(scopes.state().has("scopeTab:waveform") && scopes.state().actions.is_empty(), "no scope action replays on a real pass");
}

fn verify_pixel_measurement_purity() {
    let mut pixels = pixel_harness();
    pixels.state_mut().chosen_space = ScopeSpaceId::DisplayP3;
    pixels.state_mut().readout = Some(sample_readout(ScopeSpaceId::DisplayP3));
    pixels.run_steps(3);
    let real_pixels = pixels.state().height;
    assert!(pixels.state().has("dropdown:pixelFormat") && pixels.state().has("pixelValues"));
    let format = pixels.state().rect("dropdown:pixelFormat").center();
    let values = pixels.state().rect("pixelValues").center();
    for pass in [Pass::Sizing, Pass::Measure] {
        pixels.state_mut().pass = pass;
        pixels.run_steps(2);
        assert!(pixels.state().rects().is_empty() && pixels.state().hits().is_empty(), "{pass:?} published pixel targets");
        assert!(pixels.state().picked.is_empty(), "{pass:?} emitted a pixel format action");
        if pass == Pass::Measure {
            assert!((pixels.state().height - real_pixels).abs() < 0.1, "measuring changed the pixel strip's layout");
        } else {
            assert!(pixels.state().height > 0.0, "sizing collapsed the pixel strip");
        }
        if pass == Pass::Measure {
            assert!(has_text(&pixels, "R 200  G 100  B 50") && has_text(&pixels, "Display P3"), "a measuring pass draws the pixel readout");
        }
        click_at(&mut pixels, format);
        click_at(&mut pixels, values);
        assert!(pixels.state().picked.is_empty(), "{pass:?} acted on pixel strip input");
        assert!(pixels.state().rects().is_empty() && pixels.state().hits().is_empty(), "{pass:?} published targets under input");
    }
    pixels.state_mut().pass = Pass::Real;
    pixels.run_steps(3);
    assert!(pixels.state().has("dropdown:pixelFormat") && pixels.state().picked.is_empty(), "no pixel action replays on a real pass");
}
