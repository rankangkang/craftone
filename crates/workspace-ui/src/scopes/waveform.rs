//! Standalone Waveform view: graticule, clipping marks and note, trace texture slot and hover marker.
//! The raster measurement and texture upload stay with the host.
use craft::ui::buttons::IconButton;
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::display::Divider;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::primitives::IconSpec;
use egui::{Align2, Color32, Rect, Shape, Stroke, Ui, pos2, vec2};
use lightcraft_workspace_api::scopes::{
    ColumnGridData, ScopeAction, ScopeSpace, ScopeSpaceId, WaveformChange, WaveformChannels, WaveformData, WaveformSettings, luma_in,
};

use super::vectorscope::trace_color;
use super::{Data, Measurement, Model, SPACE_LINE, space_rows, space_wraps};
use crate::{
    icons::Icon,
    labels::Labels,
    registry,
    target::{self, IconGlyph, Target},
    theme::Tokens,
};

pub const KEYS: &[&str] = &[
    "Channels",
    "Color",
    "Graticule",
    "Clipping",
    "Gain",
    "Waveform",
    "Waveform settings",
    "Luma",
    "RGB",
    "Red",
    "Green",
    "Blue",
    "Brightness",
    "Points",
    "Guides",
    "Measuring…",
    "No waveform for this photo",
    "No clipping",
    "Clipped:",
    "Clipped: {white} % white, {black} % black",
    "Clipped: {high} % high, {low} % low",
    "Clipped: {high} % high",
    "Clipped: {low} % low",
    "{channel} {percent} % high",
    "{channel} {percent} % low",
    "Brightness of the photo against position across it, from dark at the bottom to bright at the top",
    "Red, green and blue values of the photo against position across it, from 0 at the bottom to 100 % at the top",
    "Red values of the photo against position across it, from 0 at the bottom to 100 % at the top",
    "Green values of the photo against position across it, from 0 at the bottom to 100 % at the top",
    "Blue values of the photo against position across it, from 0 at the bottom to 100 % at the top",
    "¼×",
    "½×",
    "1×",
    "2×",
    "4×",
];

/// The strip above the plot, with its name.
const HEADER: f32 = 22.0;
/// Room above and below the plot for the clipping marks, and the least room for the text under it.
const MARK: f32 = 6.0;
const NOTE: f32 = 16.0;
/// The left gutter for the 0 / 50 / 100 labels, and the room at the right.
const GUTTER: f32 = 28.0;
const RIGHT: f32 = 12.0;
/// The plot's height as a share of its width, and its bounds in points.
const ASPECT: f32 = 0.6;
const MIN_HEIGHT: f32 = 90.0;
const MAX_HEIGHT: f32 = 150.0;
/// The graticule's levels, 0..1 from the bottom; the ones labelled are the major ones.
pub const LEVELS: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
pub const LEVEL_LABELS: [&str; 5] = ["0", "", "50", "", "100"];
const GAIN_LABELS: [&str; 5] = ["¼×", "½×", "1×", "2×", "4×"];

/// The plot's width in points and the physical texel size it needs for a waveform measurement.
pub fn plot_pixels(available_width: f32, pixels_per_point: f32, columns: usize, levels: usize) -> ([f32; 2], [usize; 2]) {
    let plot_w = (available_width - GUTTER - RIGHT).max(40.0);
    let plot_h = (plot_w * ASPECT).clamp(MIN_HEIGHT, MAX_HEIGHT);
    let ppp = if pixels_per_point.is_finite() && pixels_per_point > 0.0 { pixels_per_point } else { 1.0 };
    let size = [((plot_w * ppp).ceil() as usize).clamp(1, columns.max(1)), ((plot_h * ppp).ceil() as usize).clamp(1, levels.max(1))];
    ([plot_w, plot_h], size)
}

fn channel_tones(t: &Tokens) -> [Color32; 3] {
    [t.scope_red, t.scope_green, t.scope_blue]
}

