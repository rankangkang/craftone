//! The profile browser (the profile menu's "Browse…", or the grid button next to it): every
//! profile as a live thumbnail of the current photo, grouped (Favorites first), with a favourite
//! star, the applied profile's amount, a temporary loupe preview while hovering and apply on click.

#[cfg(test)]
use crate::workspace::editing::profile;
use egui::{Align2, Rect, Sense, pos2, vec2};
use lightcraft_catalog::PhotoId;
#[cfg(test)]
use lightcraft_workspace_api::saved::ProfileAction;
#[cfg(test)]
use lightcraft_workspace_ui::saved::ProfileCellIntent;
use serde_json::json;

use crate::icons::Icon;
use crate::state::RightPanel;
use crate::theme::Tokens;
use crate::widgets::{divider, icon_button, one_line};
use crate::{HoverPreview, LightcraftApp};

/// Long edge of the variant thumbnails (px).
const THUMB_EDGE: usize = 256;

pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    show_impl(app, ui, id, true);
}

fn show_impl(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, thumbnails: bool) {
    let t = Tokens::get(ui.ctx());
    let d = app.session.develop_of(id).unwrap_or_default();
    // header: back + title
    let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let mut back = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(hr.min + vec2(12.0, 9.0), vec2(28.0, 28.0))));
    if icon_button(&mut back, "profilesBack", Icon::ChevronLeft, vec2(28.0, 28.0), false, true, "Back to Edit").clicked() {
        app.ui.right = RightPanel::Edit;
    }
    ui.painter().text(pos2(hr.left() + 46.0, hr.center().y + 2.0), Align2::LEFT_CENTER, crate::i18n::tr("Profiles"), t.semibold(15.0), t.text);
    divider(ui);
    // the applied profile and its amount
    let (cr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let name = app.session.profile_info(&d.profile.id).map(|(name, _)| name).unwrap_or("Color");
    ui.painter().text(pos2(cr.left() + 24.0, cr.center().y), Align2::LEFT_CENTER, crate::i18n::tr("Profile"), t.font(13.0), t.text_dim);
    // a long name is cut short (with …) at the panel's edge
    let g = one_line(ui.painter(), crate::i18n::profile_label(&d.profile.id, name), t.font(14.0), t.text_label, cr.width() - 84.0 - 24.0);
    ui.painter().galley(pos2(cr.left() + 84.0, cr.center().y - g.size().y / 2.0), g, t.text_label);
    if d.profile.id != "lc.color" {
        super::edit::control(app, ui, &d, "profile.amount", true);
        ui.add_space(6.0);
    }
    divider(ui);
    groups(app, ui, id, false, thumbnails);
}

pub(crate) fn browser(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let Some(model) = app.caches.profile_browser.read(&app.session, id) else { return };
    let text = browser_text(ui.ctx(), &model);
    let shown = lightcraft_workspace_ui::profiles::browser(ui, &model, &text);
    if shown.close && !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx()) {
        let _ = app.run("panel.profiles", json!({}));
    }
    assemble(app, ui, &model, &text, shown, true);
}

fn hover_key(app: &LightcraftApp) -> egui::Id {
    let id = egui::Id::unique("last-profile-hover");
    if app.ui.presentation().workspace_controls { id.with(app.session.library_generation()) } else { id }
}

fn groups(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, side: bool, thumbnails: bool) {
    let Some(model) = app.caches.profile_browser.read(&app.session, id) else { return };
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
        labels: Labels::new(lightcraft_workspace_ui::profiles::KEYS.iter().copied().map(|k| (k, crate::i18n::tr(k).to_owned()))),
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
        && let Some(settings) = lightcraft_workspace_runtime::saved::profile_preview(&app.session, model.stamp, &id)
    {
        let name = text.names.get(&id).map_or(id.as_str(), String::as_str);
        app.hover_preview = Some(HoverPreview { label: crate::i18n::tr_format!("Profile: {}", name), settings });
    }
    // Resolve pre-reserved picture shapes; the UI never receives develop settings or a renderer.
    if thumbnails {
        for picture in shown.pictures {
            if let Some(settings) = lightcraft_workspace_runtime::saved::profile_preview(&app.session, model.stamp, &picture.profile)
                && let Some(job) = app.session.variant_job(PhotoId(photo.id), &settings, THUMB_EDGE)
                && let Some(texture) = app.renderer.variant(job)
            {
                picture.resolve(Some((texture.id(), texture.size)));
            }
        }
    }
    for request in shown.requests {
        let apply = matches!(request.operation, lightcraft_workspace_api::saved::ProfileOperation::Apply(_));
        if let Err(e) = lightcraft_workspace_runtime::saved::profile_request(&app.session, &request).and_then(|(id, p)| app.run(id, p)) {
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
    let labels = lightcraft_workspace_ui::labels::Labels::new(["On", "Off", "Favorite"].into_iter().map(|k| (k, crate::i18n::tr(k).to_owned())));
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
