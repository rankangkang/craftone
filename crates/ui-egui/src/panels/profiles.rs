//! The profile browser (the profile menu's "Browse…", or the grid button next to it): every
//! profile as a live thumbnail of the current photo, grouped (Favorites first), with a favourite
//! star, the applied profile's amount, a temporary loupe preview while hovering and apply on click.

#[cfg(test)]
use crate::workspace::editing::profile;
#[cfg(test)]
use egui::{Rect, pos2, vec2};
use lightcraft_catalog::PhotoId;
#[cfg(test)]
use lightcraft_workspace_api::saved::ProfileAction;
#[cfg(test)]
use lightcraft_workspace_ui::saved::ProfileCellIntent;
use serde_json::json;

use crate::state::RightPanel;
use crate::widgets::divider;
use crate::{HoverPreview, LightcraftApp};

/// Test shim for the `workspace-ui` profile browser's focus retention.
#[cfg(test)]
pub(crate) struct Held;

#[cfg(test)]
impl Held {
    pub(crate) fn hold_for_test(ctx: &egui::Context, tag: &str, p_id: &str) {
        lightcraft_workspace_ui::profiles::Held::hold_for_test(ctx, tag, p_id);
    }
}

pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    show_impl(app, ui, id, true);
}

fn show_impl(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, thumbnails: bool) {
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.profile_browser.read(runtime.session(), id)
    };
    let Some(model) = model else { return };
    let text = browser_text(ui.ctx(), &model);
    let name = text.names.get(&model.applied).map_or("Color", String::as_str);
    if lightcraft_workspace_ui::profiles::classic_header(ui, name, &text) {
        app.ui.right = RightPanel::Edit;
    }
    let d = app.runtime().session().develop_of(id).unwrap_or_default();
    if d.profile.id != "lc.color" {
        super::edit::control(app, ui, &d, "profile.amount", true);
        ui.add_space(6.0);
    }
    divider(ui);
    groups(app, ui, id, false, thumbnails);
}

pub(crate) fn browser(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.profile_browser.read(runtime.session(), id)
    };
    let Some(model) = model else { return };
    let text = browser_text(ui.ctx(), &model);
    let shown = lightcraft_workspace_ui::profiles::browser(ui, &model, &text);
    if shown.close && !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx()) {
        let _ = app.run("panel.profiles", json!({}));
    }
    assemble(app, ui, &model, &text, shown, true);
}

fn hover_key(app: &LightcraftApp) -> egui::Id {
    let id = egui::Id::unique("last-profile-hover");
    if app.ui.presentation().workspace_controls { id.with(app.runtime().library_generation()) } else { id }
}

fn groups(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, side: bool, thumbnails: bool) {
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.profile_browser.read(runtime.session(), id)
    };
    let Some(model) = model else { return };
    let text = browser_text(ui.ctx(), &model);
    let mut shown = lightcraft_workspace_ui::profiles::Shown::default();
    lightcraft_workspace_ui::profiles::groups(ui, &model, &text, side, &mut shown);
    assemble(app, ui, &model, &text, shown, thumbnails);
}
fn browser_text(
    ctx: &egui::Context,
    model: &std::sync::Arc<lightcraft_workspace_api::saved::ProfileBrowser>,
) -> std::sync::Arc<lightcraft_workspace_ui::profiles::Text> {
    use lightcraft_workspace_ui::{labels::Labels, profiles::Text};
    use std::sync::Arc;
    type Cached = (crate::i18n::Locale, Arc<lightcraft_workspace_api::saved::ProfileBrowser>, Arc<Text>);
    let language = crate::i18n::language();
    let key = egui::Id::unique("workspace-profile-text");
    if let Some((_, _, text)) = ctx.data(|d| d.get_temp::<Cached>(key)).filter(|(l, m, _)| *l == language && Arc::ptr_eq(m, model)) {
        return text;
    }
    let mut text = Text {
        labels: Labels::new(lightcraft_workspace_ui::profiles::KEYS.iter().copied().map(|k| {
            (
                k,
                match k {
                    "Add “{}” to Favorites" => crate::i18n::tr_format!("Add “{}” to Favorites", "{}"),
                    "Remove “{}” from Favorites" => crate::i18n::tr_format!("Remove “{}” from Favorites", "{}"),
                    _ => crate::i18n::tr(k).to_owned(),
                },
            )
        })),
        ..Default::default()
    };
    for g in &model.groups {
        text.groups.insert((g.title.clone(), g.imported), crate::i18n::builtin_label(&g.title, !g.imported).to_string());
        for (id, name, group) in &g.entries {
            let label = crate::i18n::profile_label(id, name).to_string();
            let group = crate::i18n::builtin_label(group, lightcraft_engine::presets::profile(id).is_some());
            text.tooltips.insert(id.clone(), format!("{label} ({group})"));
            text.names.insert(id.clone(), label);
        }
    }
    text.names
        .entry(model.applied.clone())
        .or_insert_with(|| crate::i18n::profile_label(&model.applied, model.applied_name.as_deref().unwrap_or("Color")).to_string());
    for (id, name) in &model.recent {
        text.names.entry(id.clone()).or_insert_with(|| crate::i18n::profile_label(id, name).to_string());
    }
    if let Some((_, name)) = &model.style {
        text.style = crate::i18n::tr_format!("Capture style match · {name}", name = crate::i18n::tr(name));
    }
    let text = Arc::new(text);
    ctx.data_mut(|d| d.insert_temp(key, (language, model.clone(), text.clone())));
    text
}
fn assemble(
    app: &mut LightcraftApp,
    ui: &egui::Ui,
    model: &lightcraft_workspace_api::saved::ProfileBrowser,
    text: &lightcraft_workspace_ui::profiles::Text,
    shown: lightcraft_workspace_ui::profiles::Shown,
    thumbnails: bool,
) {
    if ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx()) {
        return;
    }
    let key = hover_key(app);
    let photo = model.stamp.photo;
    let hovered = shown.hover.as_ref().filter(|id| **id != model.applied);
    if let Some(id) = hovered {
        ui.data_mut(|d| d.insert_temp(key, (photo, id.clone())));
    } else if shown.hover.is_some() {
        ui.data_mut(|d| d.remove::<(lightcraft_workspace_api::PhotoRef, String)>(key));
    }
    if !shown.pointer_inside {
        ui.data_mut(|d| d.remove::<(lightcraft_workspace_api::PhotoRef, String)>(key));
    }
    let hover = hovered
        .cloned()
        .or_else(|| ui.data(|d| d.get_temp::<(lightcraft_workspace_api::PhotoRef, String)>(key)).filter(|(p, _)| *p == photo).map(|(_, id)| id));
    if let Some(id) = hover
        && let Some(settings) = lightcraft_workspace_runtime::saved::profile_preview(app.runtime().session(), model.stamp, &id)
    {
        let name = text.names.get(&id).map_or(id.as_str(), String::as_str);
        app.hover_preview = Some(HoverPreview { label: crate::i18n::tr_format!("Profile: {}", name), settings });
    }
    // Resolve pre-reserved picture shapes; the UI never receives develop settings or a renderer.
    if thumbnails {
        app.renderer.want_variants(shown.pictures.len());
        for picture in &shown.pictures {
            if let Some(settings) = lightcraft_workspace_runtime::saved::profile_preview(app.runtime().session(), model.stamp, &picture.profile)
                && let Some(job) =
                    app.runtime_mut().session_mut().variant_job(PhotoId(photo.id), &settings, lightcraft_engine::media::thumb_bucket(picture.need))
                && let Some(texture) = app.renderer.variant(job)
            {
                picture.resolve(Some((texture.id(), texture.size)));
            }
        }
    }
    for request in shown.requests {
        let apply = matches!(
            request.operation,
            lightcraft_workspace_api::saved::ProfileOperation::Apply(_) | lightcraft_workspace_api::saved::ProfileOperation::Choose(_)
        );
        if let Err(e) = lightcraft_workspace_runtime::saved::profile_request(app.runtime().session(), &request).and_then(|(id, p)| app.run(id, p)) {
            app.toast_error(ui.ctx(), e);
        }
        if apply {
            ui.data_mut(|d| d.remove::<(lightcraft_workspace_api::PhotoRef, String)>(key));
        }
    }
}

