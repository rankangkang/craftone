//! Commands that sample the developed image: Point Color samples and the targeted adjustment tool
//! (`develop.targeted`: a vertical drag on the photo raises/lowers the tone-curve region or the
//! colour-mixer bands under the pointer; the UI sends one call per drag step inside an interaction).
//!
//! Point Color renders a small proxy with every stage *after* the sampled one neutralized, so the
//! picked colour is the one the adjustment will see (e.g. Point Color samples after the colour
//! mixer, before vibrance, grading, vignette and curves).

use lightcraft_color::perceptual::{lab_to_lch, oklab_from_2020};
use lightcraft_color::spline::MonotoneCurve;
use lightcraft_color::transfer::srgb_to_linear;
use lightcraft_color::{REC2020, SRGB};
use lightcraft_develop::{DevelopSettings, MAX_POINT_COLORS, MIXER_BANDS, PointColor, Treatment, controls};
use lightcraft_geom::Point;
use serde_json::{Value, json};

use super::{CommandSpec, bad, cmd, f64_req, has_active};
use crate::media::{DecodedSource, SourceLevel, SourceRef, source_identity};
use crate::{Result, Session};
use lightcraft_catalog::PhotoId;
use lightcraft_pipeline::sampling::{Sample, Stage};
use std::sync::Arc;

/// Long edge of the proxy rendered for sampling.
const PROBE_EDGE: usize = 384;

/// The sRGB-encoded colour (0..1) at normalized image point `(x, y)` of the active photo rendered
/// with its settings changed by `neutral`, averaged over 3 × 3 proxy pixels.
pub(crate) fn probe(s: &mut Session, c: &str, x: f64, y: f64, neutral: impl FnOnce(&mut DevelopSettings)) -> Result<[f32; 3]> {
    let id = s.active().ok_or_else(|| bad(c, "no active photo"))?;
    let src = s.source_now(id, SourceLevel::Thumb).map_err(|e| bad(c, e))?;
    let info = s.source_info(id);
    let mut d = (*s.develop_of(id).unwrap_or_default()).clone();
    neutral(&mut d);
    let req = lightcraft_pipeline::RenderRequest::fit(PROBE_EDGE, PROBE_EDGE);
    let plan = lightcraft_pipeline::plan(&src, &info, &d, &req);
    let q = plan.frame.norm_to_out(plan.w, plan.h).apply(Point::new(x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)));
    let img = lightcraft_pipeline::render(&src, &info, &d, &req).image;
    let (cx, cy) = (q.x.floor() as isize, q.y.floor() as isize);
    let mut acc = [0.0f32; 3];
    let mut n = 0.0;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (px, py) = ((cx + dx).clamp(0, img.width as isize - 1) as usize, (cy + dy).clamp(0, img.height as isize - 1) as usize);
            let p = img.data[py * img.width + px];
            for k in 0..3 {
                acc[k] += p[k] as f32 / 255.0;
            }
            n += 1.0;
        }
    }
    Ok(acc.map(|v| v / n))
}

/// sRGB-encoded → OkLCh (lightness, chroma, hue in radians) via linear Rec.2020.
pub(crate) fn encoded_to_oklch(e: [f32; 3]) -> [f32; 3] {
    let lin = SRGB.to_space(&REC2020).apply_f32(e.map(srgb_to_linear));
    lab_to_lch(oklab_from_2020(lin))
}

/// Everything after the colour mixer, neutralized (the colour Point Color sees).
pub(crate) fn after_mixer_neutral(d: &mut DevelopSettings) {
    d.color.vibrance = 0.0;
    d.color.saturation = 0.0;
    d.point_colors.clear();
    d.treatment = Treatment::Color;
    d.grading = Default::default();
    d.vignette.amount = 0.0;
    d.grain.amount = 0.0;
    d.curve = Default::default();
}

const COMMAND: &str = "develop.targeted";

#[derive(Clone, Debug, PartialEq)]
struct PointTarget {
    at: Point,
    target: String,
    channel: String,
    stage: Stage,
}

