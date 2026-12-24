//! Host adapter for the Info panel.
//!
//! The display model and command mapping live in `lightcraft-workspace-runtime`, the standalone
//! models in `lightcraft-workspace-api`, and the engine-free surface in `lightcraft-workspace-ui`.
//! This module keeps the host's catalog lookups, mini-map slot, prompt/dialog routing and toasts.

use std::sync::Arc;

#[cfg(test)]
use egui::vec2;
use lightcraft_catalog::PhotoId;
use lightcraft_workspace_api::info::{Action, Info};
use lightcraft_workspace_runtime::metadata;
use lightcraft_workspace_ui::{info as info_view, labels::Labels};
use serde_json::{Value, json};

use crate::LightcraftApp;

#[cfg(test)]
pub(crate) use lightcraft_workspace_api::info::current;
#[cfg(test)]
pub(crate) use lightcraft_workspace_runtime::metadata::mixed_meta;

/// The host's compatibility alias for the protected draft tests (photo-id targets).
#[cfg(test)]
pub(crate) type FieldEdit = lightcraft_workspace_api::info::FieldEdit<PhotoId>;

/// The edit kept for the field `id`, when it is still the field's.
#[cfg(test)]
pub(crate) fn draft(ctx: &egui::Context, id: egui::Id) -> Option<FieldEdit> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<FieldEdit>(id)).filter(|edit| current(edit.seen, pass))
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("workspace-info-words");
    if let Some((_, text)) = ctx.data(|data| data.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return text;
    }
    let text = Arc::new(Labels::new(info_view::KEYS.iter().map(|key| {
        let value = match *key {
            "Virtual copy “{name}” of {of}" => crate::i18n::tr_format!("Virtual copy “{name}” of {of}", name = "{name}", of = "{of}"),
            "Paired original · {name}" => crate::i18n::tr_format!("Paired original · {name}", name = "{name}"),
            "Selected original · {name}" => crate::i18n::tr_format!("Selected original · {name}", name = "{name}"),
            "{} sec" => crate::i18n::tr_format!("{} sec", "{0}"),
            other => crate::i18n::tr(other).to_owned(),
        };
        (*key, value)
    })));
    ctx.data_mut(|data| data.insert_temp(id, (language, text.clone())));
    text
}

pub(crate) fn rename_copy(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let Some(photo) = app.runtime().session().catalog.photo(id).filter(|p| p.copy_of.is_some() && !p.deleted) else { return };
    if ui.button(crate::i18n::tr("Rename Virtual Copy…")).clicked() {
        let value = photo.copy_name.clone().unwrap_or_default();
        crate::panels::dialogs::prompt(app, "Rename Virtual Copy", "Copy name", &value, "photo.renameCopy", json!({"id":id}), "name");
    }
}

fn mark(app: &mut LightcraftApp, ui: &egui::Ui, cmd: &str, mut params: Value) {
    let result = if app.ui.presentation().workspace_controls {
        crate::workspace::mark(app, cmd, params, false)
    } else {
        crate::panels::compare::target_active(app, &mut params);
        app.run(cmd, params).map(|_| ())
    };
    if let Err(e) = result {
        app.toast_error(ui.ctx(), e);
    }
}

/// The camera card at the top of Info: camera, lens, size · file size and format, then the
/// capture settings.
pub(crate) fn camera_card(ui: &mut egui::Ui, p: &lightcraft_catalog::Photo, histogram: bool) {
    let text = words(ui.ctx());
    let workspace = crate::workspace::in_workspace(ui.ctx());
    let focus = focus_text(p.meta.focus.as_ref());
    let camera = metadata::camera(p);
    info_view::camera_card(ui, &camera, histogram, workspace, focus.as_deref(), &text);
}

/// The camera's focus mode, AF area and tracking in the interface language ("AF-C · Wide · Animal Eye
/// Tracking"), or `None` when the photo has no focus point.
pub(crate) fn focus_text(f: Option<&lightcraft_meta::FocusPoint>) -> Option<String> {
    let f = f?;
    let words: Vec<&str> = f.words().into_iter().map(crate::i18n::tr).collect();
    Some(lightcraft_workspace_api::info::focus_text(&words, crate::i18n::tr("Focus point")))
}

