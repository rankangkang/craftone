//! Curve evaluation and command adaptation stay with the live engine.
use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    develop::{ControlSpec, DevelopSettings, Section, Track},
    pipeline::{PARAM_AMOUNTS, ParametricGraph, curve_stage::PointGraph},
};
use lightcraft_workspace_api::{
    curve::{Action, Channel, Graph, Point, Preset, Presets, Probe, Request},
    edit::{Object, Scalar, Target},
};
use serde_json::json;
use std::sync::Arc;

enum Kernel {
    Parametric(Box<ParametricGraph>),
    Point(PointGraph),
}
struct Entry {
    settings: Arc<DevelopSettings>,
    graph: Arc<Graph>,
    kernel: Kernel,
}
#[derive(Default)]
pub struct Cache {
    global: Option<Entry>,
    mask: Option<Entry>,
    histogram: Option<(lightcraft_workspace_api::PhotoRef, u64, Channel, [f32; 256])>,
}
impl Cache {
    pub fn read(&mut self, s: &Session, photo: PhotoId, object: Object, channel: Channel) -> Option<Arc<Graph>> {
        let d = s.develop_of(photo)?;
        let target = Target { photo: crate::photos::key(s, photo), object };
        let slot = if matches!(object, Object::Mask(_)) { &mut self.mask } else { &mut self.global };
        if let Some(old) = slot
            && old.graph.target == target
            && old.graph.channel == channel
            && Arc::ptr_eq(&old.settings, &d)
        {
            return Some(old.graph.clone());
        }
        let points = points(&d, object, channel)?;
        let kernel = if channel == Channel::Parametric {
            Kernel::Parametric(Box::new(ParametricGraph::new(&d)))
        } else {
            Kernel::Point(PointGraph::new(&points.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>()))
        };
        let line = (0..=96)
            .map(|i| {
                let x = i as f64 / 96.;
                Point::new(
                    x,
                    match &kernel {
                        Kernel::Parametric(m) => m.at(x),
                        Kernel::Point(m) => m.eval(x).clamp(0., 1.),
                    },
                )
            })
            .collect();
        let controls = if object == Object::Global {
            PARAM_AMOUNTS
                .iter()
                .rev()
                .copied()
                .filter(|_| channel == Channel::Parametric)
                .chain(["curve.refineSaturation"])
                .filter_map(|id| crate::edit::scalar(&d, id, true))
                .collect()
        } else {
            Vec::new()
        };
        let graph = Arc::new(Graph { target, channel, points, line, controls });
        *slot = Some(Entry { settings: d, graph: graph.clone(), kernel });
        Some(graph)
    }
    pub fn probe(&self, graph: &Graph, x: Option<f64>) -> Option<Probe> {
        let x = x.filter(|x| x.is_finite())?.clamp(0., 1.);
        let entry = if matches!(graph.target.object, Object::Mask(_)) { self.mask.as_ref()? } else { self.global.as_ref()? };
        if !std::ptr::eq(entry.graph.as_ref(), graph) {
            return None;
        }
        Some(match &entry.kernel {
            Kernel::Parametric(m) => {
                let region = m.region_at(x);
                Probe { x, y: m.at(x), region, amount: m.amount(region) }
            }
            Kernel::Point(m) => Probe { x, y: m.eval(x), region: 0, amount: 0. },
        })
    }
}
fn points(d: &DevelopSettings, object: Object, channel: Channel) -> Option<Vec<Point>> {
    let identity = || vec![Point::new(0., 0.), Point::new(1., 1.)];
    if let Object::Mask(id) = object {
        let m = d.masks.iter().find(|m| m.id == id)?;
        let Some(c) = &m.adjust.curves else {
            return Some(identity());
        };
        let p = match channel {
            Channel::Red => &c.red,
            Channel::Green => &c.green,
            Channel::Blue => &c.blue,
            Channel::Luma => &c.luma,
            _ => return None,
        };
        return Some(if p.len() < 2 { identity() } else { p.iter().map(|p| Point::new(p[0], p[1])).collect() });
    }
    if object != Object::Global || channel == Channel::Luma {
        return None;
    }
    let p = match channel {
        Channel::Red => &d.curve.red,
        Channel::Green => &d.curve.green,
        Channel::Blue => &d.curve.blue,
        _ => &d.curve.master,
    };
    let mut p: Vec<_> = p.iter().filter(|p| p.x.is_finite() && p.y.is_finite()).map(|p| Point::new(p.x, p.y)).collect();
    p.sort_by(|a, b| a.x.total_cmp(&b.x));
    Some(if p.len() < 2 { identity() } else { p })
}
pub fn presets(s: &Session, d: &DevelopSettings, can_import: bool, save_service: bool) -> Presets {
    use lightcraft_engine::cmd::curves::{all_presets, matching_preset};
    Presets {
        entries: all_presets(s).into_iter().map(|p| Preset { name: p.name, builtin: p.builtin }).collect(),
        current: matching_preset(s, &d.curve),
        can_import,
        can_export: save_service && !s.curve_presets.is_empty(),
    }
}
pub fn validate(s: &Session, target: Target, channel: Channel) -> Result<(), String> {
    crate::photos::resolve(s, target.photo)?;
    if !crate::edit::current(s, target, 0) {
        return Err("The editing target has changed".into());
    }
    let allowed = match target.object {
        Object::Global => channel != Channel::Luma,
        Object::Mask(_) => !matches!(channel, Channel::Master | Channel::Parametric),
        _ => false,
    };
    if !allowed {
        return Err("Unknown curve channel".into());
    }
    Ok(())
}
impl Cache {
    pub fn command(&mut self, s: &Session, request: &Request) -> Result<crate::edit::Command, String> {
        validate(s, request.target, request.channel)?;
        let ch = request.channel.key();
        let write = |points: Vec<Point>| -> Result<crate::edit::Command, String> {
            if points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
                return Err("Curve points must be finite".into());
            }
            let values: Vec<_> = points.iter().map(|p| [p.x, p.y]).collect();
            Ok(match request.target.object {
                Object::Mask(id) => ("mask.adjust", json!({"id":id,"values":{"curves":{(ch):values}}})),
                _ => ("develop.curve", json!({"channel":ch,"points":values})),
            })
        };
        if matches!(request.target.object, Object::Mask(_))
            && matches!(
                request.action,
                Action::Parametric { .. }
                    | Action::ApplyPreset(_)
                    | Action::DeletePreset(_)
                    | Action::SavePreset
                    | Action::ImportPresets
                    | Action::ExportPresets
            )
        {
            return Err("Select a global curve".into());
        }
        Ok(match &request.action {
            Action::Points(p) => return write(p.clone()),
            Action::Insert { interval } => {
                let graph = self.read(s, PhotoId(request.target.photo.id), request.target.object, request.channel).ok_or("Select a curve")?;
                let mut p = graph.points.clone();
                let a = p.get(*interval).ok_or("Select an interval")?;
                let b = p.get(interval + 1).ok_or("Select an interval")?;
                let x = (a.x + b.x) * 0.5;
                let probe = self.probe(&graph, Some(x)).ok_or("Select a curve")?;
                p.insert(interval + 1, Point::new(x, probe.y));
                return write(p);
            }
            Action::Parametric { region, x, from, delta } => {
                if request.channel != Channel::Parametric || !x.is_finite() || !from.is_finite() || !delta.is_finite() {
                    return Err("Invalid parametric curve gesture".into());
                }
                let control = PARAM_AMOUNTS.get(*region).ok_or("Unknown curve region")?;
                self.read(s, PhotoId(request.target.photo.id), request.target.object, request.channel).ok_or("Select a curve")?;
                let Some(Entry { kernel: Kernel::Parametric(model), .. }) = &self.global else {
                    return Err("Select a parametric curve".into());
                };
                let value = model.dragged_amount(*region, *x, *from, *delta);
                ("develop.set", json!({"control":control,"value":value}))
            }
            Action::ResetChannel => {
                if matches!(request.target.object, Object::Mask(_)) {
                    return write(Vec::new());
                } else {
                    ("curve.reset", json!({"channel":ch}))
                }
            }
            Action::ResetAll => match request.target.object {
                Object::Mask(id) => ("mask.adjust", json!({"id":id,"values":{"curves":null}})),
                _ => ("curve.reset", json!({"channel":"all"})),
            },
            Action::ApplyPreset(name) => ("curve.applyPreset", json!({"name":name})),
            Action::DeletePreset(name) => ("curve.deletePreset", json!({"name":name})),
            Action::ImportPresets => ("file.importCurvePresets", json!({})),
            Action::ExportPresets => ("file.exportCurvePresets", json!({})),
            Action::InteriorPointNotice | Action::Begin | Action::End { .. } | Action::SavePreset => {
                return Err("This curve request belongs to the host interaction lifecycle".into());
            }
        })
    }
    pub fn histogram(
        &mut self,
        photo: lightcraft_workspace_api::PhotoRef,
        key: u64,
        channel: Channel,
        source: &[u32],
        sdr_bins: usize,
    ) -> [f32; 256] {
        if let Some((owner, old, ch, profile)) = &self.histogram
            && *owner == photo
            && *old == key
            && *ch == channel
        {
            return *profile;
        }
        let profile = histogram_profile(source, sdr_bins);
        self.histogram = Some((photo, key, channel, profile));
        profile
    }
}
pub fn point_spec(points: &[Point], index: usize, axis: usize) -> Option<ControlSpec> {
    let p = points.get(index)?;
    if points.len() < 2 || axis > 1 {
        return None;
    }
    let (id, label) = if axis == 0 { ("maskCurveInput", "Input") } else { ("maskCurveOutput", "Output") };
    Some(ControlSpec {
        id,
        label,
        section: Section::Curve,
        min: 0.,
        max: 255.,
        default: if axis == 0 { 255. * index as f64 / (points.len() - 1) as f64 } else { 255. * p.x },
        step: 1.,
        decimals: 0,
        track: Track::Plain,
    })
}
pub fn point_rows(points: &[Point], index: usize) -> Vec<Scalar> {
    (0..2)
        .filter_map(|axis| {
            let spec = point_spec(points, index, axis)?;
            let p = points.get(index)?;
            let v = if axis == 0 { p.x } else { p.y } * 255.;
            Some(Scalar {
                parameter: crate::edit::parameter(&spec, v, true),
                label: spec.label,
                id: None,
                spoken: None,
                shown: crate::edit::shown_value(&spec, v),
                ramp: crate::edit::ramp(&spec.track),
            })
        })
        .collect()
}
/// Peak-normalized SDR samples; HDR bins outside the curve input are excluded.
pub fn histogram_profile(source: &[u32], sdr_bins: usize) -> [f32; 256] {
    let bins = sdr_bins.clamp(2, 256);
    let samples: [f32; 256] = std::array::from_fn(|i| {
        let j = i * (bins - 1) / 255;
        let start = j.saturating_sub(2);
        let end = (j + 3).min(bins);
        let sum: f32 = (start..end).map(|k| source.get(k).copied().unwrap_or(0) as f32).sum();
        sum / (end - start) as f32
    });
    let peak = samples.iter().copied().fold(1.0_f32, f32::max);
    samples.map(|v| (v / peak).sqrt())
}
