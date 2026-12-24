//! Host adapter for the Presets panel. Layout, search/folds, rows, menus and picker rows live in
//! `lightcraft-workspace-ui`; cached models and command validation live in `lightcraft-workspace-runtime`.
use std::sync::Arc;

use egui::{Rect, pos2, vec2};
#[cfg(test)]
use lightcraft_develop::Preset;
use lightcraft_engine::presets::PresetList;
use lightcraft_workspace_api::presets::{Action, Applied, Operation, PresetEntry, PresetPanel, Request};
use lightcraft_workspace_runtime::presets::{self as presets_runtime, AppliedPreset};
use lightcraft_workspace_ui::{labels::Labels, presets as presets_view};
use serde_json::{Value, json};

use crate::{HoverPreview, LightcraftApp};

/// Long edge of preset thumbnails (px).
const THUMB_EDGE: usize = 128;

/// The preset each photo was given, with its settings right after: the panel marks it while the
/// photo still has exactly those settings, so it is still marked on coming back to the photo
/// (issue #2392) and drops once the photo is edited further.
#[derive(Clone, Default)]
struct AppliedByPhoto(std::collections::HashMap<lightcraft_catalog::PhotoId, (String, Arc<lightcraft_develop::DevelopSettings>)>);

impl AppliedByPhoto {
    const ID: &'static str = "preset-applied-by-photo";

    fn remember(ctx: &egui::Context, session: &lightcraft_engine::Session, preset: &str) {
        let id = egui::Id::unique(Self::ID);
        let mut map: Self = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
        for photo in session.selected() {
            if let Some(d) = session.develop_of(photo) {
                map.0.insert(photo, (preset.to_string(), d));
            }
        }
        ctx.data_mut(|d| d.insert_temp(id, map));
    }

    fn of(ctx: &egui::Context, session: &lightcraft_engine::Session, photo: Option<lightcraft_catalog::PhotoId>) -> Option<String> {
        let photo = photo?;
        let map: Self = ctx.data(|d| d.get_temp(egui::Id::unique(Self::ID)))?;
        let (preset, then) = map.0.get(&photo)?;
        let now = session.develop_of(photo)?;
        (Arc::ptr_eq(then, &now) || **then == *now).then(|| preset.clone())
    }
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("workspace-presets-words");
    if let Some((_, text)) = ctx.data(|data| data.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return text;
    }
    let keys = presets_view::KEYS.iter().chain(lightcraft_workspace_ui::slider::KEYS.iter()).copied();
    let mut labels = Labels::new(keys.map(|key| (key, crate::i18n::tr(key).to_owned())));
    for preset in lightcraft_engine::presets::builtin() {
        for name in [preset.name, preset.group] {
            let value = crate::i18n::builtin_label(&name, true).to_owned();
            labels.set(name, value);
        }
    }
    let text = Arc::new(labels);
    ctx.data_mut(|data| data.insert_temp(id, (language, text.clone())));
    text
}

fn request(model: &PresetPanel, session: &lightcraft_engine::Session, operation: Operation) -> Request {
    Request::new(model.library, model.generation, presets_runtime::scope(session), operation)
}

fn run_operation(app: &mut LightcraftApp, model: &PresetPanel, operation: Operation) -> Result<Value, String> {
    let (id, params) = presets_runtime::command(app.runtime().session(), &request(model, app.runtime().session(), operation))?;
    app.run(id, params)
}

struct HostAdapter<'a> {
    app: &'a mut LightcraftApp,
}

impl presets_view::Host for HostAdapter<'_> {
    fn thumbnails(&self) -> bool {
        self.app.ui.preset_thumbs
    }

    fn set_thumbnails(&mut self, on: bool) {
        self.app.ui.preset_thumbs = on;
    }

    fn thumbnail(&mut self, id: &str) -> Option<(egui::TextureId, egui::Vec2)> {
        let active = self.app.runtime().active_photo_id()?;
        let preset = self.app.runtime().session().presets.iter().find(|p| p.id == id)?.clone();
        let settings = self.app.runtime_mut().session_mut().preset_applied(active, &preset, 1.0)?;
        let job = self.app.runtime_mut().session_mut().variant_job(active, &settings, THUMB_EDGE)?;
        let texture = self.app.renderer.variant(job)?;
        Some((texture.id(), vec2(texture.size[0] as f32, texture.size[1] as f32)))
    }

    fn hover(&mut self, _ctx: &egui::Context, id: &str, label: &str) {
        let Some(active) = self.app.runtime().active_photo_id() else { return };
        let Some(preset) = self.app.runtime().session().presets.iter().find(|p| p.id == id).cloned() else { return };
        if let Some(settings) = self.app.runtime_mut().session_mut().preset_applied(active, &preset, 1.0) {
            self.app.hover_preview = Some(HoverPreview { label: label.to_owned(), settings });
        }
    }

    fn hover_active(&self) -> bool {
        self.app.hover_preview.is_some()
    }
}