/// Copyright Status: Unknown / Copyrighted / Public Domain (`xmpRights:Marked`).
#[cfg(test)]
pub(crate) fn copyright_status(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    current: lightcraft_catalog::CopyrightStatus,
    mixed: bool,
    targets: &[PhotoId],
) {
    let text = words(ui.ctx());
    let ids: Arc<[u64]> = targets.iter().map(|id| id.0).collect();
    if let Some(Action::SetCopyright { ids, status }) = info_view::copyright_status(ui, metadata::copyright_status(current), mixed, &ids, &text) {
        let _ = app.run("photo.setMeta", json!({"ids": ids.as_ref(), "copyrightStatus": status.id()}));
    }
}

struct Host<'a> {
    app: &'a mut LightcraftApp,
}

impl info_view::Host for Host<'_> {
    fn preview_only(&mut self, ui: &mut egui::Ui, reason: &str) -> bool {
        crate::widgets::preview_only_notice(ui, "info", reason)
    }

    fn map_gate(&mut self, info: &Info) -> Option<String> {
        let gps = self.app.runtime().session().catalog.photo(PhotoId(info.photo.id)).and_then(|p| p.meta.gps);
        let private = self
            .app
            .runtime()
            .session()
            .map
            .locations
            .private_at(gps)
            .map(|l| ((info.photo.id, l.id, l.lat.to_bits(), l.lon.to_bits()), l.name.clone()))
            .filter(|(key, _)| !self.app.ui.map.private_shown.contains(key))
            .map(|(key, name)| (key, crate::i18n::tr_format!("In private location “{name}”", name = name)));
        crate::panels::map::tile_gate(self.app, &self.app.ui.map, private).map(|(_, _, note)| note)
    }

    fn mini_map(&mut self, ui: &mut egui::Ui, info: &Info, pos: [f64; 2], width: f32) {
        let Some(pos) = lightcraft_geom::LatLon::new(pos[0], pos[1]) else { return };
        crate::panels::map::mini_map(self.app, ui, PhotoId(info.photo.id), pos, width);
    }
}

fn show_private_map(app: &mut LightcraftApp) {
    let Some(id) = app.runtime().active_photo_id() else { return };
    let gps = app.runtime().session().catalog.photo(id).and_then(|p| p.meta.gps);
    if let Some(location) = app.runtime().session().map.locations.private_at(gps) {
        let key = (id.0, location.id, location.lat.to_bits(), location.lon.to_bits());
        if !app.ui.map.private_shown.contains(&key) {
            app.ui.map.private_shown.push(key);
        }
    }
    app.ui.map.incomplete_shown |= app.runtime().session().map.locations.is_incomplete();
}

