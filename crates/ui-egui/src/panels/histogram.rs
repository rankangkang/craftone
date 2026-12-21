//! Host compatibility surface for the histogram's tonal zones.
//!
//! The zone table, drag arithmetic, clipping geometry and interaction state live in
//! `lightcraft-workspace-api` and `lightcraft-workspace-ui`; this module keeps the engine-control
//! lookups and the existing host-facing signatures.

use egui::{Painter, Rect, Response, pos2};
use lightcraft_catalog::PhotoId;
use lightcraft_develop::{ControlSpec, controls};
use lightcraft_workspace_api::{
    PhotoRef,
    edit::Object,
    histogram::{
        Action, Clipping, ClippingSide, Zone as ApiZone, ZoneAction, ZoneActionKind, ZoneControl, ZoneState, dragged as api_dragged,
        quantized as api_quantized, zone_at as api_zone_at,
    },
};
use lightcraft_workspace_runtime::histogram as histogram_runtime;
use lightcraft_workspace_ui::histogram as histogram_view;

use crate::LightcraftApp;
use crate::theme::Tokens;

/// One tonal zone across the histogram's plot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    /// The develop control the zone adjusts: an id of [`lightcraft_develop::controls`].
    pub control: &'static str,
    /// The zone's span of the plot's width, normalized 0 (left) to 1 (right).
    pub from: f32,
    pub to: f32,
}

const fn zone(z: ApiZone) -> Zone {
    Zone { control: z.control, from: z.from, to: z.to }
}

/// Lightroom Classic's five histogram regions, left to right: Blacks, Shadows, Exposure, Highlights,
/// Whites. Each names the Basic panel's own control, so the zone has that control's range, default
/// and steps.
pub const ZONES: [Zone; 5] = [
    zone(lightcraft_workspace_api::histogram::ZONES[0]),
    zone(lightcraft_workspace_api::histogram::ZONES[1]),
    zone(lightcraft_workspace_api::histogram::ZONES[2]),
    zone(lightcraft_workspace_api::histogram::ZONES[3]),
    zone(lightcraft_workspace_api::histogram::ZONES[4]),
];

const fn api_zone(zone: Zone) -> ApiZone {
    ApiZone { control: zone.control, from: zone.from, to: zone.to }
}

impl Zone {
    /// The zone's control spec; `None` for an id the control table no longer has.
    pub fn spec(self) -> Option<&'static ControlSpec> {
        controls::find(self.control)
    }

    /// The zone's band in `plot`.
    pub fn rect(self, plot: Rect) -> Rect {
        let x = |f: f32| plot.left() + plot.width() * f;
        Rect::from_min_max(pos2(x(self.from), plot.top()), pos2(x(self.to), plot.bottom()))
    }
}

/// The zone covering `fx`, a position across the plot normalized to 0..1.
pub fn zone_at(fx: f32) -> Option<Zone> {
    api_zone_at(fx).map(zone)
}

/// The value `base` moved by a sideways drag of `dx` points over a plot `width` points wide.
pub fn dragged(spec: &ControlSpec, base: f64, dx: f32, width: f32, fine: bool) -> f64 {
    api_dragged(base, dx, width, fine, spec.min, spec.max)
}

/// `v` on the control's own steps, as the panel's sliders round and dispatch it.
pub fn quantized(spec: &ControlSpec, v: f64) -> f64 {
    api_quantized(v, spec.min, spec.max, spec.step, spec.default)
}

/// What the histogram is acting on this frame.
#[derive(Clone, Copy, Debug)]
pub struct Active {
    /// The zone under the pointer, or the one a drag locked.
    pub zone: Zone,
    /// The zone's control's live value.
    pub value: f64,
    /// A drag of the zone is in progress: its zone stays locked until the release.
    pub dragging: bool,
}

impl Active {
    /// The readout under the histogram: "Exposure: +0.45 EV", "Shadows: +25".
    pub fn readout(&self) -> Option<String> {
        let spec = self.zone.spec()?;
        let state = ZoneState {
            zone: api_zone(self.zone),
            label: spec.label,
            control: ZoneControl { min: spec.min, max: spec.max, default: spec.default, step: spec.step, decimals: spec.decimals },
            value: self.value,
        };
        Some(state.readout(crate::i18n::tr(spec.label), self.value))
    }
}