fn apply_action(app: &mut LightcraftApp, ctx: &egui::Context, model: &PresetPanel, action: Action) {
    let amt_id = egui::Id::unique("preset-amount");
    match action {
        Action::Apply { id, name } => {
            let operation = Operation::Apply { id: id.clone(), amount: 100.0 };
            if run_operation(app, model, operation).is_ok() {
                AppliedByPhoto::remember(ctx, app.runtime().session(), &id);
                ctx.data_mut(|d| d.insert_temp(amt_id, AppliedPreset::new(app.runtime().session(), id, 100.0)));
                app.toast(ctx, crate::i18n::tr_format!("Preset: {name}", name = name));
            }
        }
        Action::SetAmount { id, amount } => {
            let req = request(model, app.runtime().session(), Operation::Amount { id: id.clone(), amount });
            match presets_runtime::amount_commands(app.runtime().session(), &req) {
                Ok(mut commands) if commands.len() == 2 => {
                    let undo = commands.remove(0);
                    let apply = commands.remove(0);
                    if app.run(undo.0, undo.1).is_ok() {
                        if app.run(apply.0, apply.1).is_ok() {
                            AppliedByPhoto::remember(ctx, app.runtime().session(), &id);
                            ctx.data_mut(|d| d.insert_temp(amt_id, AppliedPreset::new(app.runtime().session(), id, amount)));
                        } else {
                            let _ = app.run("edit.redo", json!({}));
                            ctx.data_mut(|d| d.remove::<AppliedPreset>(amt_id));
                        }
                    }
                }
                _ => {
                    ctx.data_mut(|d| d.remove::<AppliedPreset>(amt_id));
                }
            }
        }
        Action::Favorite { id, favorite } => {
            let _ = run_operation(app, model, Operation::Favorite { id, favorite });
        }
        Action::Update { id, name } => match run_operation(app, model, Operation::Update { id }) {
            Ok(_) => app.toast(ctx, crate::i18n::tr_format!("Updated “{name}”", name = name)),
            Err(e) => app.toast(ctx, e),
        },
        Action::PromptRename { id, name } => {
            crate::panels::dialogs::prompt(app, "Rename Preset", "Preset name", &name, "preset.rename", json!({"id": id}), "name");
        }
        Action::Move { id, group } => {
            let _ = run_operation(app, model, Operation::Move { id, group });
        }
        Action::PromptMoveNewGroup { id } => {
            crate::panels::dialogs::prompt(app, "Move Preset to New Group", "Group name", "", "preset.move", json!({"id": id}), "group");
        }
        Action::PromptNewGroup => {
            crate::panels::dialogs::prompt(app, "New Preset Group", "Group name", "", "preset.createGroup", json!({}), "name");
        }
        Action::Delete { id } => {
            let _ = run_operation(app, model, Operation::Delete { id });
        }
        Action::FavoriteGroup { group, favorite } => {
            let _ = run_operation(app, model, Operation::FavoriteGroup { name: group, favorite });
        }
        Action::PromptRenameGroup { group } => {
            crate::panels::dialogs::prompt(
                app,
                "Rename Preset Group",
                "Group name",
                &group,
                "preset.renameGroup",
                json!({"name": group, "library": app.runtime().library_generation()}),
                "to",
            );
        }
        Action::DeleteGroup { group, ids, library } => {
            if ids.is_empty() {
                if let Err(e) = run_operation(app, model, Operation::DeleteGroup { name: group, expect: None }) {
                    app.toast(ctx, e);
                }
            } else {
                app.ui.dialog = Some(crate::state::Dialog::DeletePresetGroup { name: group, ids, library });
            }
        }
        Action::ExportGroup { group } => {
            let _ = run_operation(app, model, Operation::ExportGroup { group });
        }
        Action::ToggleThumbnails => app.ui.preset_thumbs = !app.ui.preset_thumbs,
        Action::Import => {
            let _ = run_operation(app, model, Operation::Import);
        }
        Action::ExportUsers => {
            let _ = run_operation(app, model, Operation::ExportUsers);
        }
        Action::OpenCreate => app.ui.dialog = Some(crate::state::Dialog::create_preset()),
        Action::TogglePanel => {
            let _ = app.run("panel.presets", json!({}));
        }
    }
}