impl PointTarget {
    fn parse(p: &Value, d: &DevelopSettings) -> Result<Self> {
        let at = Point::new(f64_req(p, "x", COMMAND)?, f64_req(p, "y", COMMAND)?);
        if !(0.0..=1.0).contains(&at.x) || !(0.0..=1.0).contains(&at.y) {
            return Err(bad(COMMAND, "Choose a point inside the visible photo"));
        }
        let target = p.get("target").and_then(Value::as_str).unwrap_or("curve");
        let channel = p.get("channel").and_then(Value::as_str).unwrap_or("parametric");
        let stage = match target {
            "curve" => match channel {
                "parametric" => Stage::Parametric,
                "master" => Stage::Master,
                "red" | "green" | "blue" => Stage::Channel,
                _ => return Err(bad(COMMAND, "Unknown curve channel")),
            },
            "defringe" => Stage::Defringe,
            "hue" | "sat" | "lum" => {
                if d.treatment == Treatment::Bw
                    || d.profile.id == "lc.mono"
                    || d.profile.id.starts_with("lc.bw.")
                    || crate::pipeline::profiles::camera::monochrome(d)
                {
                    Stage::Bw
                } else {
                    Stage::Mixer
                }
            }
            _ => return Err(bad(COMMAND, "target must be curve, hue, sat, lum or defringe")),
        };
        Ok(Self { at, target: target.into(), channel: channel.into(), stage })
    }
}

#[derive(Clone, Debug)]
pub(crate) struct LockedTarget {
    point: PointTarget,
    sample: Sample,
    applied: bool,
    settings: Arc<DevelopSettings>,
    source: lightcraft_preview::Hash128,
}

/// Detached read for a canvas press. The UI schedules it on a worker. Automation uses
/// exactly the same read inline. Only develop.targeted writes an adjustment.
pub struct TargetJob {
    photo: PhotoId,
    generation: u64,
    commits: u64,
    cache: u64,
    source: lightcraft_preview::Hash128,
    input: SourceRef,
    correction: Option<crate::aidefringe::ForRender>,
    denoise: u64,
    profile: u64,
    info: lightcraft_pipeline::SourceInfo,
    settings: Arc<DevelopSettings>,
    point: PointTarget,
}

pub struct TargetRead {
    job: TargetJob,
    decoded: DecodedSource,
    sample: std::result::Result<Sample, &'static str>,
}

impl TargetJob {
    pub fn prepare(s: &mut Session, p: &Value) -> Result<Self> {
        let photo = s.active().ok_or_else(|| bad(COMMAND, "no active photo"))?;
        let item = s.catalog.photo(photo).ok_or_else(|| bad(COMMAND, "no such photo"))?.clone();
        let settings = item.develop.clone();
        let point = PointTarget::parse(p, &settings)?;
        // Match the current preview's decoded pixels, including completed AI products.
        // A pick must never launch a model or replace a missing original with a proxy.
        let correction = s.aidefringe_for_render(&item, &settings, false).map_err(|e| bad(COMMAND, e))?;
        let mut input = s.media.source_ref(&item, SourceLevel::Full);
        if matches!(&input,SourceRef::Loaded(d) if d.reduced || d.from_proxy) {
            input = s.media.source_ref_uncached(&item, SourceLevel::Full);
        }
        Ok(Self {
            photo,
            generation: s.library_generation(),
            commits: s.commits(),
            cache: s.media.rendered.generation(),
            source: source_identity(&item),
            input,
            correction,
            denoise: s.media.denoise_salt(photo, &settings),
            profile: s.media.camera_profile_salt(&settings.profile.id),
            info: s.source_info(photo),
            settings,
            point,
        })
    }

    pub fn read(self) -> std::result::Result<TargetRead, String> {
        let decoded = self.input.load_source()?;
        if decoded.from_proxy || decoded.reduced {
            return Err("Connect the original photo to sample at full resolution".into());
        }
        let src = decoded.image_for(self.settings.denoise_amount());
        let src = match &self.correction {
            Some(c) => c.apply(&src)?,
            None => src,
        };
        let info = decoded.info_or(self.info.clone());
        let sample = lightcraft_pipeline::sampling::sample(&src, &info, &self.settings, self.point.at, self.point.stage);
        Ok(TargetRead { job: self, decoded, sample })
    }
}

