//! The Edit panel's flow between SDR and HDR: pressing HDR moves the histogram and the HDR settings
//! to their new layout instead of swapping it in one frame.

use lightcraft_workspace_api::histogram::HdrBins;
#[cfg(test)]
use lightcraft_workspace_api::histogram::{morph_curve, sample, sdr_white_at};

use super::{Histogram, Rect, pos2, vec2};

/// How long the histogram and the HDR settings take to flow between their SDR and HDR layouts.
const FLOW_SECS: f32 = 0.45;

pub(super) fn hdr_histogram_key(id: super::PhotoId) -> egui::Id {
    egui::Id::unique(("hdrHistogram", id))
}

/// The photo's last SDR histogram, kept to draw the way back from the HDR layout and into it.
pub(super) fn sdr_histogram_key(id: super::PhotoId) -> egui::Id {
    egui::Id::unique(("sdrHistogram", id))
}

/// The histogram on its way between its layouts this frame.
pub(super) struct LayoutFlow {
    /// 0 (the SDR layout) to 1 (the HDR layout), eased.
    pub morph: f32,
    bins: Option<HdrBins>,
    sdr: Option<Histogram>,
    hdr: Option<Histogram>,
}

impl LayoutFlow {
    /// The flow towards the layout of `hist`, the histogram shown this frame.
    pub fn of(ctx: &egui::Context, id: super::PhotoId, hist: Option<&Histogram>) -> Self {
        let showing_hdr = hist.is_some_and(|h| h.hdr.is_some());
        let morph =
            egui::emath::easing::cubic_in_out(ctx.animate_bool_with_time(egui::Id::unique(("histogramHdrLayout", id)), showing_hdr, FLOW_SECS));
        let hdr = if showing_hdr {
            hist.cloned()
        } else if morph > 0.0 {
            ctx.data(|d| d.get_temp::<Histogram>(hdr_histogram_key(id)))
        } else {
            None
        };
        let sdr = if !showing_hdr {
            hist.cloned()
        } else if morph < 1.0 {
            ctx.data(|d| d.get_temp::<Histogram>(sdr_histogram_key(id)))
        } else {
            None
        };
        let bins = hdr.as_ref().and_then(|h| h.hdr).map(|b| HdrBins { from: b.from, stops: b.stops });
        Self { morph: if bins.is_some() { morph } else { 0.0 }, bins, sdr, hdr }
    }

    /// The HDR section's bins, while any of it is showing.
    pub fn hdr_bins(&self) -> Option<HdrBins> {
        self.bins.filter(|_| self.morph > 0.0)
    }

    /// The histogram being left, drawn alone mid-way when there is none of the new kind yet.
    pub fn leaving(&self) -> Option<&Histogram> {
        self.hdr.as_ref().filter(|_| self.morph > 0.0)
    }

    pub fn sdr(&self) -> Option<&Histogram> {
        self.sdr.as_ref()
    }

    pub fn hdr(&self) -> Option<&Histogram> {
        self.hdr.as_ref()
    }
}