fn grid_of<'a, 'b>(data: &'a WaveformData<'b>, mode: WaveformChannels) -> &'a ColumnGridData<'b> {
    match mode {
        WaveformChannels::Red => &data.red,
        WaveformChannels::Green => &data.green,
        WaveformChannels::Blue => &data.blue,
        WaveformChannels::Luma | WaveformChannels::Rgb => &data.luma,
    }
}

/// Lines and text drawn over the dark plot, lighter than its graticule.
fn plot_ink(t: &Tokens) -> Color32 {
    t.scope_grid.lerp_to_gamma(Color32::WHITE, 0.5)
}

pub(super) fn show(ui: &mut Ui, model: &Model<'_>, text: &Labels, actions: &mut Vec<ScopeAction>) {
    let t = Tokens::get(ui.ctx());
    let plot_w = (ui.available_width() - GUTTER - RIGHT).max(40.0);
    let plot_h = (plot_w * ASPECT).clamp(MIN_HEIGHT, MAX_HEIGHT);
    let set = model.waveform;
    let width = GUTTER + plot_w + RIGHT;
    let labels = header_labels(set, text);
    let wraps = space_wraps(ui, &t, width, &labels, model.space, text);
    let header_h = HEADER + if wraps { SPACE_LINE } else { 0.0 };
    let measured_waveform = match &model.measurement {
        Measurement::Measured { data: Data::Waveform(data), .. } => Some(data),
        _ => None,
    };
    let note = measured_waveform.filter(|data| set.clipping && data.luma.columns > 0).and_then(|data| clipped_note(data, set.channels, text));
    let note_galley = note.as_ref().map(|note| ui.painter().layout(note.clone(), t.font(11.0), t.text_dim, plot_w + RIGHT));
    let note_h = note_galley.as_ref().map_or(NOTE, |g| NOTE.max(g.size().y + 4.0));
    let (r, _) = ui.allocate_exact_size(vec2(width, header_h + MARK + plot_h + MARK + note_h), egui::Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(r, 0.0, t.field);
    p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, t.divider));
    header(ui, Heading { rect: r, set, space: model.space, labels: &labels, wraps }, &t, text, actions);
    let plot = Rect::from_min_size(pos2(r.left() + GUTTER, r.top() + header_h + MARK), vec2(plot_w, plot_h));
    p.rect_filled(plot, 0.0, t.scope_plot);
    let mut clear = false;
    if let Measurement::Measured { data: Data::Waveform(data), trace } = &model.measurement
        && data.luma.columns > 0
    {
        if let Some(trace) = trace {
            p.image(trace.id, plot, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        if set.clipping {
            paint_clipping(&p, plot, data, set.channels, &t);
            clear = note.is_none();
        }
    }
    if set.graticule {
        paint_graticule(&p, plot, &t, text);
    }
    if let (Some(hover), Some([fx, _])) = (model.hover.filter(|h| h.space == model.space), model.hover_point) {
        paint_marker(&p, plot, fx, hover.rgb, set.channels, &t, model.metrics);
    }
    if let Some(g) = note_galley {
        p.galley(pos2(plot.left(), plot.bottom() + MARK + (note_h - g.size().y) / 2.0), g, t.text_dim);
    }
    let status = measured_waveform.map_or_else(
        || match &model.measurement {
            Measurement::Measuring => Some(text.text("Measuring…").to_owned()),
            Measurement::Unavailable => Some(text.text("No waveform for this photo").to_owned()),
            Measurement::Measured { .. } => None,
        },
        |_| None,
    );
    if let Some(status) = &status {
        p.text(plot.center(), Align2::CENTER_CENTER, status.as_str(), t.font(12.5), plot_ink(&t));
    }
    if target::live(ui) {
        let says = status.or_else(|| note.clone()).or_else(|| clear.then(|| text.text("No clipping").to_owned()));
        targets(ui, model.photo, plot, says.as_deref(), set.channels, text);
    }
}

fn header_labels(set: WaveformSettings, text: &Labels) -> Vec<String> {
    let mut labels = vec![text.text("Waveform").to_owned()];
    if set.channels != WaveformChannels::Luma {
        labels.push(text.text(set.channels.label()).to_owned());
    }
    if set.gain_factor() != 1.0 {
        let label = WaveformSettings::GAINS.iter().zip(GAIN_LABELS).find(|(g, _)| **g == set.gain_factor()).map_or("", |(_, l)| l);
        labels.push(text.text(label).to_owned());
    }
    labels
}

struct Heading<'a> {
    rect: Rect,
    set: WaveformSettings,
    space: ScopeSpaceId,
    labels: &'a [String],
    wraps: bool,
}