/// The rectangles of the clipping buttons in the plot's top corners (shadows left, highlights right).
pub fn clipping_rects(ui: &egui::Ui, plot: Rect) -> [Rect; 2] {
    let scroll = ui.spacing().scroll;
    clipping_rects_in(plot, scroll.bar_width, scroll.bar_outer_margin)
}

/// The clipping indicator rectangles for a given `plot` and scroll-bar geometry.
pub fn clipping_rects_in(plot: Rect, scroll_bar_width: f32, scroll_bar_outer_margin: f32) -> [Rect; 2] {
    histogram_view::clipping_rects_in(plot, scroll_bar_width, scroll_bar_outer_margin)
}

/// Host compatibility wrapper over the standalone tonal-zone interaction.
pub fn interact(app: &mut LightcraftApp, ui: &egui::Ui, resp: &Response, plot: Rect, id: PhotoId) -> Option<Active> {
    let photo = PhotoRef { library: app.runtime().library_generation(), id: id.0 };
    let zones = histogram_runtime::zones(app.runtime().session(), photo).ok()?;
    let key = egui::Id::unique(("host-histogram-zone-state", photo.library, photo.id));
    let mut state = ui.ctx().data(|d| d.get_temp::<histogram_view::State>(key)).unwrap_or_default();
    let mut actions = Vec::new();
    let active = histogram_view::interact(ui, &histogram_view::ZoneModel { photo, zones: &zones }, &mut state, resp, plot, &mut actions);
    ui.ctx().data_mut(|d| d.insert_temp(key, state));
    for action in actions {
        if let Action::Zone(action) = action {
            apply_zone_action(app, &action);
        }
    }
    active.map(|a| Active { zone: zone(a.zone), value: a.value, dragging: a.dragging })
}

/// Execute one typed tonal-zone action through the runtime command mapping and track host drag state.
pub(crate) fn apply_zone_action(app: &mut LightcraftApp, action: &ZoneAction) {
    use lightcraft_workspace_api::edit::Gesture;
    let begin = matches!(action.kind, ZoneActionKind::Begin { .. } | ZoneActionKind::Reset { .. });
    if begin {
        let Some(target) = lightcraft_workspace_runtime::edit::target(app.runtime().session(), Object::Global) else { return };
        if !lightcraft_workspace_runtime::edit::current(app.runtime().session(), target, app.ui.eye) {
            return;
        }
    }
    let control = match action.kind {
        ZoneActionKind::Begin { control, .. }
        | ZoneActionKind::Set { control, .. }
        | ZoneActionKind::End { control }
        | ZoneActionKind::Cancel { control }
        | ZoneActionKind::Reset { control, .. } => control,
    };
    let result = histogram_runtime::commands(app.runtime().session(), action);
    let mut ok = true;
    if let Ok(commands) = result {
        for (command, params) in commands {
            if app.run(command, params).is_err() {
                ok = false;
                break;
            }
        }
    } else {
        ok = false;
    }
    match action.kind {
        ZoneActionKind::Begin { .. } if ok => {
            if let (Some(target), Some(serial)) =
                (lightcraft_workspace_runtime::edit::target(app.runtime().session(), Object::Global), app.runtime().interaction_serial())
            {
                app.caches.parameter_drag = Some(Gesture { target, control: control.to_owned(), serial });
                app.ui.dragging_control = Some(control.to_owned());
            }
        }
        ZoneActionKind::End { .. } | ZoneActionKind::Cancel { .. } | ZoneActionKind::Reset { .. } => {
            if app.caches.parameter_drag.as_ref().is_some_and(|g| g.control == control) {
                app.caches.parameter_drag = None;
            }
            if app.ui.dragging_control.as_deref() == Some(control) {
                app.ui.dragging_control = None;
            }
        }
        _ => {}
    }
}

/// The band the active zone draws over the plot: a subtle translucent highlight.
pub fn paint_zone(painter: &Painter, plot: Rect, active: &Active, tokens: &Tokens) {
    let active = histogram_view::Active { zone: api_zone(active.zone), value: active.value, dragging: active.dragging };
    histogram_view::paint_zone(painter, plot, &active, tokens);
}

/// The clipping warning state in the standalone API's plain form.
pub(crate) fn api_clipping(ui: &crate::state::UiState) -> Clipping {
    Clipping {
        show: ui.show_clipping,
        side: ui.clipping_side.map(|side| match side {
            crate::state::ClippingSide::Shadows => ClippingSide::Shadows,
            crate::state::ClippingSide::Highlights => ClippingSide::Highlights,
        }),
    }
}

