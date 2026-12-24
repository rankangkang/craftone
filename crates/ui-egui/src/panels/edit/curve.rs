//! Thin assembly of the independent curve view, engine requests and native preset dialogs.
#[cfg(test)]
use super::DevelopSettings;
use super::{LightcraftApp, PhotoId, Slot, json};
#[cfg(test)]
use super::{Pos2, Rect, pos2};
use crate::workspace::editing;
#[cfg(test)]
use lightcraft_geom::Point;
use lightcraft_workspace_api::{
    curve::{Action, Channel, Graph, Histogram, HistogramStatus, Request},
    edit::{Adjustment, Object},
};
use lightcraft_workspace_runtime::{curve as runtime, edit};
use lightcraft_workspace_ui::{curve as view, labels::Labels};

fn curve_input_histogram(app: &mut LightcraftApp, id: PhotoId, channel: &str) -> Option<[f32; 256]> {
    use lightcraft_engine::pipeline::curve_input::{CurveInput, EDGE};
    let input = match channel {
        "master" => CurveInput::Master,
        "red" => CurveInput::Red,
        "green" => CurveInput::Green,
        "blue" => CurveInput::Blue,
        "parametric" => CurveInput::Parametric,
        _ => CurveInput::Master,
    };
    let photo = lightcraft_workspace_runtime::photos::key(app.runtime().session(), id);
    let job = app
        .runtime_mut()
        .session_mut()
        .thumb_job(id, EDGE)?
        .with_hidden_grading(app.ui.grading_hidden_for_ref(photo))
        .with_proof(app.ui.soft_proof.then_some(app.ui.proof));
    let job = app.renderer.curve_input_job(job, input);
    let job = app.renderer.job_for(Slot::CurveHistogram, job);
    let key = job.key;
    app.renderer.request(Slot::CurveHistogram, job, 90);
    let h = app.renderer.curve_histogram.as_ref().filter(|h| h.0 == id && h.1 == key)?;
    let channel = Channel::from_key(channel)?;
    Some(app.caches.curve.histogram(
        lightcraft_workspace_runtime::photos::key(app.runtime().session(), id),
        key,
        channel,
        histogram_counts(&h.2, channel),
        h.2.hdr.map_or(256, |h| h.from),
    ))
}

fn histogram_counts(h: &lightcraft_raster::Histogram, channel: Channel) -> &[u32] {
    match channel {
        Channel::Red => &h.r,
        Channel::Green => &h.g,
        Channel::Blue => &h.b,
        _ => &h.luma,
    }
}

pub(super) fn set_tat(app: &mut LightcraftApp, ctx: &egui::Context, tool: &str, active: bool) {
    if active {
        app.ui.tool.clear();
    } else {
        app.ui.tool = tool.to_string();
        app.toast(ctx, crate::i18n::tr("Targeted adjustment on: drag up or down on the photo · Esc to stop"));
    }
}