impl TargetRead {
    fn validate(self, s: &mut Session) -> Result<LockedTarget> {
        let j = self.job;
        if s.library_generation() != j.generation
            || s.commits() != j.commits
            || s.media.rendered.generation() != j.cache
            || s.active() != Some(j.photo)
            || s.media.denoise_salt(j.photo, &j.settings) != j.denoise
            || s.media.camera_profile_salt(&j.settings.profile.id) != j.profile
            || s.catalog.photo(j.photo).is_none_or(|p| source_identity(p) != j.source || !Arc::ptr_eq(&p.develop, &j.settings))
        {
            return Err(bad(COMMAND, "Photo changed while sampling. Pick again."));
        }
        if j.settings.ai_defringe_amount() > 0.0 {
            let item = s.catalog.photo(j.photo).ok_or_else(|| bad(COMMAND, "no such photo"))?.clone();
            let correction = s.aidefringe_for_render(&item, &j.settings, false).map_err(|e| bad(COMMAND, e))?;
            if correction.as_ref().map(|c| c.key()) != j.correction.as_ref().map(|c| c.key()) {
                return Err(bad(COMMAND, "Photo changed while sampling. Pick again."));
            }
        }
        s.media.insert_source(j.photo, SourceLevel::Full, self.decoded);
        // A missed edge should not cost another full decode on the next click.
        let sample = self.sample.map_err(|msg| bad(COMMAND, msg))?;
        Ok(LockedTarget { point: j.point, sample, applied: false, settings: j.settings, source: j.source })
    }

    pub fn lock(self, s: &mut Session) -> Result<()> {
        let photo = self.job.photo;
        let target = self.validate(s)?;
        let i = s.interaction.as_mut().filter(|i| i.photo == photo).ok_or_else(|| bad(COMMAND, "The drag has ended"))?;
        i.target = Some(target);
        Ok(())
    }
}

fn targeted(s: &mut Session, p: &Value) -> Result<Value> {
    let c = COMMAND;
    let id = s.active().ok_or_else(|| bad(c, "no active photo"))?;
    let current = s.develop_of(id).ok_or_else(|| bad(c, "no such photo"))?;
    let point = PointTarget::parse(p, &current)?;
    let delta = if point.stage == Stage::Defringe && p.get("delta").is_none() { 0.0 } else { f64_req(p, "delta", c)? };
    let mut locked = if let Some(t) = s.interaction.as_ref().and_then(|i| i.target.as_ref()).filter(|t| t.point == point) {
        if !Arc::ptr_eq(&current, &t.settings) || s.catalog.photo(id).is_none_or(|p| source_identity(p) != t.source) {
            return Err(bad(c, "Photo changed while sampling. Pick again."));
        }
        t.clone()
    } else {
        TargetJob::prepare(s, p)?.read().map_err(|e| bad(c, e))?.validate(s)?
    };
    let mut d = (*current).clone();
    let mut changed = serde_json::Map::new();
    fn nudge(changed: &mut serde_json::Map<String, Value>, d: &mut DevelopSettings, ctl: &str, by: f64) {
        let v = controls::get(d, ctl).unwrap_or(0.0) + by;
        controls::set(d, ctl, v);
        changed.insert(ctl.to_string(), json!(controls::get(d, ctl)));
    }
    let label;
    match locked.sample {
        Sample::Curve(e) => {
            let channel = point.channel.as_str();
            label = "Tone Curve";
            if channel == "parametric" {
                let v = (0.2126 * e[0] + 0.7152 * e[1] + 0.0722 * e[2]) as f64 * 100.0;
                let cv = &d.curve;
                let region = if v < cv.split_shadows {
                    "curve.shadows"
                } else if v < cv.split_mid {
                    "curve.darks"
                } else if v < cv.split_highlights {
                    "curve.lights"
                } else {
                    "curve.highlights"
                };
                nudge(&mut changed, &mut d, region, delta);
            } else {
                // point curve: move the point at the sampled input up/down (or add one there)
                let (pts, v) = match channel {
                    "red" => (&mut d.curve.red, e[0]),
                    "green" => (&mut d.curve.green, e[1]),
                    "blue" => (&mut d.curve.blue, e[2]),
                    _ => (&mut d.curve.master, 0.2126 * e[0] + 0.7152 * e[1] + 0.0722 * e[2]),
                };
                let v = v as f64;
                if pts.is_empty() {
                    *pts = vec![Point::new(0.0, 0.0), Point::new(1.0, 1.0)];
                }
                let curve = MonotoneCurve::new(&pts.iter().map(|q| (q.x, q.y)).collect::<Vec<_>>());
                let dy = delta / 255.0;
                match pts.iter().position(|q| (q.x - v).abs() < 0.03) {
                    Some(i) => pts[i].y = (pts[i].y + dy).clamp(0.0, 1.0),
                    None => {
                        let i = pts.iter().position(|q| q.x > v).unwrap_or(pts.len());
                        pts.insert(i, Point::new(v, (curve.eval(v) + dy).clamp(0.0, 1.0)));
                    }
                }
                changed.insert(format!("curve.{channel}"), json!(pts.iter().map(|q| [q.x, q.y]).collect::<Vec<_>>()));
            }
        }
        Sample::Bands(w) => {
            let bw = point.stage == Stage::Bw;
            let target = &point.target;
            let top = w.iter().cloned().fold(0.0f32, f32::max).max(1e-6);
            label = if bw { "B&W Mix" } else { "Color Mixer" };
            for (i, band) in MIXER_BANDS.iter().enumerate() {
                let k = (w[i] / top) as f64;
                if k < 0.05 {
                    continue;
                }
                let ctl = if bw { format!("bw.{band}") } else { format!("mixer.{band}.{target}") };
                nudge(&mut changed, &mut d, &ctl, delta * k);
            }
        }
        Sample::Fringe { purple, low, high, amount } => {
            label = "Defringe";
            let key = if purple { "optics.defringePurple" } else { "optics.defringeGreen" };
            if !locked.applied {
                for (suffix, v) in [("HueLo", low), ("HueHi", high), ("", amount)] {
                    let ctl = format!("{key}{suffix}");
                    controls::set(&mut d, &ctl, v);
                    changed.insert(ctl, json!(v));
                }
            }
            nudge(&mut changed, &mut d, key, delta);
        }
    }
    if d != *current {
        s.set_develop(id, d, label)?;
    }
    if let Some(settings) = s.develop_of(id)
        && let Some(i) = s.interaction.as_mut().filter(|i| i.photo == id)
    {
        locked.settings = settings;
        locked.applied = true;
        i.target = Some(locked);
    }
    Ok(Value::Object(changed))
}

