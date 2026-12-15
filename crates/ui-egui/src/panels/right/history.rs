use super::{Icon, LightcraftApp, PhotoId, Rect, Tokens, header, json, padded, paint, pos2, text_button, vec2};
use crate::panels::detail::host;
use crate::workspace::editing::saved;
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _};
use craft::ui::display::Divider;
use lightcraft_workspace_api::saved::{Action, Timeline};

pub(crate) fn copy_saved(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, index: usize, history: bool) {
    let label = if history { "Create Virtual Copy from Step" } else { "Create Virtual Copy from Version" };
    if ui.button(crate::i18n::tr(label)).clicked() {
        create_copy(app, ui, id, index, history);
    }
}
fn create_copy(app: &mut LightcraftApp, ui: &egui::Ui, id: PhotoId, index: usize, history: bool) {
    let key = lightcraft_workspace_runtime::saved::stamp(&app.session, id);
    match saved(app, key, Action::Copy { index, history }) {
        Ok(_) => app.toast(ui.ctx(), crate::i18n::tr("Virtual copy created. The source remains selected.")),
        Err(e) => app.toast_error(ui.ctx(), e),
    }
}

pub(super) fn versions(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let Some(p) = app.caches.timeline.read(&app.session, id) else { return };
    let measuring = ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx());
    // These commands resolve the active photo; a stale, disabled or speculative panel must not edit another target.
    let interactive = ui.is_enabled() && !measuring && app.session.active() == Some(id);
    header(ui, "Versions");
    let t = Tokens::get(ui.ctx());
    padded(ui, |ui| {
        if !interactive {
            ui.disable();
        }
        if text_button(ui, "versionCreate", crate::i18n::tr("Create Version"), false).clicked() {
            let _ = saved(app, p.stamp, Action::Create(None));
        }
        ui.add_space(8.0);
        // Named (made by you) and Auto (made by LightCraft) versions
        let tab_id = egui::Id::unique("versions-tab");
        let mut auto: bool = ui.data(|d| d.get_temp(tab_id)).unwrap_or(false);
        let named_n = p.versions.iter().filter(|v| !v.auto).count();
        let items = [("Named", "named"), ("Auto", "auto")];
        let labels =
            [crate::i18n::tr_format!("Named ({named_n})", named_n = named_n), crate::i18n::tr_format!("Auto ({})", p.versions.len() - named_n)];
        let items: Vec<(&str, &str)> = items.iter().zip(&labels).map(|((_, k), l)| (l.as_str(), *k)).collect();
        if let Some(i) = crate::widgets::segmented(ui, "versionsTab", &items, Some(auto as usize), 2) {
            auto = i == 1;
            ui.data_mut(|d| d.insert_temp(tab_id, auto));
        }
        ui.add_space(6.0);
        let shown = p.versions.iter().enumerate().filter(|(_, v)| v.auto == auto);
        if (auto && named_n == p.versions.len()) || (!auto && named_n == 0) {
            let msg = if auto { "No automatic versions." } else { "No versions yet. Create one to keep this look." };
            ui.label(egui::RichText::new(crate::i18n::tr(msg)).color(t.text_dim));
        }
        // newest first
        for (i, v) in shown.rev() {
            ui.push_id(("version-row", id.0, i), |ui| {
                let (_, r) = ui.allocate_space(vec2(ui.available_width(), 58.0));
                let current = v.current;
                let resp = host::target(
                    ui,
                    ("version-row", id.0, i),
                    r,
                    host::Target::new(format!("{} {}", crate::i18n::tr("Version"), i + 1)).tooltip(crate::i18n::tr(if current {
                        "The photo has these settings"
                    } else {
                        "Click to restore · double-click to rename"
                    })),
                );
                if !measuring {
                    crate::widgets::register_response(format!("version:{i}"), r, &resp);
                }
                let tr = lightcraft_workspace_ui::saved::version(ui, &crate::workspace::sheet::palette(ui, &t), r, &resp, v, &short_time(&v.created));
                let settings = (!measuring).then(|| lightcraft_workspace_runtime::saved::variant(&app.session, p.stamp, i)).flatten();
                if let Some(settings) = &settings
                    && let Some(job) = app.session.variant_job(id, settings, 160)
                    && let Some(tex) = app.renderer.variant(job)
                {
                    ui.painter().image(tex.id(), tr, crate::panels::presets::cover_uv(tr, tex.size), egui::Color32::WHITE);
                }
                if current {
                    paint(ui.painter(), Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(14.0, 14.0)), Icon::Check, t.accent);
                }
                // resting on a version shows it in the loupe (nothing is changed)
                if interactive
                    && resp.hovered()
                    && !current
                    && let Some(settings) = settings
                {
                    app.hover_preview =
                        Some(crate::HoverPreview { label: crate::i18n::tr_format!("Version: {}", v.name), settings: (*settings).clone() });
                }
                if resp.double_clicked() {
                    crate::panels::dialogs::prompt(app, "Rename Version", "Version name", &v.name, "version.rename", json!({"index": i}), "name");
                } else if resp.clicked() && !current {
                    let _ = saved(app, p.stamp, Action::RestoreVersion(i));
                }
                // Native egui popups route Tab away from SDK stops. The SDK menu must own this layer.
                if !measuring && !crate::widgets::carrying(ui.ctx()) {
                    let mut targets = Vec::new();
                    let mut layer = None;
                    let mut action = None;
                    craft::ui::menu::Menu::context(crate::i18n::tr("Version"), &resp).id_salt(("history-menu", "version", id.0, i)).show(
                        ui,
                        |ui, menu| {
                            layer = Some(ui.layer_id());
                            if !interactive {
                                ui.disable();
                            }
                            if history_menu_action(ui, ("version", id.0, i, "restore"), "Restore", &mut targets) {
                                action = Some(VersionMenuAction::Restore);
                                menu.request_close();
                            }
                            if history_menu_action(ui, ("version", id.0, i, "update"), "Update with Current Settings", &mut targets) {
                                action = Some(VersionMenuAction::Update);
                                menu.request_close();
                            }
                            if history_menu_action(ui, ("version", id.0, i, "rename"), "Rename…", &mut targets) {
                                action = Some(VersionMenuAction::Rename);
                                menu.request_close();
                            }
                            if history_menu_action(ui, ("version", id.0, i, "virtualCopy"), "Create Virtual Copy from Version", &mut targets) {
                                action = Some(VersionMenuAction::VirtualCopy);
                                menu.request_close();
                            }
                            if history_menu_action(ui, ("version", id.0, i, "before"), "Set as Before", &mut targets) {
                                action = Some(VersionMenuAction::Before);
                                menu.request_close();
                            }
                            Divider::horizontal().show(ui);
                            if history_menu_action(ui, ("version", id.0, i, "delete"), "Delete", &mut targets) {
                                action = Some(VersionMenuAction::Delete);
                                menu.request_close();
                            }
                        },
                    );
                    let eligible = publish_history_menu(ui.ctx(), layer, targets);
                    if interactive && eligible {
                        match action {
                            Some(VersionMenuAction::Restore) => {
                                let _ = saved(app, p.stamp, Action::RestoreVersion(i));
                            }
                            Some(VersionMenuAction::Update) => {
                                let _ = saved(app, p.stamp, Action::Update(i));
                            }
                            Some(VersionMenuAction::Rename) => {
                                crate::panels::dialogs::prompt(
                                    app,
                                    "Rename Version",
                                    "Version name",
                                    &v.name,
                                    "version.rename",
                                    json!({"index": i}),
                                    "name",
                                );
                            }
                            Some(VersionMenuAction::VirtualCopy) => create_copy(app, ui, id, i, false),
                            Some(VersionMenuAction::Before) => {
                                let _ = saved(app, p.stamp, Action::BeforeVersion(i));
                            }
                            Some(VersionMenuAction::Delete) => {
                                let _ = saved(app, p.stamp, Action::Delete(i));
                            }
                            None => {}
                        }
                    }
                }
            });
        }
    });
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