fn header(ui: &mut Ui, heading: Heading<'_>, t: &Tokens, text: &Labels, actions: &mut Vec<ScopeAction>) {
    let Heading { rect: r, set, space, labels, wraps } = heading;
    let p = ui.painter().clone();
    let y = r.top() + HEADER / 2.0 + 2.0;
    super::paint_header_labels(&p, pos2(r.left() + 12.0, y), t, labels, space, wraps, text);
    let at = Rect::from_center_size(pos2(r.right() - 18.0, y), vec2(24.0, 20.0));
    let glyph = IconGlyph(Icon::More);
    let shown = IconButton::new(IconSpec::glyph(&glyph))
        .id_salt("waveform-settings")
        .label(text.text("Waveform settings").to_owned())
        .tooltip(text.text("Waveform settings").to_owned())
        .show_at(ui, at);
    let live = target::live(ui);
    if live {
        registry::register_response("button:waveformSettings", at, &shown.response);
    }
    if live {
        let mut picked = None;
        Menu::new(text.text("Waveform settings").to_owned()).id_salt("waveform-settings-menu").opened_by(&shown.response, Trigger::Click).show(
            ui,
            |ui, _| {
                if let Some(change) = settings_menu(ui, set, space, text) {
                    picked = Some(ScopeAction::Waveform(change));
                }
            },
        );
        if let Some(action) = picked {
            actions.push(action);
        }
    }
}

fn settings_menu(ui: &mut Ui, set: WaveformSettings, space: ScopeSpaceId, text: &Labels) -> Option<WaveformChange> {
    let live = target::live(ui);
    let mut picked = None;
    let mut row = |ui: &mut Ui, label: &str, checked: bool, change: WaveformChange| {
        let shown = MenuItem::new(text.text(label).to_owned()).id_salt(("waveform-setting", label)).entry_checked(checked).keep_open(true).show(ui);
        if live && shown.ran {
            picked = Some(change);
        }
    };
    MenuItem::heading(text.text("Channels").to_owned()).show(ui);
    for mode in WaveformChannels::ALL {
        row(ui, mode.label(), set.channels == mode, WaveformChange::Channels(mode));
    }
    Divider::horizontal().show(ui);
    if set.channels == WaveformChannels::Luma {
        MenuItem::heading(text.text("Points").to_owned()).show(ui);
        row(ui, "Color", set.color, WaveformChange::Color(!set.color));
        Divider::horizontal().show(ui);
    }
    MenuItem::heading(text.text("Guides").to_owned()).show(ui);
    row(ui, "Graticule", set.graticule, WaveformChange::Graticule(!set.graticule));
    row(ui, "Clipping", set.clipping, WaveformChange::Clipping(!set.clipping));
    Divider::horizontal().show(ui);
    MenuItem::heading(text.text("Gain").to_owned()).show(ui);
    for (gain, label) in WaveformSettings::GAINS.into_iter().zip(GAIN_LABELS) {
        row(ui, label, set.gain_factor() == gain, WaveformChange::Gain(gain));
    }
    Divider::horizontal().show(ui);
    if let Some(space) = space_rows(ui, "waveformSpace", "waveform-space", space, text) {
        picked = Some(WaveformChange::Space(space));
    }
    picked
}