fn apply(app: &mut LightcraftApp, ui: &egui::Ui, actions: Vec<Action>) {
    let ctx = ui.ctx().clone();
    for action in actions {
        match action {
            Action::RenameCopy { id } => {
                let Some(photo) = app.runtime().session().catalog.photo(PhotoId(id)).filter(|p| p.copy_of.is_some() && !p.deleted) else {
                    continue;
                };
                let value = photo.copy_name.clone().unwrap_or_default();
                crate::panels::dialogs::prompt(app, "Rename Virtual Copy", "Copy name", &value, "photo.renameCopy", json!({"id":id}), "name");
            }
            Action::ReloadPreviewOnly { id } => crate::panels::edit::reload_preview_only(app, &ctx, PhotoId(id)),
            Action::ShowPrivateMap => show_private_map(app),
            Action::OpenUrl(url) => {
                if let Err(e) = crate::links::open(app, &url) {
                    app.toast(&ctx, e);
                }
            }
            Action::Rate { .. } | Action::SetLabel { .. } => {
                if let Ok(commands) = metadata::commands(app.runtime().session(), &action) {
                    for (id, params) in commands {
                        mark(app, ui, id, params);
                    }
                }
            }
            Action::CompareOriginals { .. } => {
                let result = metadata::commands(app.runtime().session(), &action).and_then(|commands| {
                    let mut last = Ok(());
                    for (id, params) in commands {
                        last = app.run(id, params).map(|_| ());
                    }
                    last.and_then(|_| crate::panels::compare::enter_compare(app))
                });
                if let Err(e) = result {
                    app.toast_error(&ctx, e);
                }
            }
            Action::AutoPair { id } => match app.run("photo.autoPair", json!({"id": id})) {
                Ok(v) if v["changed"] == 0 => app.toast(&ctx, crate::i18n::tr("No unambiguous match found")),
                Err(e) => app.toast_error(&ctx, e),
                _ => {}
            },
            Action::FillLocation => {
                if let Err(e) = app.run("metadata.reverseGeocode", json!({})) {
                    app.toast_error(&ctx, e);
                }
            }
            Action::PairOriginals { .. } => match metadata::commands(app.runtime().session(), &action) {
                Ok(commands) => {
                    for (id, params) in commands {
                        if let Err(e) = app.run(id, params) {
                            app.toast_error(&ctx, e);
                        }
                    }
                }
                Err(e) => app.toast_error(&ctx, e),
            },
            Action::SetMeta { .. }
            | Action::SetCopyright { .. }
            | Action::SetScope(_)
            | Action::Rename
            | Action::Reveal(_)
            | Action::EditCaptureTime
            | Action::AllMetadata => {
                if let Ok(commands) = metadata::commands(app.runtime().session(), &action) {
                    for (id, params) in commands {
                        let _ = app.run(id, params);
                    }
                }
            }
        }
    }
}

pub(super) fn info(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    if app.runtime().session().catalog.photo(id).is_none() {
        return;
    }
    let several = app.runtime().session().selection.ids.len() > 1;
    let batch = several && app.ui.settings.info_selected_photos;
    let epoch = app.selection_seen.1;
    let info = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.photo_info.info(runtime.session(), epoch, batch)
    };
    let Some(info) = info else { return };
    if info.photo.id != id.0 {
        return;
    }
    let marks = crate::workspace::review::marks(app).map(|m| (m.rating, m.label));
    let text = words(ui.ctx());
    let workspace = app.ui.presentation().workspace_controls;
    let captured = info.captured.as_deref().map(crate::i18n::display_time).unwrap_or_else(|| "—".into());
    let focus = info.focus_words.as_ref().map(|words| {
        let translated: Vec<&str> = words.iter().map(|word| crate::i18n::tr(word)).collect();
        lightcraft_workspace_api::info::focus_text(&translated, crate::i18n::tr("Focus point"))
    });
    let analysis = info.analysis.map(|a| {
        let mut line = crate::i18n::tr_format!("Focus {:.0}", a.sharpness);
        if a.clipped > 0.02 {
            line.push_str(&crate::i18n::tr_format!(" · {:.0}% clipped", a.clipped * 100.0));
        }
        if a.group.is_some() {
            line.push_str(if a.best { " · best of its burst" } else { " · in a burst" });
        }
        line
    });
    let analysis = analysis.as_deref();
    let reveal_label = crate::menus::reveal_label();
    let reveal_enabled = info.source_path.is_some() && crate::menus::ui_enabled(app, "app.showInFinder");
    let chrome = info_view::Chrome {
        workspace,
        histogram: app.ui.histogram,
        captured: &captured,
        focus: focus.as_deref(),
        analysis,
        reveal_label,
        reveal_enabled,
        marks,
    };
    let ctx = ui.ctx().clone();
    let options = crate::text_field::options(&ctx);
    let output = {
        let mut host = Host { app };
        info_view::panel_view(ui, &info, &mut host, chrome, &text, options)
    };
    apply(app, ui, output.actions);
}

#[cfg(test)]
#[path = "info_copyright_tests.rs"]
mod copyright_tests;

#[cfg(test)]
#[path = "info_draft_tests.rs"]
mod draft_tests;