#[cfg(test)]
pub(super) use lightcraft_workspace_ui::saved::HistoryRow;
pub(super) use lightcraft_workspace_ui::saved::history_row;

pub(crate) fn earlier_edits(app: &mut LightcraftApp, ui: &mut egui::Ui, p: &Timeline) {
    if p.earlier_edits.is_empty() {
        return;
    }
    ui.push_id(("earlier-edits", p.stamp.photo.id), |ui| {
        ui.collapsing(crate::i18n::tr("Earlier Edits"), |ui| {
            for (index, step) in p.earlier_edits.iter().enumerate().rev() {
                let label = crate::i18n::history_label(&step.label, &app.session.presets);
                if ui.button(format!("{} · {}", index + 1, label)).clicked()
                    && let Err(e) = saved(app, p.stamp, Action::Earlier(index))
                {
                    app.toast_error(ui.ctx(), e);
                }
            }
        });
    });
}

pub(super) fn activity(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let Some(p) = app.caches.timeline.read(&app.session, id) else { return };
    let measuring = ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx());
    // These commands resolve the active photo; a stale, disabled or speculative panel must not edit another target.
    let interactive = ui.is_enabled() && !measuring && app.session.active() == Some(id);
    header(ui, "History");
    let t = Tokens::get(ui.ctx());
    padded(ui, |ui| {
        if !interactive {
            ui.disable();
        }
        if p.history.is_empty() {
            ui.label(egui::RichText::new(crate::i18n::tr("No edits yet.")).color(t.text_dim));
        }
        let cursor = p.cursor;
        for (i, h) in p.history.iter().enumerate().rev() {
            ui.push_id(("history-row", id.0, i), |ui| {
                let (_, r) = ui.allocate_space(vec2(ui.available_width(), 24.0));
                let resp = host::target(ui, ("history-row", id.0, i), r, host::Target::new(crate::i18n::tr(&h.label)));
                if !measuring {
                    crate::widgets::register_response(format!("history:{i}"), r, &resp);
                }
                let label = crate::i18n::history_label(&h.label, &app.session.presets);
                let icon = lightcraft_workspace_ui::saved::step(
                    ui,
                    &crate::workspace::sheet::palette(ui, &t),
                    t.pressed,
                    r,
                    resp.hovered(),
                    history_row(i, cursor),
                    &label,
                );
                paint(ui.painter(), Rect::from_min_size(r.min + vec2(0.0, 4.0), vec2(16.0, 16.0)), Icon::Clock, icon);
                if resp.clicked() {
                    let _ = saved(app, p.stamp, Action::Restore(i));
                }
                // Native egui popups route Tab away from SDK stops. The SDK menu must own this layer.
                if !measuring && !crate::widgets::carrying(ui.ctx()) {
                    let mut targets = Vec::new();
                    let mut layer = None;
                    let mut action = None;
                    craft::ui::menu::Menu::context(crate::i18n::tr("History"), &resp).id_salt(("history-menu", "history", id.0, i)).show(
                        ui,
                        |ui, menu| {
                            layer = Some(ui.layer_id());
                            if !interactive {
                                ui.disable();
                            }
                            if history_menu_action(ui, ("history", id.0, i, "virtualCopy"), "Create Virtual Copy from Step", &mut targets) {
                                action = Some(HistoryMenuAction::VirtualCopy);
                                menu.request_close();
                            }
                            if history_menu_action(ui, ("history", id.0, i, "before"), "Copy History Step Settings to Before", &mut targets) {
                                action = Some(HistoryMenuAction::Before);
                                menu.request_close();
                            }
                            if history_menu_action(ui, ("history", id.0, i, "createVersion"), "Create Version from Step", &mut targets) {
                                action = Some(HistoryMenuAction::CreateVersion);
                                menu.request_close();
                            }
                            Divider::horizontal().show(ui);
                            if history_menu_action(ui, ("history", id.0, i, "clear"), "Clear History", &mut targets) {
                                action = Some(HistoryMenuAction::Clear);
                                menu.request_close();
                            }
                        },
                    );
                    let eligible = publish_history_menu(ui.ctx(), layer, targets);
                    if interactive && eligible {
                        match action {
                            Some(HistoryMenuAction::VirtualCopy) => create_copy(app, ui, id, i, true),
                            Some(HistoryMenuAction::Before) => {
                                let _ = saved(app, p.stamp, Action::BeforeStep(i));
                            }
                            Some(HistoryMenuAction::CreateVersion) => {
                                if saved(app, p.stamp, Action::Restore(i)).is_ok() {
                                    let stamp = lightcraft_workspace_runtime::saved::stamp(&app.session, id);
                                    let _ = saved(app, stamp, Action::Create(Some(&h.label)));
                                }
                            }
                            Some(HistoryMenuAction::Clear) => {
                                let _ = saved(app, p.stamp, Action::Clear);
                            }
                            None => {}
                        }
                    }
                }
            });
        }
        earlier_edits(app, ui, &p);
    });
}

