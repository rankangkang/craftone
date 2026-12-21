//! Session and texture assembly for independent history and version panels.
use super::{LightcraftApp, PhotoId, json};
#[cfg(test)]
use egui::{Rect, pos2, vec2};
use lightcraft_workspace_api::saved::{Timeline, TimelineOperation as T, TimelineRequest};
use lightcraft_workspace_runtime::saved as runtime;
#[cfg(test)]
pub(super) use lightcraft_workspace_ui::saved::HistoryRow;
#[cfg(test)]
pub(super) use lightcraft_workspace_ui::saved::history_row;
use lightcraft_workspace_ui::timeline as view;
pub(crate) fn copy_saved(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, index: usize, history: bool) {
    let label = if history { "Create Virtual Copy from Step" } else { "Create Virtual Copy from Version" };
    if ui.button(crate::i18n::tr(label)).clicked() {
        submit(
            app,
            ui.ctx(),
            TimelineRequest {
                stamp: runtime::stamp(app.runtime().session(), id),
                operation: if history { T::CopyStep(index) } else { T::CopyVersion(index) },
            },
        );
    }
}
pub(super) fn versions(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let p = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.timeline.read(runtime.session(), id)
    };
    let Some(p) = p else { return };
    let text = display_text(app, ui.ctx(), &p);
    let shown = view::versions(ui, &p, &text, options(app, ui, id));
    assemble(app, ui, &p, shown);
}
pub(super) fn activity(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let p = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.timeline.read(runtime.session(), id)
    };
    let Some(p) = p else { return };
    let text = display_text(app, ui.ctx(), &p);
    let shown = view::activity(ui, &p, &text, options(app, ui, id));
    assemble(app, ui, &p, shown);
}
fn options(app: &LightcraftApp, ui: &egui::Ui, id: PhotoId) -> view::Options {
    view::Options { instrument: crate::workspace::in_workspace(ui.ctx()), active: app.runtime().active_photo_id() == Some(id) }
}
fn text(_ctx: &egui::Context) -> view::Text {
    view::Text {
        words: lightcraft_workspace_ui::labels::Labels::new(view::KEYS.iter().copied().map(|k| {
            (
                k,
                match k {
                    "Named ({named_n})" => crate::i18n::tr_format!("Named ({named_n})", named_n = "{named_n}"),
                    "Auto ({})" => crate::i18n::tr_format!("Auto ({})", "{}"),
                    _ => crate::i18n::tr(k).to_owned(),
                },
            )
        })),
        ..Default::default()
    }
}
fn display_text(app: &LightcraftApp, ctx: &egui::Context, p: &Timeline) -> std::sync::Arc<view::Text> {
    use std::sync::Arc;
    type Cached = (crate::i18n::Locale, lightcraft_workspace_api::saved::Stamp, u64, Arc<view::Text>);
    let key = egui::Id::unique("workspace-timeline-text");
    let language = crate::i18n::language();
    let generation = app.runtime().session().presets.generation();
    if let Some((_, _, _, text)) = ctx.data(|d| d.get_temp::<Cached>(key)).filter(|(l, s, g, _)| *l == language && *s == p.stamp && *g == generation)
    {
        return text;
    }
    let mut text = text(ctx);
    text.times = p.versions.iter().map(|v| short_time(&v.created)).collect();
    text.history = p.history.iter().map(|s| crate::i18n::history_label(&s.label, &app.runtime().session().presets)).collect();
    text.earlier = p.earlier_edits.iter().map(|s| crate::i18n::history_label(&s.label, &app.runtime().session().presets)).collect();
    let text = Arc::new(text);
    ctx.data_mut(|d| d.insert_temp(key, (language, p.stamp, generation, text.clone())));
    text
}
fn assemble(app: &mut LightcraftApp, ui: &egui::Ui, p: &Timeline, shown: view::Shown) {
    if ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx()) {
        return;
    }
    for picture in shown.pictures {
        if let Some(settings) = runtime::variant(app.runtime().session(), p.stamp, picture.index)
            && let Some(job) = app.runtime_mut().session_mut().variant_job(PhotoId(p.stamp.photo.id), &settings, 160)
            && let Some(tex) = app.renderer.variant(job)
        {
            picture.resolve(Some((tex.id(), tex.size)));
        }
    }
    if let Some(i) = shown.hovered
        && let Some(settings) = runtime::variant(app.runtime().session(), p.stamp, i)
        && let Some(version) = p.versions.get(i)
    {
        app.hover_preview = Some(crate::HoverPreview { label: crate::i18n::tr_format!("Version: {}", version.name), settings: (*settings).clone() });
    }
    for operation in shown.actions {
        submit(app, ui.ctx(), TimelineRequest { stamp: p.stamp, operation });
    }
}
fn submit(app: &mut LightcraftApp, ctx: &egui::Context, request: TimelineRequest) {
    let result = runtime::timeline_request(app.runtime().session(), request).and_then(|plan| {
        match plan {
            runtime::TimelineResult::Rename { index, name } => {
                crate::panels::dialogs::prompt(app, "Rename Version", "Version name", &name, "version.rename", json!({"index":index}), "name")
            }
            runtime::TimelineResult::Commands(commands) => {
                for (id, p) in commands {
                    app.run(id, p)?;
                }
            }
        };
        Ok(())
    });
    match result {
        Err(e) => app.toast_error(ctx, e),
        Ok(()) if matches!(request.operation, T::CopyStep(_) | T::CopyVersion(_)) => {
            app.toast(ctx, crate::i18n::tr("Virtual copy created. The source remains selected."))
        }
        _ => {}
    }
}
pub(crate) fn earlier_edits(app: &mut LightcraftApp, ui: &mut egui::Ui, p: &Timeline) {
    let text = display_text(app, ui.ctx(), p);
    for operation in view::earlier_edits(ui, p, &text) {
        submit(app, ui.ctx(), TimelineRequest { stamp: p.stamp, operation });
    }
}

/// "Sep 30, 2026, 12:00 PM" from an ISO time.
pub(super) fn short_time(iso: &str) -> String {
    // Other languages use their own date patterns (`i18n::display_time`).
    if crate::i18n::language() != crate::i18n::Locale::En {
        return crate::i18n::display_time(iso);
    }
    let long = lightcraft_catalog::dates::display_time(iso);
    // "September 30, 2026 at 12:00:00 PM" → month abbreviated, seconds dropped
    let (date, time) = long.split_once(" at ").map_or((long.as_str(), None), |(d, t)| (d, Some(t)));
    let date = match date.split_once(' ') {
        Some((m, rest)) => format!("{} {rest}", m.chars().take(3).collect::<String>()),
        None => date.to_string(),
    };
    match time.and_then(|t| t.rsplit_once(' ')) {
        Some((hms, ampm)) => format!("{date}, {} {ampm}", hms.rsplit_once(':').map_or(hms, |x| x.0)),
        None => date,
    }
}

// The inherited direct-control disabled/measurement checks have no popup layer.
#[cfg(test)]
fn history_action(ui: &mut egui::Ui, key: (&str, u64, usize, &str), label: &'static str) -> bool {
    let mut targets = Vec::new();
    let ran = lightcraft_workspace_ui::timeline::history_menu_action(ui, key, label, &mut targets, &text(ui.ctx()));
    for (name, response) in targets {
        crate::widgets::register_response(name, response.rect, &response);
    }
    ran
}

#[cfg(test)]
#[path = "history_sdk_action_tests.rs"]
mod history_sdk_action_tests;
