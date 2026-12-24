//! Complete version/history surfaces. Every business intent carries the displayed snapshot stamp.
use crate::text_button::show as text_button;
use crate::{
    form,
    icons::{Icon, paint},
    labels::Labels,
    panel::{header, padded},
    saved::history_row,
    target as host,
    theme::Tokens,
};
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _};
use craft::ui::display::Divider;
use egui::{Rect, pos2, vec2};
use lightcraft_workspace_api::saved::{Timeline, TimelineOperation as T};
#[derive(Default)]
pub struct Text {
    pub words: Labels,
    pub times: Vec<String>,
    pub history: Vec<String>,
    pub earlier: Vec<String>,
}
#[derive(Clone, Copy)]
pub struct Options {
    pub instrument: bool,
    pub active: bool,
}
#[derive(Default)]
pub struct Shown {
    pub actions: Vec<T>,
    pub pictures: Vec<Picture>,
    pub hovered: Option<usize>,
}
pub struct Picture {
    pub index: usize,
    pub rect: Rect,
    painter: egui::Painter,
    slot: egui::layers::ShapeIdx,
}
impl Picture {
    pub fn resolve(&self, texture: Option<(egui::TextureId, [usize; 2])>) {
        if let Some((id, size)) = texture {
            let aspect = size[0].max(1) as f32 / size[1].max(1) as f32;
            let a = self.rect.width().max(1.) / self.rect.height().max(1.);
            let uv = if aspect > a {
                let w = a / aspect;
                Rect::from_min_max(pos2((1. - w) / 2., 0.), pos2((1. + w) / 2., 1.))
            } else {
                let h = aspect / a;
                Rect::from_min_max(pos2(0., (1. - h) / 2.), pos2(1., (1. + h) / 2.))
            };
            let mut m = egui::Mesh::with_texture(id);
            m.add_rect_with_uv(self.rect, uv, egui::Color32::WHITE);
            self.painter.set(self.slot, egui::Shape::mesh(m));
        }
    }
}
pub const KEYS: &[&str] = &[
    "Versions",
    "History",
    "Create Version",
    "Named ({named_n})",
    "Auto ({})",
    "No automatic versions.",
    "No versions yet. Create one to keep this look.",
    "Version",
    "The photo has these settings",
    "Click to restore · double-click to rename",
    "Restore",
    "Update with Current Settings",
    "Rename…",
    "Create Virtual Copy from Version",
    "Set as Before",
    "Delete",
    "Earlier Edits",
    "No edits yet.",
    "Create Virtual Copy from Step",
    "Copy History Step Settings to Before",
    "Create Version from Step",
    "Clear History",
];
pub fn versions(ui: &mut egui::Ui, p: &Timeline, text: &Text, options: Options) -> Shown {
    let mut shown = Shown::default();
    let id = p.stamp.photo.id;
    let measuring = form::measuring(ui);
    let interactive = ui.is_enabled() && !measuring && options.active;
    header(ui, text.words.text("Versions"));
    let t = Tokens::get(ui.ctx());
    padded(ui, options.instrument, |ui| {
        if !interactive {
            ui.disable();
        }
        if text_button(ui, "versionCreate", text.words.text("Create Version"), false).clicked() {
            shown.actions.push(T::Create);
        }
        ui.add_space(8.0);
        // Named (made by you) and Auto (made by LightCraft) versions
        let tab_id = egui::Id::unique("versions-tab");
        let mut auto: bool = ui.data(|d| d.get_temp(tab_id)).unwrap_or(false);
        let named_n = p.versions.iter().filter(|v| !v.auto).count();
        let items = [("Named", "named"), ("Auto", "auto")];
        let labels = [
            text.words.format("Named ({named_n})", &[("named_n", named_n.to_string())]),
            text.words.format("Auto ({})", &[("", (p.versions.len() - named_n).to_string())]),
        ];
        let items: Vec<(&str, &str)> = items.iter().zip(&labels).map(|((_, k), l)| (l.as_str(), *k)).collect();
        if let Some(i) = crate::panel::segmented(ui, "versionsTab", &items, Some(auto as usize), 2, options.instrument) {
            auto = i == 1;
            ui.data_mut(|d| d.insert_temp(tab_id, auto));
        }
        ui.add_space(6.0);
        let rows = p.versions.iter().enumerate().filter(|(_, v)| v.auto == auto);
        if (auto && named_n == p.versions.len()) || (!auto && named_n == 0) {
            let msg = if auto { "No automatic versions." } else { "No versions yet. Create one to keep this look." };
            ui.label(egui::RichText::new(text.words.text(msg)).color(t.text_dim));
        }
        // newest first
        for (i, v) in rows.rev() {
            ui.push_id(("version-row", id, i, p.stamp.photo.library, p.stamp.revision), |ui| {
                let (_, r) = ui.allocate_space(vec2(ui.available_width(), 58.0));
                let current = v.current;
                let resp = host::target(
                    ui,
                    ("version-row", id, i),
                    r,
                    host::Target::new(format!("{} — {} {}", v.name, text.words.text("Version"), i + 1)).selected(current).tooltip(
                        text.words.text(if current { "The photo has these settings" } else { "Click to restore · double-click to rename" }),
                    ),
                );
                if !measuring {
                    row_focus(ui, &resp, p, "version", i);
                    crate::registry::register_response(format!("version:{i}"), r, &resp);
                }
                let tr = crate::saved::version(
                    ui,
                    &crate::theme::palette(ui, &t),
                    r,
                    &resp,
                    v,
                    text.times.get(i).map_or(v.created.as_str(), String::as_str),
                );
                if !measuring {
                    shown.pictures.push(Picture { index: i, rect: tr, painter: ui.painter().clone(), slot: ui.painter().add(egui::Shape::Noop) });
                }
                if current {
                    paint(ui.painter(), Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(14.0, 14.0)), Icon::Check, t.accent);
                }
                if interactive && resp.hovered() && !current {
                    shown.hovered = Some(i);
                }
                if resp.double_clicked() {
                    shown.actions.push(T::Rename(i));
                } else if resp.clicked() && !current {
                    shown.actions.push(T::RestoreVersion(i));
                }
                // Native egui popups route Tab away from SDK stops. The SDK menu must own this layer.
                if !measuring && !crate::registry::carrying(ui.ctx()) {
                    let mut targets = Vec::new();
                    let mut layer = None;
                    let mut action = None;
                    craft::ui::menu::Menu::context(text.words.text("Version").to_owned(), &resp).id_salt(("history-menu", "version", id, i)).show(
                        ui,
                        |ui, menu| {
                            layer = Some(ui.layer_id());
                            if !interactive {
                                ui.disable();
                            }
                            if history_menu_action(ui, ("version", id, i, "restore"), "Restore", &mut targets, text) {
                                action = Some(VersionMenuAction::Restore);
                                menu.request_close();
                            }
                            if history_menu_action(ui, ("version", id, i, "update"), "Update with Current Settings", &mut targets, text) {
                                action = Some(VersionMenuAction::Update);
                                menu.request_close();
                            }
                            if history_menu_action(ui, ("version", id, i, "rename"), "Rename…", &mut targets, text) {
                                action = Some(VersionMenuAction::Rename);
                                menu.request_close();
                            }
                            if history_menu_action(ui, ("version", id, i, "virtualCopy"), "Create Virtual Copy from Version", &mut targets, text) {
                                action = Some(VersionMenuAction::VirtualCopy);
                                menu.request_close();
                            }
                            if history_menu_action(ui, ("version", id, i, "before"), "Set as Before", &mut targets, text) {
                                action = Some(VersionMenuAction::Before);
                                menu.request_close();
                            }
                            Divider::horizontal().show(ui);
                            if history_menu_action(ui, ("version", id, i, "delete"), "Delete", &mut targets, text) {
                                action = Some(VersionMenuAction::Delete);
                                menu.request_close();
                            }
                        },
                    );
                    let eligible = publish_history_menu(ui.ctx(), layer, targets);
                    if interactive
                        && eligible
                        && let Some(action) = action
                    {
                        shown.actions.push(match action {
                            VersionMenuAction::Restore => T::RestoreVersion(i),
                            VersionMenuAction::Update => T::Update(i),
                            VersionMenuAction::Rename => T::Rename(i),
                            VersionMenuAction::VirtualCopy => T::CopyVersion(i),
                            VersionMenuAction::Before => T::BeforeVersion(i),
                            VersionMenuAction::Delete => T::Delete(i),
                        });
                    }
                }
            });
        }
    });
    shown
}