fn describe(mode: WaveformChannels) -> &'static str {
    match mode {
        WaveformChannels::Luma => "Brightness of the photo against position across it, from dark at the bottom to bright at the top",
        WaveformChannels::Rgb => "Red, green and blue values of the photo against position across it, from 0 at the bottom to 100 % at the top",
        WaveformChannels::Red => "Red values of the photo against position across it, from 0 at the bottom to 100 % at the top",
        WaveformChannels::Green => "Green values of the photo against position across it, from 0 at the bottom to 100 % at the top",
        WaveformChannels::Blue => "Blue values of the photo against position across it, from 0 at the bottom to 100 % at the top",
    }
}

fn targets(ui: &mut Ui, photo: lightcraft_workspace_api::PhotoRef, plot: Rect, says: Option<&str>, mode: WaveformChannels, text: &Labels) {
    let what = text.text(describe(mode));
    let shown = target::target(ui, ("waveform", photo), plot, Target::new(text.text("Waveform")).tooltip(what));
    ui.ctx().accesskit_node_builder(shown.response.id, |node| {
        if let Some(says) = says {
            node.set_value(says);
        }
        node.set_live(egui::accesskit::Live::Polite);
    });
    registry::register_response("waveform", plot, &shown.response);
}

pub fn level_y(plot: Rect, f: f32) -> f32 {
    plot.bottom() - f.clamp(0.0, 1.0) * plot.height()
}

fn paint_graticule(p: &egui::Painter, plot: Rect, t: &Tokens, text: &Labels) {
    for (f, label) in LEVELS.into_iter().zip(LEVEL_LABELS) {
        let y = level_y(plot, f);
        let line = [pos2(plot.left(), y), pos2(plot.right(), y)];
        if label.is_empty() {
            p.extend(Shape::dashed_line(&line, Stroke::new(0.8, t.scope_grid.gamma_multiply(0.6)), 4.0, 3.5));
        } else {
            p.line_segment(line, Stroke::new(1.0, t.scope_grid));
            p.text(pos2(plot.left() - 5.0, y), Align2::RIGHT_CENTER, text.text(label), t.font(10.5), t.text_dim);
        }
    }
}

fn clips(data: &WaveformData<'_>, mode: WaveformChannels, col: usize) -> (bool, bool) {
    match mode {
        WaveformChannels::Rgb => {
            let grids = [&data.red, &data.green, &data.blue];
            (grids.iter().any(|g| g.clips_high(col)), grids.iter().any(|g| g.clips_low(col)))
        }
        _ => {
            let g = grid_of(data, mode);
            (g.clips_high(col), g.clips_low(col))
        }
    }
}

fn paint_clipping(p: &egui::Painter, plot: Rect, data: &WaveformData<'_>, mode: WaveformChannels, t: &Tokens) {
    let columns = data.luma.columns;
    if columns == 0 {
        return;
    }
    let column = plot.width() / columns as f32;
    for col in 0..columns {
        let x = plot.left() + col as f32 * column;
        let width = column.max(1.0);
        let (high, low) = clips(data, mode, col);
        if high {
            p.rect_filled(Rect::from_min_size(pos2(x, plot.top() - 4.0), vec2(width, 3.0)), 0.0, t.caution);
        }
        if low {
            p.rect_filled(Rect::from_min_size(pos2(x, plot.bottom() + 1.0), vec2(width, 3.0)), 0.0, t.caution);
        }
    }
}