#[cfg(test)]
fn profile_group_header(ui: &mut egui::Ui, title: &str, imported: bool, count: usize) -> bool {
    lightcraft_workspace_ui::profiles::group_header(ui, title, crate::i18n::builtin_label(title, !imported), imported, count)
}

#[cfg(test)]
#[path = "profile_group_headers_external155_tests.rs"]
mod profile_group_headers_external155_tests;

#[cfg(test)]
fn profile_cell_controls(
    ui: &mut egui::Ui,
    tag: &str,
    id: &str,
    name: &str,
    rects: (Rect, Rect),
    applied: bool,
    fav: bool,
) -> lightcraft_workspace_ui::profiles::Controls {
    let labels = lightcraft_workspace_ui::labels::Labels::new(["On", "Off", "Favorite"].into_iter().map(|k| {
        (
            k,
            match k {
                "Add “{}” to Favorites" => crate::i18n::tr_format!("Add “{}” to Favorites", "{}"),
                "Remove “{}” from Favorites" => crate::i18n::tr_format!("Remove “{}” from Favorites", "{}"),
                _ => crate::i18n::tr(k).to_owned(),
            },
        )
    }));
    lightcraft_workspace_ui::profiles::cell_controls(ui, tag, id, crate::i18n::profile_label(id, name), rects, (applied, fav), &labels)
}

/// Shared with in-memory tests: the real command boundary, not a model-mutating focus proxy.
#[cfg(test)]
fn profile_cell_apply(app: &mut LightcraftApp, ui: &egui::Ui, p_id: &str, intent: ProfileCellIntent) {
    if ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx()) {
        return;
    }
    match intent {
        ProfileCellIntent::Favorite => {
            let _ = profile(app, ProfileAction::Favorite(p_id));
        }
        ProfileCellIntent::Apply => {
            let _ = profile(app, ProfileAction::Apply(p_id, Some(100)));
            ui.data_mut(|m| m.remove::<(PhotoId, String)>(hover_key(app)));
        }
        ProfileCellIntent::None => {}
    }
}

#[cfg(test)]
#[path = "profile_tile_favorite_tests.rs"]
mod profile_tile_favorite_tests;

pub(crate) fn picker(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.profile_browser.read(runtime.session(), id)
    };
    let Some(model) = model else { return };
    let text = browser_text(ui.ctx(), &model);
    let out =
        lightcraft_workspace_ui::profiles::picker(ui, &model, &text, app.ui.presentation().workspace_controls, app.ui.right == RightPanel::Profiles);
    if out.browse || out.menu.as_ref().is_some_and(|m| m.browse) {
        let _ = app.run("panel.profiles", json!({}));
    }
    if let Some(m) = out.menu {
        assemble(app, ui, &model, &text, m.shown, false);
    }
}