enum VersionMenuAction {
    VirtualCopy,
    Restore,
    Update,
    Rename,
    Before,
    Delete,
}
enum HistoryMenuAction {
    VirtualCopy,
    Before,
    CreateVersion,
    Clear,
}

/// Draw real SDK actions, but do not publish or run app effects from a fading exit body.
fn history_menu_action(ui: &mut egui::Ui, key: (&str, u64, usize, &str), label: &'static str, targets: &mut Vec<(String, egui::Response)>) -> bool {
    let shown = craft::ui::menu::MenuItem::new(crate::i18n::tr(label)).id_salt(("history-action", key)).enabled(ui.is_enabled()).show(ui);
    let measuring = ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx());
    if measuring {
        return false;
    }
    let ran = ui.is_enabled() && shown.ran;
    targets.push((format!("{}Menu:{}:{}", key.0, key.2, key.3), shown.response));
    ran
}

/// The Area stores its CURRENT interactability after its body returns. Querying it inside
/// the closure would use the previous pass and break same-target reopen during the exit.
fn publish_history_menu(ctx: &egui::Context, layer: Option<egui::LayerId>, targets: Vec<(String, egui::Response)>) -> bool {
    let eligible = layer.and_then(|layer| egui::AreaState::load(ctx, layer.id)).is_some_and(|state| state.interactable);
    if eligible {
        for (name, response) in targets {
            crate::widgets::register_response(name, response.rect, &response);
        }
    }
    eligible
}

// The inherited direct-control disabled/measurement checks have no popup layer.
#[cfg(test)]
fn history_action(ui: &mut egui::Ui, key: (&str, u64, usize, &str), label: &'static str) -> bool {
    let mut targets = Vec::new();
    let ran = history_menu_action(ui, key, label, &mut targets);
    for (name, response) in targets {
        crate::widgets::register_response(name, response.rect, &response);
    }
    ran
}

#[cfg(test)]
#[path = "history_sdk_action_tests.rs"]
mod history_sdk_action_tests;
