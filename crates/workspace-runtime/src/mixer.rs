//! Color Mixer / Point Color snapshots, hidden-tool rules and registered-command adaptation.
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    develop::{DevelopSettings, MAX_POINT_COLORS, Treatment},
};
use lightcraft_workspace_api::{
    PhotoRef,
    mixer::{Action, Adjust, Band, Group, Mixer, SPOKEN, Tab, Targeted, Tool},
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// UI-owned mixer choices that affect the displayed model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub tab: Tab,
    pub adjust: Adjust,
    pub group: Group,
    pub band: Band,
    pub point_color: usize,
    pub tool: Option<Tool>,
    pub visualize_range: bool,
}

impl Default for State {
    fn default() -> Self {
        Self { tab: Tab::Mixer, adjust: Adjust::Hsl, group: Group::Hue, band: Band::Red, point_color: 0, tool: None, visualize_range: false }
    }
}

struct Snapshot {
    photo: PhotoRef,
    settings: Arc<DevelopSettings>,
    state: State,
    view: Arc<Mixer>,
}

/// Bounded single-snapshot cache for one Color Mixer / Point Color section.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, photo: PhotoRef, state: State) -> Option<Arc<Mixer>> {
        let id = crate::photos::resolve(s, photo).ok()?;
        let settings = s.develop_of(id)?;
        if let Some(old) = &self.snapshot
            && old.photo == photo
            && old.state == state
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let view = Arc::new(build(photo, &settings, state));
        self.snapshot = Some(Snapshot { photo, settings, state, view: view.clone() });
        Some(view)
    }
}

/// Uncached read for adapters and tests that already hold a live session.
pub fn read(s: &Session, photo: PhotoRef, state: State) -> Option<Mixer> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    Some(build(photo, &settings, state))
}

fn build(photo: PhotoRef, d: &DevelopSettings, state: State) -> Mixer {
    let bw = is_bw(d);
    let samples = &d.point_colors;
    let point_color_index = if samples.is_empty() { state.point_color } else { state.point_color.min(samples.len() - 1) };
    let point_colors = samples.iter().map(|p| oklch_color(p.lum, p.chroma, p.hue)).collect();
    let scalars = scalars(d, bw, state, point_color_index);
    Mixer {
        photo,
        bw,
        tab: state.tab,
        adjust: state.adjust,
        group: state.group,
        band: state.band,
        point_color_index,
        tool: state.tool.filter(|tool| tool_visible(bw, state.tab, state.adjust, state.group, *tool)),
        band_colors: lightcraft_workspace_api::mixer::BAND_COLORS,
        point_colors,
        max_point_colors: MAX_POINT_COLORS,
        visualize_range: state.visualize_range,
        scalars,
    }
}

fn scalars(d: &DevelopSettings, bw: bool, state: State, point_color_index: usize) -> Vec<lightcraft_workspace_api::edit::Scalar> {
    let mut rows = Vec::new();
    if state.tab == Tab::Point && !bw {
        if d.point_colors.get(point_color_index).is_some() {
            for key in ["hueShift", "satShift", "lumShift", "variance", "range", "hueRange", "satRange", "lumRange"] {
                let exact = format!("pointColor.{point_color_index}.{key}");
                if let Some(mut row) = crate::edit::scalar(d, &exact, true) {
                    row.id = Some(exact);
                    rows.push(row);
                }
            }
        }
        return rows;
    }
    if bw {
        let id = format!("bw.{}", state.band.key());
        if let Some(row) = crate::edit::scalar(d, &id, true) {
            rows.push(row);
        }
        return rows;
    }
    if state.adjust == Adjust::Color {
        for target in Targeted::ALL {
            let id = format!("mixer.{}.{}", state.band.key(), target.key());
            if let Some(row) = crate::edit::scalar(d, &id, true) {
                rows.push(row);
            }
        }
        return rows;
    }
    let groups: &[Group] = match state.group {
        Group::Sat => &[Group::Sat],
        Group::Lum => &[Group::Lum],
        Group::All => &[Group::Hue, Group::Sat, Group::Lum],
        Group::Hue => &[Group::Hue],
    };
    for &group in groups {
        let target = match group {
            Group::Hue => Targeted::Hue,
            Group::Sat => Targeted::Sat,
            _ => Targeted::Lum,
        };
        for band in Band::ALL {
            let id = format!("mixer.{}.{}", band.key(), target.key());
            if let Some(mut row) = crate::edit::scalar(d, &id, true) {
                row.label = band.name();
                row.spoken = Some(SPOKEN[band.index()][target.index()]);
                rows.push(row);
            }
        }
    }
    rows
}

/// Whether the settings render in black & white.
pub fn is_bw(d: &DevelopSettings) -> bool {
    d.treatment == Treatment::Bw
        || d.profile.id == "lc.mono"
        || d.profile.id.starts_with("lc.bw.")
        || lightcraft_engine::pipeline::profiles::camera::monochrome(d)
}

/// Whether a mixer-owned tool is still reachable from the current layout.
pub fn tool_visible(bw: bool, tab: Tab, adjust: Adjust, group: Group, tool: Tool) -> bool {
    match tool {
        Tool::PointColor => !bw && tab == Tab::Point,
        Tool::Targeted(target) => {
            if bw {
                target == Targeted::Lum
            } else {
                tab != Tab::Point && (adjust == Adjust::Color || group == Group::All || group == target.group())
            }
        }
    }
}

/// Display colour of an OkLCh sample (lightness, chroma, hue in degrees).
pub fn oklch_color(l: f64, c: f64, h_deg: f64) -> [u8; 3] {
    use lightcraft_engine::color::perceptual::{lch_to_lab, oklab_to_2020};
    if !l.is_finite() || !c.is_finite() || !h_deg.is_finite() {
        return [0, 0, 0];
    }
    let lin = oklab_to_2020(lch_to_lab([l as f32, c as f32, (h_deg as f32).to_radians()]));
    let s = lightcraft_engine::color::REC2020.to_space(&lightcraft_engine::color::SRGB).apply_f32(lin);
    s.map(|v| (lightcraft_engine::color::transfer::linear_to_srgb(v.clamp(0.0, 1.0)) * 255.0).round() as u8)
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

/// Map one mixer or Point Color action to a registered engine command, or a UI-only no-op.
pub fn command(s: &Session, action: &Action) -> Result<Option<Command>, String> {
    match action {
        Action::SetTab { photo, .. }
        | Action::SetAdjust { photo, .. }
        | Action::SetGroup { photo, .. }
        | Action::SetBand { photo, .. }
        | Action::ToggleTargeted { photo, .. }
        | Action::TogglePointColorPicker { photo }
        | Action::SetVisualizeRange { photo, .. } => {
            active_photo(s, *photo)?;
            Ok(None)
        }
        Action::SelectPointColor { photo, index } => {
            let id = active_photo(s, *photo)?;
            if s.develop_of(id).is_none_or(|d| *index >= d.point_colors.len()) {
                return Err("Select a point color sample".into());
            }
            Ok(None)
        }
        Action::AutoBwMix { photo } => {
            active_photo(s, *photo)?;
            Ok(Some(("develop.autoBwMix", json!({}))))
        }
        Action::DeletePointColor { photo, index } => {
            let id = active_photo(s, *photo)?;
            if s.develop_of(id).is_none_or(|d| *index >= d.point_colors.len()) {
                return Err("Select a point color sample".into());
            }
            Ok(Some(("pointColor.delete", json!({"index": index}))))
        }
    }
}