/// Persist a clipping state returned by the runtime command mapping.
pub(crate) fn set_clipping(ui: &mut crate::state::UiState, clipping: Clipping) {
    ui.show_clipping = clipping.show;
    ui.clipping_side = clipping.side.map(|side| match side {
        ClippingSide::Shadows => crate::state::ClippingSide::Shadows,
        ClippingSide::Highlights => crate::state::ClippingSide::Highlights,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec_of(control: &str) -> &'static ControlSpec {
        controls::find(control).unwrap_or_else(|| panic!("{control} is not a control"))
    }

    /// The five zones tile the plot left to right, each naming a real Basic tone control of the
    /// range this app documents (the panel's own specs, not a copy of them).
    #[test]
    fn the_zones_tile_the_plot_and_name_real_tone_controls() {
        assert_eq!(ZONES.len(), 5);
        assert_eq!(ZONES.first().map(|z| z.from), Some(0.0));
        assert_eq!(ZONES.last().map(|z| z.to), Some(1.0));
        for pair in ZONES.windows(2) {
            assert_eq!(pair[0].to, pair[1].from, "{:?} does not meet {:?}", pair[0].control, pair[1].control);
        }
        for zone in ZONES {
            let spec = spec_of(zone.control);
            assert_eq!(spec.section, lightcraft_develop::Section::Light, "{}", spec.id);
            assert_eq!(spec.default, 0.0, "{}", spec.id);
            let (min, max) = if spec.id == "light.exposure" { (-5.0, 5.0) } else { (-100.0, 100.0) };
            assert_eq!((spec.min, spec.max), (min, max), "{}", spec.id);
        }
    }

    /// A position across the plot picks its zone, at the boundaries too; anything off the plot —
    /// including NaN — picks none.
    #[test]
    fn a_position_across_the_plot_picks_its_zone() {
        for (fx, control) in [
            (0.0, "light.blacks"),
            (0.14, "light.blacks"),
            (0.15, "light.shadows"),
            (0.34, "light.shadows"),
            (0.35, "light.exposure"),
            (0.64, "light.exposure"),
            (0.65, "light.highlights"),
            (0.84, "light.highlights"),
            (0.85, "light.whites"),
            (0.99, "light.whites"),
            (1.0, "light.whites"),
        ] {
            assert_eq!(zone_at(fx).map(|z| z.control), Some(control), "{fx}");
        }
        for off in [-0.01, -1.0, 1.01, f32::NAN, f32::INFINITY] {
            assert!(zone_at(off).is_none(), "{off}");
        }
    }

    /// The zones' bands are their share of the plot's width, in order.
    #[test]
    fn a_zones_band_is_its_share_of_the_plot() {
        let plot = Rect::from_min_max(pos2(100.0, 20.0), pos2(400.0, 200.0));
        let bands: Vec<Rect> = ZONES.iter().map(|z| z.rect(plot)).collect();
        assert_eq!(bands.first().map(|b| b.left()), Some(plot.left()));
        assert_eq!(bands.last().map(|b| b.right()), Some(plot.right()));
        for band in &bands {
            assert_eq!((band.top(), band.bottom()), (plot.top(), plot.bottom()));
        }
        for pair in bands.windows(2) {
            assert_eq!(pair[0].right(), pair[1].left());
        }
        let exposure = bands.get(2).copied().unwrap_or(plot);
        assert!((exposure.width() - plot.width() * 0.30).abs() < 1e-3, "{exposure:?}");
    }

    /// A drag across the whole plot sweeps the whole range; Shift is a tenth; the ends clamp; the
    /// unrounded value a slow drag accumulates keeps adding up.
    #[test]
    fn a_drag_sweeps_the_control_and_clamps_at_its_ends() {
        let exposure = spec_of("light.exposure");
        let blacks = spec_of("light.blacks");
        assert!((dragged(exposure, 0.0, 20.0, 200.0, false) - 1.0).abs() < 1e-9, "a tenth of the plot is a tenth of ±5 EV");
        assert!((dragged(blacks, 0.0, 20.0, 200.0, false) - 20.0).abs() < 1e-9);
        assert!((dragged(blacks, 0.0, 200.0, 200.0, false) - 100.0).abs() < 1e-9);
        assert_eq!(dragged(blacks, 0.0, 400.0, 200.0, false), 100.0, "past the right end it stays");
        assert_eq!(dragged(blacks, 0.0, -400.0, 200.0, false), -100.0, "and past the left end");
        assert!((dragged(blacks, 0.0, 20.0, 200.0, true) - 2.0).abs() < 1e-9, "Shift is a tenth of the travel");
        assert!((dragged(blacks, 0.0, -20.0, 200.0, false) + 20.0).abs() < 1e-9, "left lowers");
        // a drag whose frames are each smaller than one step still adds up over the whole drag (the
        // deltas are f32 points, so the sum carries their rounding)
        let mut acc = 0.0;
        for _ in 0..10 {
            acc = dragged(blacks, acc, 0.4, 200.0, false);
        }
        assert!((acc - 4.0).abs() < 1e-6, "{acc}");
        // hostile input: no width, a hostile delta, a base that isn't a number
        assert_eq!(dragged(blacks, 5.0, 20.0, 0.0, false), 5.0);
        assert_eq!(dragged(blacks, 5.0, 20.0, -10.0, false), 5.0);
        assert_eq!(dragged(blacks, 5.0, f32::NAN, 200.0, false), 5.0);
        assert_eq!(dragged(blacks, 5.0, f32::INFINITY, 200.0, false), 5.0);
        assert!(dragged(blacks, f64::NAN, 20.0, 200.0, false).is_nan(), "a base that isn't a number stays as it is");
    }

    /// Dispatched values land on the control's steps (as the sliders dispatch them) and inside its
    /// range; a value that isn't a number gives the default rather than a NaN.
    #[test]
    fn a_dispatched_value_lands_on_the_controls_steps() {
        let blacks = spec_of("light.blacks");
        let exposure = spec_of("light.exposure");
        assert_eq!(quantized(blacks, 20.4), 20.0);
        assert_eq!(quantized(blacks, 20.6), 21.0);
        assert_eq!(quantized(blacks, 1e9), 100.0);
        assert_eq!(quantized(blacks, -1e9), -100.0);
        assert_eq!(quantized(blacks, f64::NAN), 0.0);
        assert!((quantized(exposure, 0.454) - 0.45).abs() < 1e-9, "{}", quantized(exposure, 0.454));
        for v in [-1e9, -3.7, 0.0, 2.2, 1e9] {
            let q = quantized(exposure, v);
            assert!((exposure.min..=exposure.max).contains(&q), "{v} → {q}");
        }
    }

    /// The readout names the zone's control and shows its value: EV for the exposure, the plain
    /// signed number otherwise, exactly as the sliders show them.
    #[test]
    fn the_readout_names_the_zone_and_its_value() {
        let active = |control: &str, value: f64, dragging: bool| Active {
            zone: ZONES.iter().copied().find(|z| z.control == control).unwrap_or(ZONES[0]),
            value,
            dragging,
        };
        assert_eq!(active("light.exposure", 0.45, false).readout().as_deref(), Some("Exposure: +0.45 EV"));
        assert_eq!(active("light.exposure", -2.0, true).readout().as_deref(), Some("Exposure: -2.00 EV"));
        assert_eq!(active("light.shadows", 25.0, true).readout().as_deref(), Some("Shadows: +25"));
        assert_eq!(active("light.blacks", 0.0, false).readout().as_deref(), Some("Blacks: 0"));
        assert_eq!(active("light.highlights", -100.0, false).readout().as_deref(), Some("Highlights: -100"));
        assert_eq!(active("light.whites", 13.0, false).readout().as_deref(), Some("Whites: +13"));
    }

    /// The clipping rectangles sit in the plot's top corners, symmetric from both edges.
    #[test]
    fn clipping_rects_sit_in_the_plots_top_corners() {
        let plot = Rect::from_min_max(pos2(100.0, 20.0), pos2(400.0, 200.0));
        let [low, high] = clipping_rects_in(plot, 10.0, 4.0);
        assert!(plot.contains(low.center()));
        assert!(plot.contains(high.center()));
        assert_eq!(low.top(), plot.top() + 3.0);
        assert_eq!(high.top(), plot.top() + 3.0);
        assert_eq!(low.size(), egui::vec2(24.0, 22.0));
        assert_eq!(high.size(), egui::vec2(24.0, 22.0));
        assert!((low.left() - plot.left() - (plot.right() - high.right())).abs() < 1e-4);
    }
}