/// `body` as a drawer sliding open (`open`) or shut over [`FLOW_SECS`], eased like the histogram.
pub(super) fn drawer(ui: &mut egui::Ui, id: egui::Id, open: bool, body: impl FnOnce(&mut egui::Ui)) {
    let t = egui::emath::easing::cubic_in_out(ui.ctx().animate_bool_with_time(id, open, FLOW_SECS));
    if t <= 0.0 {
        return;
    }
    let full = ui.ctx().data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
    let avail = ui.available_rect_before_wrap();
    let top = avail.top();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(avail.translate(vec2(0.0, -full * (1.0 - t)))).layout(*ui.layout()));
    if t < 1.0 {
        child.shrink_clip_rect(Rect::from_min_max(pos2(avail.left(), top), pos2(avail.right(), top + full * t)));
    }
    body(&mut child);
    let measured = child.min_rect().height();
    ui.ctx().data_mut(|d| d.insert_temp(id, measured));
    ui.advance_cursor_after_rect(Rect::from_min_size(pos2(avail.left(), top), vec2(child.min_rect().width(), measured * t)));
    ui.add_space(-ui.spacing().item_spacing.y * (1.0 - t));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Sense;

    /// The whole panel, frame by frame: the HDR button's layout change moves the histogram's height
    /// and the sliders below in small steps, both ways, and ends at the same layout it left.
    #[test]
    fn pressing_hdr_moves_the_panel_instead_of_swapping_its_layout() {
        use crate::headless::Headless;
        use crate::{LightcraftApp, Services};
        use serde_json::json;
        use std::time::{Duration, Instant};

        let widget = |h: &Headless, id: &str| h.app.widgets.iter().rev().find(|(w, _)| w == id).map(|(_, r)| *r);
        // (the histogram's height, the Exposure slider's top) at each frame until both reach `end`
        let run = |h: &mut Headless, on: bool, end: Option<f32>| {
            h.app.run("develop.hdr", json!({"enabled": on})).expect("develop.hdr");
            let (t0, mut trail) = (Instant::now(), Vec::new());
            let mut still = 0;
            while t0.elapsed() < crate::headless::test_wait(Duration::from_secs(120)) && still < 60 {
                h.step();
                std::thread::sleep(Duration::from_millis(1));
                let at = |id| widget(h, id).unwrap_or_else(|| panic!("no widget {id}"));
                let now = (at("histogram").height(), at("slider:light.exposure").top());
                still = if trail.last() == Some(&now) && end.is_none_or(|e| now.0 == e) { still + 1 } else { 0 };
                trail.push(now);
            }
            trail
        };
        let moved = |v: &[f32]| -> (usize, f32) {
            let (lo, hi) = (v.iter().copied().fold(f32::MAX, f32::min), v.iter().copied().fold(f32::MIN, f32::max));
            let steps = v.iter().filter(|x| **x > lo && **x < hi).count();
            (steps, v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max) / (hi - lo).max(1.0))
        };

        let app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services { png: None, ..Default::default() });
        let mut h = Headless::new(app, [1400.0, 1000.0], 1.0);
        let r = h.request("ui.set", json!({"view": "detail", "right": "edit", "openSections": ["light"]}), Duration::from_secs(20));
        assert_eq!(r["ok"], true, "{r}");
        h.settle(Duration::from_secs(120));
        let (sdr_h, sdr_y) = (widget(&h, "histogram").expect("histogram").height(), widget(&h, "slider:light.exposure").expect("exposure").top());

        let on = run(&mut h, true, Some(sdr_h + 26.0));
        let off = run(&mut h, false, Some(sdr_h));
        for (name, trail) in [("on", &on), ("off", &off)] {
            let heights: Vec<f32> = trail.iter().map(|t| t.0).collect();
            let tops: Vec<f32> = trail.iter().map(|t| t.1).collect();
            let (h_steps, h_jump) = moved(&heights);
            let (y_steps, y_jump) = moved(&tops);
            assert!(h_steps >= 4 && h_jump < 0.5, "{name}: the histogram's height jumped: {heights:?}");
            assert!(y_steps >= 4 && y_jump < 0.5, "{name}: the sliders jumped: {tops:?}");
        }
        assert_eq!(on.last().map(|t| t.0), Some(sdr_h + 26.0), "the legend row opened");
        assert_eq!(off.last().copied(), Some((sdr_h, sdr_y)), "back where it started");
    }

    #[test]
    fn the_hdr_settings_slide_open_and_shut() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("drawer");
        // the height the drawer takes in the layout at each frame
        let frame = |time: f64, open: bool| {
            let mut height = 0.0;
            let input = egui::RawInput { time: Some(time), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                let top = ui.cursor().top();
                drawer(ui, id, open, |ui| {
                    ui.allocate_exact_size(vec2(100.0, 40.0), Sense::hover());
                });
                height = ui.cursor().top() - top;
            });
            out.textures_delta.clear();
            height
        };
        // shut from the start: nothing; opened: it grows a little each frame up to its height
        assert_eq!(frame(0.0, false), 0.0);
        let opening: Vec<f32> = (1..=15).map(|k| frame(k as f64 * 0.05, true)).collect();
        assert!(opening.windows(2).all(|w| w[1] >= w[0]), "{opening:?}");
        assert!(opening.iter().filter(|h| **h > 0.0 && **h < 40.0).count() >= 4, "{opening:?}");
        assert!(opening[0] < 3.0, "no jump as it starts: {opening:?}");
        let spaced = 40.0 + ctx.global_style().spacing.item_spacing.y;
        assert_eq!(opening.last(), Some(&spaced));
        // and shrinks back the same way
        let closing: Vec<f32> = (16..=30).map(|k| frame(k as f64 * 0.05, false)).collect();
        assert!(closing.windows(2).all(|w| w[1] <= w[0]), "{closing:?}");
        assert!(closing.iter().filter(|h| **h > 0.0 && **h < 40.0).count() >= 4, "{closing:?}");
        assert_eq!(closing.last(), Some(&0.0));
    }

    #[test]
    fn the_histogram_flows_between_its_sdr_and_hdr_layouts() {
        let flat = |v: f32| -> [Vec<f32>; 4] { std::array::from_fn(|_| vec![v; 256]) };
        let (sdr, hdr) = (flat(0.2), flat(0.6));
        let from = 128.0;
        let x_of = |pts: &[(f32, [f32; 4])]| pts.iter().map(|p| p.0).collect::<Vec<_>>();
        // SDR: the SDR histogram across the whole plot, no HDR section
        let pts = morph_curve(Some(&sdr), Some(&hdr), from, 0.0);
        assert_eq!(pts.len(), 256);
        assert!(pts.iter().all(|p| (p.1[0] - 0.2).abs() < 1e-6));
        assert_eq!(pts.last().map(|p| p.0), Some(1.0));
        // half way: the SDR section squeezed half way to SDR white, its heights half morphed,
        // the HDR section opened beside it, joined without a gap
        let pts = morph_curve(Some(&sdr), Some(&hdr), from, 0.5);
        let x0 = sdr_white_at(from, 0.5);
        assert!((pts[255].0 - x0).abs() < 1e-6);
        assert!((pts[100].1[2] - 0.4).abs() < 1e-6);
        assert!((pts[256].1[2] - 0.6).abs() < 1e-6 && pts[256].0 > x0);
        let xs = x_of(&pts);
        assert!(xs.windows(2).all(|w| w[1] > w[0] && w[1] - w[0] < 0.02), "one continuous curve");
        assert_eq!(xs.last(), Some(&1.0));
        // HDR: the HDR histogram alone, SDR white at its bin
        let pts = morph_curve(Some(&sdr), Some(&hdr), from, 1.0);
        assert!((pts[255].0 - from / 255.0).abs() < 1e-6);
        assert!(pts.iter().all(|p| (p.1[0] - 0.6).abs() < 1e-6));
        // a missing end draws the other alone
        assert!(morph_curve(None, Some(&hdr), from, 0.3).iter().all(|p| (p.1[1] - 0.6).abs() < 1e-6));
        assert_eq!(morph_curve(Some(&sdr), None, from, 0.0).len(), 256);
        assert_eq!((sample(&[0.0, 1.0], 0.25), sample(&[0.0, 1.0], 9.0), sample(&[], 1.0)), (0.25, 1.0, 0.0));
    }
}