pub fn earlier_edits(ui: &mut egui::Ui, p: &Timeline, text: &Text) -> Vec<T> {
    let mut actions = Vec::new();
    if p.earlier_edits.is_empty() {
        return actions;
    }
    ui.push_id(("earlier-edits", p.stamp.photo.id, p.stamp.photo.library, p.stamp.revision), |ui| {
        ui.collapsing(text.words.text("Earlier Edits"), |ui| {
            for (index, step) in p.earlier_edits.iter().enumerate().rev() {
                let label = text.earlier.get(index).map_or(step.label.as_str(), String::as_str);
                if ui.button(format!("{} · {}", index + 1, label)).clicked() && !form::measuring(ui) {
                    actions.push(T::Earlier(index));
                }
            }
        });
    });
    actions
}

pub fn activity(ui: &mut egui::Ui, p: &Timeline, text: &Text, options: Options) -> Shown {
    let mut shown = Shown::default();
    let id = p.stamp.photo.id;
    let measuring = form::measuring(ui);
    let interactive = ui.is_enabled() && !measuring && options.active;
    header(ui, text.words.text("History"));
    let t = Tokens::get(ui.ctx());
    padded(ui, options.instrument, |ui| {
        if !interactive {
            ui.disable();
        }
        if p.history.is_empty() {
            ui.label(egui::RichText::new(text.words.text("No edits yet.")).color(t.text_dim));
        }
        let cursor = p.cursor;
        for (i, h) in p.history.iter().enumerate().rev() {
            ui.push_id(("history-row", id, i, p.stamp.photo.library, p.stamp.revision), |ui| {
                let (_, r) = ui.allocate_space(vec2(ui.available_width(), 24.0));
                let label = text.history.get(i).map_or(h.label.as_str(), String::as_str);
                let resp = host::target(ui, ("history-row", id, i), r, host::Target::new(label).selected(cursor == Some(i)));
                if !measuring {
                    row_focus(ui, &resp, p, "history", i);
                    crate::registry::register_response(format!("history:{i}"), r, &resp);
                }
                let icon = crate::saved::step(ui, &crate::theme::palette(ui, &t), t.pressed, r, resp.hovered(), history_row(i, cursor), label);
                paint(ui.painter(), Rect::from_min_size(r.min + vec2(0.0, 4.0), vec2(16.0, 16.0)), Icon::Clock, icon);
                if resp.clicked() {
                    shown.actions.push(T::Restore(i));
                }
                // Native egui popups route Tab away from SDK stops. The SDK menu must own this layer.
                if !measuring && !crate::registry::carrying(ui.ctx()) {
                    let mut targets = Vec::new();
                    let mut layer = None;
                    let mut action = None;
                    craft::ui::menu::Menu::context(text.words.text("History").to_owned(), &resp).id_salt(("history-menu", "history", id, i)).show(
                        ui,
                        |ui, menu| {
                            layer = Some(ui.layer_id());
                            if !interactive {
                                ui.disable();
                            }
                            if history_menu_action(ui, ("history", id, i, "virtualCopy"), "Create Virtual Copy from Step", &mut targets, text) {
                                action = Some(HistoryMenuAction::VirtualCopy);
                                menu.request_close();
                            }
                            if history_menu_action(ui, ("history", id, i, "before"), "Copy History Step Settings to Before", &mut targets, text) {
                                action = Some(HistoryMenuAction::Before);
                                menu.request_close();
                            }
                            if history_menu_action(ui, ("history", id, i, "createVersion"), "Create Version from Step", &mut targets, text) {
                                action = Some(HistoryMenuAction::CreateVersion);
                                menu.request_close();
                            }
                            Divider::horizontal().show(ui);
                            if history_menu_action(ui, ("history", id, i, "clear"), "Clear History", &mut targets, text) {
                                action = Some(HistoryMenuAction::Clear);
                                menu.request_close();
                            }
                        },
                    );
                    let eligible = publish_history_menu(ui.ctx(), layer, targets);
                    if interactive
                        && eligible
                        && let Some(action) = action
                    {
                        shown.actions.push(match action {
                            HistoryMenuAction::VirtualCopy => T::CopyStep(i),
                            HistoryMenuAction::Before => T::BeforeStep(i),
                            HistoryMenuAction::CreateVersion => T::CreateFromStep(i),
                            HistoryMenuAction::Clear => T::Clear,
                        });
                    }
                }
            });
        }
        shown.actions.extend(earlier_edits(ui, p, text));
    });
    shown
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
pub fn history_menu_action(
    ui: &mut egui::Ui,
    key: (&str, u64, usize, &str),
    label: &'static str,
    targets: &mut Vec<(String, egui::Response)>,
    text: &Text,
) -> bool {
    let shown = craft::ui::menu::MenuItem::new(text.words.text(label).to_owned()).id_salt(("history-action", key)).enabled(ui.is_enabled()).show(ui);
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
pub fn publish_history_menu(ctx: &egui::Context, layer: Option<egui::LayerId>, targets: Vec<(String, egui::Response)>) -> bool {
    let eligible = layer.and_then(|layer| egui::AreaState::load(ctx, layer.id)).is_some_and(|state| state.interactable);
    if eligible {
        for (name, response) in targets {
            crate::registry::register_response(name, response.rect, &response);
        }
    }
    eligible
}

#[derive(Clone)]
struct RowFocus {
    photo: lightcraft_workspace_api::PhotoRef,
    kind: &'static str,
    index: usize,
    id: egui::Id,
}
fn row_focus(ui: &egui::Ui, response: &egui::Response, p: &Timeline, kind: &'static str, index: usize) {
    let key = egui::Id::unique("workspace-timeline-row-focus");
    let prior = ui.data(|d| d.get_temp::<RowFocus>(key));
    if let Some(old) = prior.filter(|f| f.photo == p.stamp.photo && f.kind == kind && f.id != response.id) {
        let len = if kind == "version" { p.versions.len() } else { p.history.len() };
        if index == old.index.min(len.saturating_sub(1)) && ui.memory(|m| m.focused()) == Some(old.id) {
            response.request_focus();
        }
    }
    if response.has_focus() {
        ui.data_mut(|d| d.insert_temp(key, RowFocus { photo: p.stamp.photo, kind, index, id: response.id }));
    }
}