fn words(ui: &egui::Ui) -> std::sync::Arc<Labels> {
    let key = egui::Id::unique("workspace-curve-text");
    let language = crate::i18n::language();
    if let Some((_, text)) = ui.data(|d| d.get_temp::<(crate::i18n::Locale, std::sync::Arc<Labels>)>(key)).filter(|(locale, _)| *locale == language) {
        return text;
    }
    let mut keys = view::KEYS.to_vec();
    keys.extend(lightcraft_workspace_ui::basic::KEYS);
    keys.extend(["Highlights", "Lights", "Darks", "Shadows", "Refine Saturation", "Input", "Output"]);
    let text = std::sync::Arc::new(Labels::new(keys.into_iter().map(|key| {
        let value = match key {
            "{name} value" => crate::i18n::tr_format!("{name} value", name = "{name}"),
            "{name} — double-click to reset it" => crate::i18n::tr_format!("{name} — double-click to reset it", name = "{name}"),
            "Reset {name}" => crate::i18n::tr_format!("Reset {name}", name = "{name}"),
            "Reset {} Channel" => crate::i18n::tr_format!("Reset {} Channel", "{}"),
            "Enter a number from {min} to {max}. Esc cancels." => {
                crate::i18n::tr_format!("Enter a number from {min} to {max}. Esc cancels.", min = "{min}", max = "{max}")
            }
            _ => crate::i18n::tr(key).to_owned(),
        };
        (key, value)
    })));
    ui.data_mut(|d| d.insert_temp(key, (language, text.clone())));
    text
}
fn apply(app: &mut LightcraftApp, ui: &egui::Ui, graph: &Graph, actions: Vec<Action>) {
    if lightcraft_workspace_ui::form::measuring(ui) {
        return;
    }
    let control = if graph.channel == Channel::Parametric { "curve-param" } else { "curve-point" };
    let label = if graph.channel == Channel::Parametric {
        "Parametric Curve"
    } else if matches!(graph.target.object, Object::Mask(_)) {
        "Mask Curve"
    } else {
        "Tone Curve"
    };
    let mut allowed = true;
    for action in actions {
        if let Err(e) = runtime::validate(app.runtime().session(), graph.target, graph.channel) {
            app.ui.status = e;
            break;
        }
        match action {
            Action::Begin => allowed = editing::begin(app, control, label, graph.target.object),
            Action::End { cancel } => editing::close(app, control, cancel),
            Action::InteriorPointNotice => app.toast(ui.ctx(), crate::i18n::tr("Select an interior point to delete it")),
            Action::SavePreset => {
                crate::panels::dialogs::prompt(app, "Save Point Curve Preset", "Preset name", "", "curve.savePreset", json!({}), "name")
            }
            action if allowed => {
                let command = {
                    let (runtime, caches) = app.split_runtime_caches();
                    caches.curve.command(runtime.session(), &Request { target: graph.target, channel: graph.channel, action })
                };
                if let Err(e) = command.and_then(|(id, p)| app.run(id, p)) {
                    app.toast_error(ui.ctx(), e);
                }
            }
            _ => {}
        }
    }
}
pub(super) fn curve_editor(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let text = words(ui);
    let channel = Channel::from_key(&app.ui.curve_channel).filter(|ch| *ch != Channel::Luma);
    let Some(owner) = edit::target(app.runtime().session(), Object::Global) else { return };
    let changed = view::header(ui, owner, channel, app.ui.tool == "tat:curve", &text);
    if let Some(ch) = changed.channel {
        app.ui.curve_channel = ch.key().into();
    }
    if changed.targeted {
        set_tat(app, ui.ctx(), "tat:curve", app.ui.tool == "tat:curve");
    }
    let channel = changed.channel.or(channel).unwrap_or(Channel::Master);
    let graph = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.curve.read(runtime.session(), id, Object::Global, channel)
    };
    let Some(graph) = graph else { return };
    if changed.reset.is_some() {
        apply(app, ui, &graph, vec![Action::ResetChannel]);
    }
    graph_view(app, ui, id, Object::Global, channel, &text);
}
pub(super) fn mask_curve(app: &mut LightcraftApp, ui: &mut egui::Ui, mid: u32) {
    let Some(id) = app.runtime().active_photo_id() else { return };
    let text = words(ui);
    let Some(owner) = edit::target(app.runtime().session(), Object::Mask(mid)) else { return };
    let channel = view::mask_channel(ui, owner, &text, crate::workspace::in_workspace(ui.ctx()));
    graph_view(app, ui, id, Object::Mask(mid), channel, &text);
    let graph = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.curve.read(runtime.session(), id, Object::Mask(mid), channel)
    };
    if let Some(graph) = graph {
        let actions = view::mask_reset(ui, &graph, &text);
        apply(app, ui, &graph, actions);
    }
}
fn graph_view(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, object: Object, channel: Channel, text: &Labels) {
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.curve.read(runtime.session(), id, object, channel)
    };
    let Some(model) = model else { return };
    let histogram = if object == Object::Global {
        let h = if lightcraft_workspace_ui::target::live(ui) { curve_input_histogram(app, id, channel.key()) } else { None };
        let status = if h.is_some() {
            HistogramStatus::Sampled
        } else if app.renderer.failure_of(Slot::CurveHistogram, id).is_some() && !app.renderer.is_pending(Slot::CurveHistogram) {
            HistogramStatus::Unavailable
        } else {
            HistogramStatus::Loading
        };
        Some(Histogram { status, profile: h })
    } else {
        None
    };
    let mut surface = view::surface(ui, &model, histogram.as_ref(), text);
    let probes = surface.probe_x(ui).map(|x| app.caches.curve.probe(&model, x));
    let control = if channel == Channel::Parametric { "curve-param" } else { "curve-point" };
    let region = view::interact(ui, &model, &mut surface, probes, editing::live(app, control));
    apply(app, ui, &model, std::mem::take(&mut surface.actions));
    if let Some(region) = region
        && let Some(d) = app.runtime().session().develop_of(id)
        && let Some(&id) = lightcraft_pipeline::PARAM_AMOUNTS.get(region)
        && let Some(s) = lightcraft_develop::controls::find(id)
        && let Some(v) = lightcraft_develop::controls::get(&d, id)
    {
        view::caption(ui, &surface, s.label, v);
    }
    if let Object::Mask(mid) = object {
        let model = {
            let (runtime, caches) = app.split_runtime_caches();
            caches.curve.read(runtime.session(), id, object, channel)
        };
        let Some(model) = model else { return };
        let (actions, index, rows) = view::point_bar(ui, &model, text, crate::workspace::in_workspace(ui.ctx()));
        apply(app, ui, &model, actions);
        if rows {
            let controls = runtime::point_rows(&model.points, index);
            show_rows(app, ui, &model, &controls, Some((mid, index)), text);
        }
    } else {
        let Some(d) = app.runtime().session().develop_of(id) else { return };
        let presets = runtime::presets(
            app.runtime().session(),
            &d,
            app.services.pick_curve_preset_files.is_some(),
            app.services.save_curve_preset_file.is_some(),
        );
        let actions = view::footer(ui, model.target.photo, &presets, text);
        apply(app, ui, &model, actions);
        let refreshed = {
            let (runtime, caches) = app.split_runtime_caches();
            caches.curve.read(runtime.session(), id, object, channel)
        };
        if let Some(model) = refreshed {
            show_rows(app, ui, &model, &model.controls, None, text);
        }
    }
}
fn show_rows(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    model: &Graph,
    controls: &[lightcraft_workspace_api::edit::Scalar],
    point: Option<(u32, usize)>,
    text: &Labels,
) {
    let salt =
        point.map_or_else(|| egui::Id::unique(app.runtime().active_photo_id()), |(mid, index)| egui::Id::unique((mid, model.channel.key(), index)));
    let scope = crate::workspace::parameter_scope(ui, salt);
    let ctx = ui.ctx().clone();
    for placed in view::rows(ui, controls, scope, text, crate::widgets::text_field::options(&ctx)) {
        let Some(s) = controls.get(placed.index) else { continue };
        let spec = match point {
            Some((_, index)) => runtime::point_spec(&model.points, index, placed.index),
            None => lightcraft_develop::controls::find(s.parameter.id).copied(),
        };
        let Some(spec) = spec else { continue };
        if placed.entry.focused {
            crate::widgets::note_slider_focus(ui.ctx(), placed.row.id);
        }
        let control_id = s.id.as_deref().unwrap_or(s.parameter.id);
        let mut input = placed.entry.input;
        crate::widgets::take_workspace_nudge(ui, if point.is_some() { spec.id } else { control_id }, placed.row.track.enabled(), &mut input);
        let mut out = crate::widgets::SliderOut { drag_started: input.begin, drag_stopped: input.end, cancelled: input.cancel, value: None };
        if let Some(motion) = input.motion {
            let v = edit::resolve(&spec, s.parameter.value, motion);
            if (v - s.parameter.value).abs() > 1e-12 || matches!(motion, lightcraft_workspace_api::edit::Motion::Reset) {
                out.value = Some(v);
            } else if input.begin && input.end {
                out = crate::widgets::SliderOut::default();
            }
        }
        let value = out.value.unwrap_or(s.parameter.value);
        let display = out.value.map(|v| edit::shown_value(&spec, v));
        lightcraft_workspace_ui::basic::paint(
            ui,
            &placed,
            s,
            edit::parameter(&spec, value, s.parameter.enabled),
            display.as_deref().unwrap_or(&s.shown),
            text,
        );
        if !lightcraft_workspace_ui::form::measuring(ui) && runtime::validate(app.runtime().session(), model.target, model.channel).is_ok() {
            let adjustment = match point {
                Some((mask, index)) => Adjustment::CurvePoint { mask, channel: model.channel.key(), point: index, axis: placed.index },
                None => Adjustment::Global(control_id),
            };
            editing::apply(app, &spec, out, adjustment);
        }
    }
}
#[cfg(test)]
fn curve_reset_menu(app: &mut LightcraftApp, ui: &mut egui::Ui, ch: &str) {
    let Some(id) = app.session.active() else { return };
    let Some(ch) = Channel::from_key(ch) else { return };
    let Some(graph) = app.caches.curve.read(&app.session, id, Object::Global, ch) else { return };
    let text = words(ui);
    let actions = view::reset_menu(ui, ch, &text);
    apply(app, ui, &graph, actions);
}
#[cfg(test)]
fn curve_histogram_profile(h: &lightcraft_raster::Histogram, ch: &str) -> [f32; 256] {
    runtime::histogram_profile(histogram_counts(h, Channel::from_key(ch).unwrap_or(Channel::Master)), h.hdr.map_or(256, |h| h.from))
}
#[cfg(test)]
mod curve_histogram_tests {
    use super::*;