fn index(p: &Value, c: &str) -> Result<usize> {
    super::index_req(p, "index", c)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "pointColor.pick",
            "Add Point Color Sample",
            [],
            None,
            "{x, y} normalized image coords — samples the colour there (max 8); returns {index, lum, chroma, hue}",
            has_active,
            |s, p| {
                let c = "pointColor.pick";
                let (x, y) = (f64_req(p, "x", c)?, f64_req(p, "y", c)?);
                let id = s.active().ok_or_else(|| bad(c, "no active photo"))?;
                if s.develop_of(id).is_some_and(|d| d.point_colors.len() >= MAX_POINT_COLORS) {
                    return Err(bad(c, format!("at most {MAX_POINT_COLORS} point colours")));
                }
                let [l, ch, h] = encoded_to_oklch(probe(s, c, x, y, after_mixer_neutral)?);
                let sample = PointColor { lum: l as f64, chroma: ch as f64, hue: (h as f64).to_degrees().rem_euclid(360.0), ..Default::default() };
                let mut d = (*s.develop_of(id).unwrap_or_default()).clone();
                d.point_colors.push(sample);
                let i = d.point_colors.len() - 1;
                s.set_develop(id, d, "Point Color")?;
                Ok(json!({"index": i, "lum": sample.lum, "chroma": sample.chroma, "hue": sample.hue}))
            }
        ),
        cmd!(
            "develop.targeted",
            "Targeted Adjustment",
            [],
            None,
            "{target: curve|hue|sat|lum|defringe, x, y (normalized image coords), delta (optional for defringe; slider units; point curves: output levels 0..255), channel?: parametric|master|red|green|blue (curve)} — samples the original for curves, mixer bands or a narrow purple/green fringe; returns the changed controls",
            has_active,
            targeted
        ),
        cmd!("pointColor.delete", "Delete Point Color Sample", [], None, "{index}", has_active, |s, p| {
            let c = "pointColor.delete";
            let i = index(p, c)?;
            let id = s.active().ok_or_else(|| bad(c, "no active photo"))?;
            let mut d = (*s.develop_of(id).unwrap_or_default()).clone();
            if i >= d.point_colors.len() {
                return Err(bad(c, "no such sample"));
            }
            d.point_colors.remove(i);
            s.set_develop(id, d, "Delete Point Color")?;
            Ok(Value::Null)
        }),
    ]
}