fn paint_marker(p: &egui::Painter, plot: Rect, fx: f32, rgb: [u8; 3], mode: WaveformChannels, t: &Tokens, space: &ScopeSpace) {
    let x = plot.left() + fx.clamp(0.0, 1.0) * plot.width();
    p.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], Stroke::new(1.0, plot_ink(t).gamma_multiply(0.7)));
    let tones = channel_tones(t);
    let dot = |value: f32, fill: Color32| {
        let at = pos2(x, level_y(plot, value));
        p.circle_filled(at, 4.0, fill);
        p.circle_stroke(at, 5.0, Stroke::new(2.5, t.canvas));
        p.circle_stroke(at, 5.0, Stroke::new(1.25, t.text));
    };
    let value = |c: usize| f32::from(rgb[c]) / 255.0;
    match mode {
        WaveformChannels::Luma => {
            let [r, g, b] = space.to_srgb8(rgb);
            dot(luma_in(rgb, space), Color32::from_rgb(r, g, b));
        }
        WaveformChannels::Rgb => (0..3).for_each(|c| dot(value(c), tones[c])),
        WaveformChannels::Red => dot(value(0), tones[0]),
        WaveformChannels::Green => dot(value(1), tones[1]),
        WaveformChannels::Blue => dot(value(2), tones[2]),
    }
}

fn percent(n: u32, total: u32) -> String {
    let share = f64::from(n) * 100.0 / f64::from(total);
    if n > 0 && share < 0.05 { "<0.1".to_string() } else { format!("{share:.1}") }
}

/// The line under the plot that says what the clipping marks show; `None` when nothing is clipped.
pub fn clipped_note(data: &WaveformData<'_>, mode: WaveformChannels, text: &Labels) -> Option<String> {
    match mode {
        WaveformChannels::Luma => {
            let g = &data.luma;
            if g.total == 0 || (g.clipped_high == 0 && g.clipped_low == 0) {
                return None;
            }
            Some(text.format(
                "Clipped: {white} % white, {black} % black",
                &[("white", percent(g.clipped_high, g.total)), ("black", percent(g.clipped_low, g.total))],
            ))
        }
        WaveformChannels::Rgb => {
            let mut parts = Vec::new();
            for (name, g) in [("Red", &data.red), ("Green", &data.green), ("Blue", &data.blue)] {
                if g.total == 0 {
                    continue;
                }
                let name = text.text(name);
                if g.clipped_high > 0 {
                    parts.push(
                        text.format("{channel} {percent} % high", &[("channel", name.to_owned()), ("percent", percent(g.clipped_high, g.total))]),
                    );
                }
                if g.clipped_low > 0 {
                    parts.push(
                        text.format("{channel} {percent} % low", &[("channel", name.to_owned()), ("percent", percent(g.clipped_low, g.total))]),
                    );
                }
            }
            (!parts.is_empty()).then(|| format!("{} {}", text.text("Clipped:"), parts.join(", ")))
        }
        WaveformChannels::Red | WaveformChannels::Green | WaveformChannels::Blue => {
            let g = grid_of(data, mode);
            if g.total == 0 || (g.clipped_high == 0 && g.clipped_low == 0) {
                return None;
            }
            Some(match (g.clipped_high > 0, g.clipped_low > 0) {
                (true, true) => text.format(
                    "Clipped: {high} % high, {low} % low",
                    &[("high", percent(g.clipped_high, g.total)), ("low", percent(g.clipped_low, g.total))],
                ),
                (true, false) => text.format("Clipped: {high} % high", &[("high", percent(g.clipped_high, g.total))]),
                _ => text.format("Clipped: {low} % low", &[("low", percent(g.clipped_low, g.total))]),
            })
        }
    }
}

/// How the points are drawn.
#[derive(Clone, Copy)]
pub struct Look {
    pub neutral: Color32,
    pub dark: bool,
    pub color: bool,
    pub gain: f32,
    pub channels: WaveformChannels,
    pub tones: [Color32; 3],
    pub space: ScopeSpace,
}

/// How opaque a cell is for `density` (0..1): the gain lifts sparse cells or dims them.
pub fn opacity(density: f32, gain: f32) -> f32 {
    (density.clamp(0.0, 1.0).powf(0.5 / gain.max(0.01)) * 0.95).clamp(0.0, 1.0)
}