/// The Presets panel: the Favorites section of starred presets on top (issue #1999), then the
/// groups of built-in and user presets, each row applying its preset on click.
pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.presets.read(runtime.session())
    };
    let measuring = craft::ui::runtime::measure::active(ui.ctx());
    let amt_id = egui::Id::unique("preset-amount");
    let stored: Option<AppliedPreset> = ui.data(|d| d.get_temp(amt_id));
    let applied =
        stored.as_ref().filter(|last| last.is_current(app.runtime().session())).map(|last| Applied { id: last.id.clone(), amount: last.amount });
    if !measuring && stored.as_ref().is_some_and(|last| last.is_stale(app.runtime().session())) {
        ui.data_mut(|d| d.remove::<AppliedPreset>(amt_id));
    }
    let active = app.runtime().active_photo_id();
    let options = presets_view::Options {
        workspace: app.ui.workflow.is_some(),
        inline: app.ui.workflow.is_some() && crate::workspace::inline_presets(app),
        active: active.map(|id| id.0),
        marked: AppliedByPhoto::of(ui.ctx(), app.runtime().session(), active),
        applied,
    };
    let text = words(ui.ctx());
    let output = {
        let mut host = HostAdapter { app };
        presets_view::show(ui, &model, &options, &mut host, &text)
    };
    let ctx = ui.ctx().clone();
    for action in output.actions {
        apply_action(app, &ctx, &model, action);
    }
}

/// The presets as the rows of a picker (a combo box's list), in list order with a header row
/// wherever the group changes. Only the rows in view are built (10 000+ presets made an open
/// picker take seconds a frame). Returns the id of the preset clicked.
pub fn picker_rows(ui: &mut egui::Ui, salt: &str, presets: &PresetList, selected: Option<&str>) -> Option<String> {
    let id = egui::Id::unique("preset-picker-entries");
    let entries = match ui.ctx().data(|d| d.get_temp::<(u64, Arc<Vec<PresetEntry>>)>(id)) {
        Some((generation, entries)) if generation == presets.generation() => entries,
        _ => {
            let entries = Arc::new(
                presets
                    .iter()
                    .map(|p| PresetEntry { id: p.id.clone(), name: p.name.clone(), group: p.group.clone(), builtin: p.builtin, favorite: p.favorite })
                    .collect::<Vec<_>>(),
            );
            ui.ctx().data_mut(|d| d.insert_temp(id, (presets.generation(), entries.clone())));
            entries
        }
    };
    let text = words(ui.ctx());
    presets_view::picker_rows(ui, salt, presets.generation(), &entries, selected, &text)
}

/// The part of a `size` image that covers `r` (centre crop), as texture coordinates.
pub fn cover_uv(r: Rect, size: [usize; 2]) -> Rect {
    let uv = lightcraft_workspace_api::presets::cover_uv([r.width(), r.height()], [size[0] as f32, size[1] as f32]);
    Rect::from_min_max(pos2(uv[0], uv[1]), pos2(uv[2], uv[3]))
}