    #[test]
    fn curve_backdrop_tracks_luma_and_selected_channel() {
        let img = lightcraft_raster::Rgba8::from_fn(64, 32, |x, _| if x < 32 { [32, 100, 32, 255] } else { [224, 100, 224, 255] });
        let h = lightcraft_raster::Histogram::of_srgb8(&img);
        let red = curve_histogram_profile(&h, "red");
        let green = curve_histogram_profile(&h, "green");
        let luma = curve_histogram_profile(&h, "master");
        assert!(red[32] > red[150] && red[224] > red[150]);
        assert!(green[100] > green[32] && green[100] > green[224]);
        assert!(luma.iter().any(|v| *v > 0.0));
    }

    #[test]
    fn hdr_backdrop_uses_only_the_sdr_bins_and_never_overflows() {
        let h = lightcraft_raster::Histogram::of_hdr(&[[0.1, 0.1, 0.1], [1.0, 1.0, 1.0], [8.0, 8.0, 8.0]], 4.0);
        let values = curve_histogram_profile(&h, "parametric");
        assert!(values.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
        assert!(values.iter().any(|v| *v > 0.0));
    }
}

#[cfg(test)]
#[path = "curve_reset_menu_tests.rs"]
mod curve_reset_menu_tests;

#[cfg(test)]
#[path = "curve_preset_workflow_tests.rs"]
mod curve_preset_workflow_tests;

#[cfg(test)]
#[path = "curve_gesture_tests.rs"]
mod curve_gesture_tests;