fn bin_color(data: &WaveformData<'_>, look: Look, references: [f32; 4], cells: &mut dyn Iterator<Item = usize>) -> Color32 {
    let Look { neutral, dark, color, gain, channels, tones, space } = look;
    match channels {
        WaveformChannels::Luma => {
            let (mut density, mut n, mut sums) = (0.0f32, 0u64, [0u64; 3]);
            for i in cells {
                density = density.max(data.luma.density(i, references[0]));
                if let Some(count) = data.luma.counts.get(i) {
                    n += u64::from(*count);
                }
                if let Some(cell_sums) = data.sums.get(i) {
                    for (total, s) in sums.iter_mut().zip(cell_sums) {
                        *total += u64::from(*s);
                    }
                }
            }
            if n == 0 {
                return Color32::TRANSPARENT;
            }
            let mean = |s: u64| ((s + n / 2) / n).min(255) as u8;
            let [r, g, b] = trace_color([mean(sums[0]), mean(sums[1]), mean(sums[2])], &space, neutral, dark, color);
            Color32::from_rgba_unmultiplied(r, g, b, (opacity(density, gain) * 255.0) as u8)
        }
        WaveformChannels::Rgb => {
            let grids = [&data.red, &data.green, &data.blue];
            let mut density = [0.0f32; 3];
            for i in cells {
                for (k, (d, g)) in density.iter_mut().zip(grids).enumerate() {
                    *d = d.max(g.density(i, references[k + 1]));
                }
            }
            let o = density.map(|d| if d > 0.0 { opacity(d, gain) } else { 0.0 });
            let top = o[0].max(o[1]).max(o[2]);
            if top <= 0.0 {
                return Color32::TRANSPARENT;
            }
            let sum = |k: usize| (0..3).map(|c| f32::from(tones[c].to_array()[k]) * o[c]).sum::<f32>().min(255.0).round() as u8;
            Color32::from_rgba_premultiplied(sum(0), sum(1), sum(2), (top * 255.0).round() as u8)
        }
        WaveformChannels::Red | WaveformChannels::Green | WaveformChannels::Blue => {
            let grid = grid_of(data, channels);
            let reference = match channels {
                WaveformChannels::Red => references[1],
                WaveformChannels::Green => references[2],
                _ => references[3],
            };
            let density = cells.map(|i| grid.density(i, reference)).fold(0.0f32, f32::max);
            if density <= 0.0 {
                return Color32::TRANSPARENT;
            }
            let tone = tones[match channels {
                WaveformChannels::Red => 0,
                WaveformChannels::Green => 1,
                _ => 2,
            }];
            Color32::from_rgba_unmultiplied(tone.r(), tone.g(), tone.b(), (opacity(density, gain) * 255.0) as u8)
        }
    }
}

/// Render the waveform's density image for upload by the host.
pub fn density_image(data: &WaveformData<'_>, size: [usize; 2], look: Look) -> egui::ColorImage {
    let (c, l) = (data.luma.columns, data.luma.levels);
    if c == 0 || l == 0 {
        return egui::ColorImage { size: [0, 0], source_size: vec2(0.0, 0.0), pixels: Vec::new() };
    }
    let (w, h) = (size[0].clamp(1, c), size[1].clamp(1, l));
    let references = [data.luma.reference(), data.red.reference(), data.green.reference(), data.blue.reference()];
    let mut pixels = Vec::with_capacity(w * h);
    for oy in 0..h {
        for ox in 0..w {
            let mut cells = (oy * l / h..(oy + 1) * l / h).flat_map(move |row| (ox * c / w..(ox + 1) * c / w).map(move |col| row * c + col));
            pixels.push(bin_color(data, look, references, &mut cells));
        }
    }
    egui::ColorImage { size: [w, h], source_size: vec2(w as f32, h as f32), pixels }
}