#[cfg(test)]
#[path = "presets/preset_options_external_20261119.rs"]
mod preset_options_external_20261119;

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    fn panel_harness(height: f32) -> Harness<'static, LightcraftApp> {
        let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), crate::Services { png: None, ..Default::default() });
        app.ui.preset_thumbs = false;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(&ctx);
        app.install_framework(&ctx);
        let mut h = Harness::builder().with_context(ctx).with_size(vec2(320.0, height)).build_ui_state(
            |ui, app: &mut LightcraftApp| {
                crate::widgets::take_registries(ui.ctx());
                app.hover_preview = None;
                let measuring = ui.data(|d| d.get_temp::<bool>(egui::Id::unique("preset-test-measure"))).unwrap_or(false);
                if measuring {
                    craft::ui::runtime::measure::run(&ui.ctx().clone(), || super::show(app, ui));
                } else {
                    super::show(app, ui);
                }
                (app.widgets, app.widget_hits) = crate::widgets::take_registries(ui.ctx());
            },
            app,
        );
        h.run_steps(5);
        h
    }

    fn first_row(h: &Harness<'_, LightcraftApp>) -> String {
        h.state()
            .widgets
            .iter()
            .find(|(id, rect)| id.starts_with("preset:") && rect.top() > 60.0 && rect.bottom() < 500.0)
            .map(|(id, _)| id.clone())
            .expect("visible real preset row")
    }

    fn pointer(h: &mut Harness<'_, LightcraftApp>, widget: &str, button: egui::PointerButton) {
        let rect = h.state().widgets.iter().find(|(id, _)| id == widget).unwrap().1;
        let pos = rect.center();
        h.event(egui::Event::PointerMoved(pos));
        h.run_steps(2);
        h.event(egui::Event::PointerButton { pos, button, pressed: true, modifiers: egui::Modifiers::NONE });
        h.run_steps(1);
        h.event(egui::Event::PointerButton { pos, button, pressed: false, modifiers: egui::Modifiers::NONE });
        h.run_steps(3);
    }

    #[test]
    fn sdk_preset_pointer_applies_one_command_and_undo_restores_photo() {
        let mut h = panel_harness(600.0);
        let photo = h.state().session.active().unwrap();
        let before = h.state().session.develop_of(photo).unwrap();
        let row = first_row(&h);
        let preset = h.state().session.presets.iter().find(|p| row == format!("preset:{}", p.id)).unwrap().clone();
        let expected = h.state_mut().session.preset_applied(photo, &preset, 1.0).unwrap();
        let commits = h.state().session.commits();
        pointer(&mut h, &row, egui::PointerButton::Primary);
        assert_eq!(h.state().session.commits(), commits + 1);
        assert_eq!(*h.state().session.develop_of(photo).unwrap(), expected);
        assert!(h.state().widgets.iter().any(|(id, _)| id == "presetApplied"));
        h.state_mut().run("edit.undo", json!({})).unwrap();
        h.run_steps(3);
        assert_eq!(h.state().session.develop_of(photo).unwrap(), before);
        assert!(!h.state().widgets.iter().any(|(id, _)| id == "presetApplied"));
    }

    #[test]
    fn sdk_preset_keyboard_activation_is_one_apply_not_an_egui_double_dispatch() {
        for key in [egui::Key::Enter, egui::Key::Space] {
            let mut h = panel_harness(600.0);
            let row = first_row(&h);
            let hit = h.state().widget_hits.iter().find(|(id, _)| id == &row).unwrap().1;
            h.ctx.memory_mut(|memory| memory.request_focus(hit.id));
            h.run_steps(2);
            let commits = h.state().session.commits();
            h.key_press(key);
            h.run_steps(3);
            assert_eq!(h.state().session.commits(), commits + 1, "{key:?}");
        }
    }

    #[test]
    fn sdk_preset_right_click_favorites_and_escape_do_not_apply() {
        let mut h = panel_harness(600.0);
        let row = first_row(&h);
        let commits = h.state().session.commits();
        pointer(&mut h, &row, egui::PointerButton::Secondary);
        assert_eq!(h.state().session.commits(), commits);
        h.get_by_label("Add to Favorites").click();
        h.run_steps(3);
        let pid = row.strip_prefix("preset:").unwrap();
        assert!(h.state().session.presets.iter().find(|p| p.id == pid).unwrap().favorite);
        assert!(h.state().session.undo.is_empty(), "favorite does not develop a photo");
        pointer(&mut h, &row, egui::PointerButton::Secondary);
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert!(h.query_by_label("Remove from Favorites").is_none());
        assert!(h.state().session.undo.is_empty());
    }

    #[test]
    fn sdk_preset_no_selection_refuses_apply_but_preserves_context_menu() {
        let mut h = panel_harness(600.0);
        h.state_mut().session.selection = Default::default();
        h.run_steps(3);
        let row = first_row(&h);
        let commits = h.state().session.commits();
        pointer(&mut h, &row, egui::PointerButton::Primary);
        assert_eq!(h.state().session.commits(), commits);
        assert!(!h.state().widgets.iter().any(|(id, _)| id == "presetApplied"));
        pointer(&mut h, &row, egui::PointerButton::Secondary);
        assert!(h.query_by_label("Add to Favorites").is_some());
    }

    #[test]
    fn sdk_preset_active_outside_selection_is_not_edited_or_marked() {
        let mut h = panel_harness(600.0);
        let active = h.state().session.active().unwrap();
        let selected = h.state_mut().session.visible().iter().copied().find(|id| *id != active).unwrap();
        h.state_mut().session.selection.ids = vec![selected];
        let before = h.state().session.develop_of(active).unwrap();
        let row = first_row(&h);
        pointer(&mut h, &row, egui::PointerButton::Primary);
        assert_eq!(h.state().session.develop_of(active).unwrap(), before);
        assert!(!h.state().widgets.iter().any(|(id, _)| id == "presetApplied"));
        h.state_mut().session.selection.active = Some(selected);
        h.run_steps(3);
        assert!(h.state().widgets.iter().any(|(id, _)| id == "presetApplied"));
    }

    #[test]
    fn sdk_preset_hover_cancels_on_exit_without_undo_or_photo_edit() {
        let mut h = panel_harness(600.0);
        let active = h.state().session.active().unwrap();
        let before = h.state().session.develop_of(active).unwrap();
        let row = first_row(&h);
        let pos = h.state().widgets.iter().find(|(id, _)| id == &row).unwrap().1.center();
        h.event(egui::Event::PointerMoved(pos));
        h.run_steps(3);
        assert!(h.state().hover_preview.is_some());
        assert!(h.state().session.undo.is_empty());
        h.event(egui::Event::PointerGone);
        h.run_steps(3);
        assert!(h.state().hover_preview.is_none());
        assert_eq!(h.state().session.develop_of(active).unwrap(), before);
    }

    #[test]
    fn sdk_preset_measure_does_not_apply_preview_or_publish_row_targets() {
        let mut h = panel_harness(600.0);
        let row = first_row(&h);
        let pos = h.state().widgets.iter().find(|(id, _)| id == &row).unwrap().1.center();
        let commits = h.state().session.commits();
        h.ctx.data_mut(|data| data.insert_temp(egui::Id::unique("preset-test-measure"), true));
        h.event(egui::Event::PointerMoved(pos));
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
        h.run_steps(3);
        assert_eq!(h.state().session.commits(), commits);
        assert!(h.state().hover_preview.is_none());
        assert!(!h.state().widgets.iter().any(|(id, _)| id.starts_with("preset:")));
        h.ctx.data_mut(|data| data.insert_temp(egui::Id::unique("preset-test-measure"), false));
        h.run_steps(3);
        pointer(&mut h, &row, egui::PointerButton::Primary);
        assert_eq!(h.state().session.commits(), commits + 1, "the real pass still owns the command");
    }

    #[test]
    fn sdk_preset_large_collection_keeps_virtualization_and_exact_clipping() {
        let mut h = panel_harness(240.0);
        h.state_mut().session.add_presets(
            (0..5000)
                .map(|i| Preset {
                    id: format!("user.sdk.{i}"),
                    name: format!("Preset {i}"),
                    group: "AAA scale".into(),
                    settings: json!({"light": {"exposure": 0.5}}),
                    favorite: false,
                    builtin: false,
                })
                .collect(),
        );
        h.run_steps(4);
        let rows: Vec<_> = h.state().widget_hits.iter().filter(|(id, _)| id.starts_with("preset:")).collect();
        assert!((2..20).contains(&rows.len()), "only visible rows plus one-row overscan: {}", rows.len());
        assert!(rows.iter().all(|(_, hit)| hit.interact_rect.top() >= 0.0 && hit.interact_rect.bottom() <= 240.0));
        assert!(rows.iter().any(|(id, _)| id.starts_with("preset:user.sdk.")));
    }

    #[test]
    fn sdk_preset_tab_reaches_named_row_then_enter_applies() {
        let mut h = panel_harness(600.0);
        let row = first_row(&h);
        let hit = h.state().widget_hits.iter().find(|(id, _)| id == &row).unwrap().1;
        let preset = h.state().session.presets.iter().find(|p| row == format!("preset:{}", p.id)).unwrap();
        let name = crate::i18n::builtin_label(&preset.name, preset.builtin).to_string();
        assert!(h.query_by_role_and_label(egui::accesskit::Role::TreeItem, &name).is_some());
        for _ in 0..100 {
            if h.ctx.memory(|memory| memory.focused()) == Some(hit.id) {
                break;
            }
            h.key_press(egui::Key::Tab);
            h.run_steps(1);
        }
        assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(hit.id), "a real Tab stop, not just a painted label");
        let commits = h.state().session.commits();
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert_eq!(h.state().session.commits(), commits + 1);
    }

    #[test]
    fn sdk_preset_amount_replaces_only_its_preset_undo_step() {
        let mut h = panel_harness(600.0);
        let photo = h.state().session.active().unwrap();
        let before = h.state().session.develop_of(photo).unwrap();
        let row = first_row(&h);
        pointer(&mut h, &row, egui::PointerButton::Primary);
        let rect = h.state().widgets.iter().find(|(id, _)| id == "slider:presetAmount").unwrap().1;
        let pos = egui::pos2(egui::lerp(rect.x_range(), 0.25), rect.center().y);
        h.event(egui::Event::PointerMoved(pos));
        h.run_steps(2);
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
        h.run_steps(1);
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
        h.run_steps(3);
        let applied: AppliedPreset = h.ctx.data(|data| data.get_temp(egui::Id::unique("preset-amount"))).unwrap();
        assert!(applied.amount < 100.0, "the actual Amount control changed the amount");
        assert_eq!(h.state().session.undo.len(), 1, "one undo still removes the whole preset");
        h.state_mut().run("edit.undo", json!({})).unwrap();
        h.run_steps(3);
        assert_eq!(h.state().session.develop_of(photo).unwrap(), before);
        pointer(&mut h, &row, egui::PointerButton::Primary);
        h.state_mut().run("develop.set", json!({"values": {"light.exposure": 0.75}})).unwrap();
        h.run_steps(3);
        assert!(!h.state().widgets.iter().any(|(id, _)| id == "slider:presetAmount"));
        assert_eq!(h.state().session.develop_of(photo).unwrap().light.exposure, 0.75);
    }

    #[test]
    fn sdk_preset_carrying_blocks_context_menu() {
        let mut h = panel_harness(600.0);
        let row = first_row(&h);
        crate::widgets::set_carrying(&h.ctx, true);
        pointer(&mut h, &row, egui::PointerButton::Secondary);
        assert!(h.query_by_label("Add to Favorites").is_none());
        assert!(h.state().session.undo.is_empty());
        crate::widgets::set_carrying(&h.ctx, false);
        pointer(&mut h, &row, egui::PointerButton::Secondary);
        assert!(h.query_by_label("Add to Favorites").is_some());
    }

    #[test]
    fn sdk_preset_repeated_right_click_moves_menu_without_one_frame_flash() {
        let mut h = panel_harness(600.0);
        let row = first_row(&h);
        pointer(&mut h, &row, egui::PointerButton::Secondary);
        let old = h.get_by_label("Add to Favorites").rect();
        let rect = h.state().widgets.iter().find(|(id, _)| id == &row).unwrap().1;
        let pos = egui::pos2(rect.left() + 8.0, rect.center().y);
        h.event(egui::Event::PointerMoved(pos));
        h.run_steps(2);
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed: true, modifiers: egui::Modifiers::NONE });
        h.run_steps(1);
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed: false, modifiers: egui::Modifiers::NONE });
        h.run_steps(3);
        let moved = h.get_by_label("Add to Favorites").rect();
        assert_ne!(moved.min, old.min, "menu relocates to the new right-click");
        assert!(h.state().session.undo.is_empty());
    }

    #[test]
    fn amount_slider_does_not_undo_a_later_edit() {
        let mut session = lightcraft_engine::Session::with_demo();
        let pid = "lc.golden-hour";
        session.execute("preset.apply", &json!({"id": pid})).unwrap();
        let state = AppliedPreset::new(&session, pid.into(), 100.0);
        assert!(state.is_current(&session));
        session.execute("develop.set", &json!({"values": {"light.exposure": 0.75}})).unwrap();
        assert!(!state.is_current(&session), "a newer edit owns the undo step");
    }

    #[test]
    fn amount_slider_does_not_undo_on_another_photo() {
        let mut session = lightcraft_engine::Session::with_demo();
        let pid = "lc.golden-hour";
        session.execute("preset.apply", &json!({"id": pid})).unwrap();
        let state = AppliedPreset::new(&session, pid.into(), 100.0);
        let active = session.active();
        let other = session.visible().iter().copied().find(|id| Some(*id) != active).unwrap();
        session.execute("library.select", &json!({"ids": [other.0]})).unwrap();
        assert!(!state.is_current(&session), "the preset belongs to the earlier selection");
    }
}
