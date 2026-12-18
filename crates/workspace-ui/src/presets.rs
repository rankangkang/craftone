//! Presets panel: grouped rows, search, favorites, amount, menus and picker rows.
//! Engine, renderer textures, dialogs and command execution stay with the host.
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::display::Divider;
use craft::ui::list::{ListRow, RowInk, RowOutput, ThumbAspect, ThumbSize};
use craft::ui::menu::{Menu, MenuItem};
use egui::{Align2, Color32, Rect, Sense, TextureId, Ui, Vec2, pos2, vec2};
use lightcraft_workspace_api::{
    edit::SliderSpec,
    presets::{
        AMOUNT_DEFAULT, AMOUNT_MAX, AMOUNT_MIN, Action, Applied, PickerRow, PresetEntry, PresetGroup, PresetPanel, cover_uv as uv, rows_in_view,
        search_groups,
    },
};

use crate::{
    form, icon_button,
    icons::{Icon, paint},
    labels::Labels,
    material::{self, Join},
    panel,
    registry::{self, announce_disclosure},
    slider::{self as slider_row, Context as SliderContext, SliderOut},
    text_button,
    text_field::{Edges, Options as FieldOptions},
    theme::Tokens,
};

/// Every static string painted by the Presets panel and its menus.
pub const KEYS: &[&str] = &[
    "Presets",
    "Create Preset…",
    "More preset options",
    "Show Thumbnails",
    "Import Presets…",
    "Export User Presets…",
    "New Group…",
    "Amount",
    "Search presets",
    "Favorites",
    "No results",
    "Matching presets · {count}",
    "Show All",
    "Click a star to save a preset here",
    "No presets in this group",
    "Preset: {name}",
    "Add to Favorites",
    "Remove from Favorites",
    "Update with Current Settings",
    "Rename…",
    "Move to Group",
    "Delete Preset",
    "Export Group…",
    "Rename Preset Group",
    "Delete Group…",
    "A group holding built-in presets can't be renamed",
    "Cut",
    "Copy",
    "Paste",
    "Select All",
];

/// Host-owned state for one Presets panel pass.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// The Edit workspace's compact presentation.
    pub workspace: bool,
    /// The workspace shelf header folds the panel when clicked.
    pub inline: bool,
    /// Active photo, used to keep the last hover on the same photo.
    pub active: Option<u64>,
    /// The preset last applied to the active photo while its settings are unchanged.
    pub marked: Option<String>,
    /// The last preset applied to the selection and its current amount.
    pub applied: Option<Applied>,
}

/// Engine and renderer callbacks. This surface never owns GPU textures or develop settings.
pub trait Host {
    fn thumbnails(&self) -> bool;
    fn set_thumbnails(&mut self, on: bool);
    fn thumbnail(&mut self, id: &str) -> Option<(TextureId, Vec2)>;
    fn hover(&mut self, ctx: &egui::Context, id: &str, label: &str);
    fn hover_active(&self) -> bool;
}

#[derive(Default)]
pub struct Output {
    pub actions: Vec<Action>,
}

fn measuring(ui: &Ui) -> bool {
    form::measuring(ui)
}

fn builtin_label<'a>(text: &'a Labels, label: &'a str, builtin: bool) -> &'a str {
    if builtin { text.text(label) } else { label }
}

fn announce(resp: &egui::Response, name: impl Into<String>) {
    let name = name.into();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, resp.enabled(), name.clone()));
}

fn announce_selected(resp: &egui::Response, name: impl Into<String>, selected: bool) {
    let name = name.into();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, resp.enabled(), selected, name.clone()));
}

fn paint_star(painter: &egui::Painter, rect: Rect, filled: bool, color: Color32) {
    paint(painter, rect, if filled { Icon::StarFilled } else { Icon::Star }, color);
}

fn rule(ui: &Ui, t: &Tokens, left: f32, right: f32, y: f32) {
    if right - left < 12.0 {
        return;
    }
    let p = ui.painter();
    p.hline(left..=right, y + 1.0, egui::Stroke::new(1.0, t.chrome.lerp_to_gamma(Color32::WHITE, 0.075)));
    p.hline(left..=right, y, egui::Stroke::new(1.0, t.divider.lerp_to_gamma(t.chrome, 0.25)));
}

fn field_options<'a>(text: &'a Labels, workspace: bool, ctx: &egui::Context) -> FieldOptions<'a> {
    let edges = workspace.then(|| {
        let t = Tokens::get(ctx);
        Edges { accent: t.accent, dim: t.text_dim, border: t.button_border, divider: t.divider }
    });
    FieldOptions { menu: ["Cut", "Copy", "Paste", "Select All"].map(|key| text.text(key)), edges }
}

struct GroupRow<'a> {
    favorites: bool,
    group: &'a str,
    label: &'a str,
    open: bool,
    starred: bool,
    text: &'a Labels,
}

fn group_row(ui: &mut Ui, rect: Rect, spec: GroupRow<'_>) -> RowOutput {
    let mut row =
        ListRow::new(spec.label.to_owned()).id_salt(("preset-group-row", spec.favorites, spec.group)).strong(true).depth(0).group(spec.open);
    if spec.starred {
        row = row.trailing_named("★", spec.text.text("Favorites").to_owned());
    }
    row.show_at(ui, rect)
}

struct SdkPresetRow<'a> {
    favorites: bool,
    preset: &'a str,
    label: &'a str,
    selected: bool,
    favorite: bool,
    thumbnails: bool,
    texture: Option<(TextureId, Vec2)>,
    text: &'a Labels,
}

impl SdkPresetRow<'_> {
    fn show_at(self, ui: &mut Ui, rect: Rect) -> egui::Response {
        let mut row = ListRow::new(self.label.to_owned())
            .id_salt(("preset-apply-row", self.favorites, self.preset))
            .selected(self.selected)
            .depth(1)
            .ink(RowInk::Muted);
        if self.favorite {
            row = row.trailing_named("★", self.text.text("Favorites").to_owned());
        }
        if self.thumbnails {
            let texture = self.texture;
            row = row.thumb_aspect(ThumbSize::Medium, ThumbAspect::new(3, 2), move |painter, rect| {
                if let Some((texture, size)) = texture {
                    let uv = uv([rect.width(), rect.height()], [size.x, size.y]);
                    painter.picture(texture, rect, Rect::from_min_max(pos2(uv[0], uv[1]), pos2(uv[2], uv[3])), 2.0);
                }
            });
        }
        row.show_at(ui, rect).response
    }
}

fn context_menu(ui: &mut Ui, response: &egui::Response, label: &str, mut body: impl FnMut(&mut Ui)) {
    if measuring(ui) || registry::carrying(ui.ctx()) {
        return;
    }
    Menu::context(label.to_owned(), response).id_salt(("preset-context-menu", response.id)).show(ui, |ui, _| body(ui));
}

fn take_focused_cancel(ctx: &egui::Context, owns: impl FnOnce(&craft::ui::runtime::focus::StopRec) -> bool) -> bool {
    use craft::ui::runtime::keys::{Intent, intents_of, settle};
    if craft::ui::runtime::measure::active(ctx) {
        return false;
    }
    let Some(rec) = craft::ui::runtime::focus::focused_rec(ctx).filter(|rec| owns(rec)) else { return false };
    let mut intents = intents_of(ctx, Some(rec.stop.id), false);
    let took = intents.take(Intent::Cancel);
    if took {
        settle(ctx, Some(rec.stop.id), &intents);
    }
    took
}

fn opener_menu_escape(ctx: &egui::Context, opener: egui::Id, menu_layer: Option<egui::LayerId>) -> bool {
    if craft::ui::runtime::measure::active(ctx) {
        return false;
    }
    let in_menu = |id: egui::Id| menu_layer.is_some_and(|layer| ctx.read_response(id).is_some_and(|response| response.layer_id == layer));
    take_focused_cancel(ctx, |rec| rec.stop.id == opener || rec.stop.root == opener || in_menu(rec.stop.id))
        || (craft::ui::runtime::focus::focused_rec(ctx).is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape)))
}

fn amount_row(ui: &mut Ui, applied: &Applied, options: &Options, text: &Labels, actions: &mut Vec<Action>) {
    let spec = SliderSpec { id: "presetAmount", label: "Amount", min: AMOUNT_MIN, max: AMOUNT_MAX, default: AMOUNT_DEFAULT, step: 1.0, decimals: 0 };
    let slider = spec.slider(applied.amount, true);
    let out: SliderOut = slider_row::row(
        ui,
        &slider,
        true,
        egui::Id::unique("preset-amount-slider"),
        None,
        SliderContext { workspace: options.workspace, epoch: 0 },
        text,
    );
    if let Some(amount) = out.value.filter(|_| !measuring(ui)) {
        actions.push(Action::SetAmount { id: applied.id.clone(), amount });
    }
    panel::divider(ui);
}

fn more_menu_standard(
    ui: &mut Ui,
    hdr: &mut Ui,
    model: &PresetPanel,
    host: &mut dyn Host,
    text: &Labels,
    measuring: bool,
    actions: &mut Vec<Action>,
) {
    let more = icon_button::show(hdr, "presetMore", Icon::More, vec2(28.0, 28.0), false, true, text.text("More preset options"));
    if measuring || ui.is_sizing_pass() {
        return;
    }
    let pass = ui.ctx().cumulative_pass_nr();
    let open_id = more.response.id.with("preset-options-open");
    let mut open = ui
        .data(|data| data.get_temp::<(u64, bool)>(open_id))
        .filter(|(last, _)| *last == pass || last.saturating_add(1) == pass)
        .is_some_and(|(_, open)| open);
    if more.clicked() {
        open = !open;
    }
    let more_id = more.response.id;
    let layer_id = open_id.with("layer");
    let menu_layer = ui.data(|d| d.get_temp::<egui::LayerId>(layer_id));
    Menu::new(text.text("More preset options").to_owned())
        .id_salt("preset-options-menu")
        .opened_by(&more.response, Trigger::Manual)
        .open(Bind::bound(&mut open))
        .show(ui, |ui, _| {
            let popup_measuring = crate::form::measuring(ui) || ui.is_sizing_pass();
            if !popup_measuring {
                ui.data_mut(|d| d.insert_temp(layer_id, ui.layer_id()));
            }
            let thumbs = MenuItem::new(text.text("Show Thumbnails").to_owned())
                .id_salt("preset-options-thumbnails")
                .check(host.thumbnails())
                .keep_open(true)
                .show(ui);
            if !popup_measuring {
                if registry::on_live_layer(&thumbs.response) {
                    registry::register_response("presetMenu:thumbnails", thumbs.response.rect, &thumbs.response);
                }
                if thumbs.ran {
                    actions.push(Action::ToggleThumbnails);
                }
            }
            Divider::horizontal().show(ui);
            let import = MenuItem::new(text.text("Import Presets…").to_owned()).id_salt("preset-options-import").show(ui);
            if !popup_measuring {
                if registry::on_live_layer(&import.response) {
                    registry::register_response("presetMenu:import", import.response.rect, &import.response);
                }
                if import.ran {
                    actions.push(Action::Import);
                }
            }
            let export =
                MenuItem::new(text.text("Export User Presets…").to_owned()).id_salt("preset-options-export").enabled(model.has_user()).show(ui);
            if !popup_measuring {
                if registry::on_live_layer(&export.response) {
                    registry::register_response("presetMenu:export", export.response.rect, &export.response);
                }
                if export.ran {
                    actions.push(Action::ExportUsers);
                }
            }
            Divider::horizontal().show(ui);
            let new_group = MenuItem::new(text.text("New Group…").to_owned()).id_salt("preset-options-new-group").show(ui);
            if !popup_measuring {
                if registry::on_live_layer(&new_group.response) {
                    registry::register_response("presetMenu:newGroup", new_group.response.rect, &new_group.response);
                }
                if new_group.ran {
                    actions.push(Action::PromptNewGroup);
                }
            }
        });
    if open && opener_menu_escape(ui.ctx(), more_id, menu_layer) {
        open = false;
    }
    ui.data_mut(|data| {
        if open {
            data.insert_temp(open_id, (pass, true));
        } else {
            data.remove::<(u64, bool)>(open_id);
        }
    });
}

fn more_menu_workspace(
    ui: &mut Ui,
    hdr: &mut Ui,
    model: &PresetPanel,
    host: &mut dyn Host,
    text: &Labels,
    measuring: bool,
    actions: &mut Vec<Action>,
) {
    let more = icon_button::show(hdr, "presetMore", Icon::More, vec2(28.0, 28.0), false, true, text.text("More preset options"));
    if measuring || ui.is_sizing_pass() {
        return;
    }
    egui::Popup::menu(&more.response).show(|ui| {
        let mut thumbs = host.thumbnails();
        let r = ui.checkbox(&mut thumbs, text.text("Show Thumbnails").to_owned());
        registry::register(ui, "presetMenu:thumbnails", r.rect);
        if r.changed() && !measuring {
            actions.push(Action::ToggleThumbnails);
        }
        ui.separator();
        if ui.button(text.text("Import Presets…").to_owned()).clicked() && !measuring {
            actions.push(Action::Import);
        }
        if ui.add_enabled(model.has_user(), egui::Button::new(text.text("Export User Presets…").to_owned())).clicked() && !measuring {
            actions.push(Action::ExportUsers);
        }
        ui.separator();
        if ui.button(text.text("New Group…").to_owned()).clicked() && !measuring {
            actions.push(Action::PromptNewGroup);
        }
    });
}

fn preset_row_workspace(
    ui: &mut Ui,
    row: Rect,
    preset: &PresetEntry,
    favorites: bool,
    compact: bool,
    is_last: bool,
    text: &Labels,
) -> (Rect, egui::Response) {
    let t = Tokens::get(ui.ctx());
    let palette = crate::theme::palette(ui, &t);
    let real = !measuring(ui);
    let name = builtin_label(text, &preset.name, preset.builtin);
    let mut r = row;
    if compact {
        r.max.x -= 32.0;
    }
    let resp = ui.interact(r, ui.make_persistent_id(("apply-preset", favorites, &preset.id)), Sense::click());
    announce(&resp, name.to_owned());
    if real {
        registry::register(ui, if favorites { format!("presetFavorite:{}", preset.id) } else { format!("preset:{}", preset.id) }, r);
    }
    if compact {
        material::bank_key(ui, &palette, &resp, Join::at(0, 2), is_last);
        if is_last && real {
            registry::register(ui, "presetApplied", r);
        }
        let icon = if is_last { Icon::Check } else { Icon::Presets };
        paint(
            ui.painter(),
            Rect::from_center_size(r.left_center() + vec2(18.0, 0.0), vec2(16.0, 16.0)),
            icon,
            if is_last { t.accent } else { t.text_dim },
        );
    } else if is_last {
        if real {
            registry::register(ui, "presetApplied", r);
        }
        ui.painter().rect_filled(r, 0.0, t.tool_active);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 0.0, t.hover.gamma_multiply(0.7));
    }
    (r, resp)
}

fn favorite_button(ui: &mut Ui, r: Rect, row: Rect, preset: &PresetEntry, favorites: bool, text: &Labels, actions: &mut Vec<Action>) {
    let t = Tokens::get(ui.ctx());
    let palette = crate::theme::palette(ui, &t);
    let real = !measuring(ui);
    let fav = preset.favorite;
    let name = builtin_label(text, &preset.name, preset.builtin);
    let star = Rect::from_min_max(r.right_top(), row.max);
    let button = ui.interact(star, ui.make_persistent_id(("star-preset", favorites, &preset.id)), Sense::click());
    let action = text.text(if fav { "Remove from Favorites" } else { "Add to Favorites" });
    announce_selected(&button, format!("{action} · {name}"), fav);
    if real {
        registry::register_response(format!("presetStar:{favorites}:{}", preset.id), star, &button);
    }
    let center = material::bank_key(ui, &palette, &button, Join::at(1, 2), fav);
    paint_star(ui.painter(), Rect::from_center_size(center, vec2(17.0, 17.0)), fav, if fav { t.accent } else { t.text_label });
    if button.on_hover_text(action).clicked() && real {
        actions.push(Action::Favorite { id: preset.id.clone(), favorite: !fav });
    }
}

fn preset_context_menu(ui: &mut Ui, resp: &egui::Response, preset: &PresetEntry, groups: &[PresetGroup], text: &Labels, actions: &mut Vec<Action>) {
    let pid = preset.id.clone();
    let name = builtin_label(text, &preset.name, preset.builtin).to_owned();
    let fav = preset.favorite;
    let builtin = preset.builtin;
    let group = preset.group.clone();
    context_menu(ui, resp, &name, |ui| {
        if MenuItem::new(text.text(if fav { "Remove from Favorites" } else { "Add to Favorites" }).to_owned()).show(ui).ran {
            actions.push(Action::Favorite { id: pid.clone(), favorite: !fav });
        }
        if builtin {
            return;
        }
        Divider::horizontal().show(ui);
        if MenuItem::new(text.text("Update with Current Settings").to_owned()).show(ui).ran {
            actions.push(Action::Update { id: pid.clone(), name: name.clone() });
        }
        if MenuItem::new(text.text("Rename…").to_owned()).show(ui).ran {
            actions.push(Action::PromptRename { id: pid.clone(), name: name.clone() });
        }
        Menu::submenu_row(ui, text.text("Move to Group").to_owned(), |ui, _| {
            for target in groups.iter().filter(|g| g.user && g.name != group).map(|g| &g.name) {
                if MenuItem::new(target.clone()).show(ui).ran {
                    actions.push(Action::Move { id: pid.clone(), group: target.clone() });
                }
            }
            if MenuItem::new(text.text("New Group…").to_owned()).show(ui).ran {
                actions.push(Action::PromptMoveNewGroup { id: pid.clone() });
            }
        });
        Divider::horizontal().show(ui);
        if MenuItem::new(text.text("Delete Preset").to_owned()).show(ui).ran {
            actions.push(Action::Delete { id: pid.clone() });
        }
    });
}

fn group_menu(ui: &mut Ui, group: &PresetGroup, model: &PresetPanel, text: &Labels, measuring: bool, actions: &mut Vec<Action>) {
    let item = |ui: &mut Ui, id: &str, label: &str, enabled: bool| {
        let row = MenuItem::new(label.to_owned()).id_salt(("preset-group-menu", id)).enabled(enabled).show(ui);
        if !measuring && registry::on_live_layer(&row.response) {
            registry::register_response(format!("presetGroupMenu:{id}"), row.response.rect, &row.response);
        }
        !measuring && row.ran
    };
    let empty = group.items.is_empty();
    if item(ui, "export", text.text("Export Group…"), !empty) {
        actions.push(Action::ExportGroup { group: group.name.clone() });
    }
    let favorite_label = text.text(if group.pinned { "Remove from Favorites" } else { "Add to Favorites" });
    if item(ui, "favorite", favorite_label, true) {
        actions.push(Action::FavoriteGroup { group: group.name.clone(), favorite: !group.pinned });
    }
    if group.builtin {
        return;
    }
    Divider::horizontal().show(ui);
    if item(ui, "rename", text.text("Rename…"), true) {
        actions.push(Action::PromptRenameGroup { group: group.name.clone() });
    }
    if item(ui, "delete", text.text("Delete Group…"), true) {
        let ids = if empty { Vec::new() } else { group.items.iter().filter_map(|&i| model.entry(i).map(|p| p.id.clone())).collect() };
        actions.push(Action::DeleteGroup { group: group.name.clone(), ids, library: model.library });
    }
}

fn standard_panel(ui: &mut Ui, model: &PresetPanel, options: &Options, host: &mut dyn Host, text: &Labels, measuring: bool, output: &mut Output) {
    let t = Tokens::get(ui.ctx());
    egui::Frame::NONE.fill(t.chrome).stroke(egui::Stroke::new(1.0, t.divider)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
        ui.painter().text(pos2(hr.left() + 24.0, hr.center().y + 2.0), Align2::LEFT_CENTER, text.text("Presets"), t.semibold(15.0), t.text);
        let mut hdr = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_max(pos2(hr.right() - 80.0, hr.top()), hr.right_bottom()))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        let create =
            icon_button::show(&mut hdr, "presetCreate", Icon::Plus, vec2(28.0, 28.0), false, options.active.is_some(), text.text("Create Preset…"));
        if create.clicked() && !measuring {
            output.actions.push(Action::OpenCreate);
        }
        more_menu_standard(ui, &mut hdr, model, host, text, measuring, &mut output.actions);
        panel::divider(ui);
        if let Some(applied) = &options.applied {
            amount_row(ui, applied, options, text, &mut output.actions);
        }
        let thumbs = host.thumbnails() && options.active.is_some();
        let row_h = if thumbs { 54.0 } else { 26.0 };
        let scroll = egui::ScrollArea::vertical().id_salt("presets-scroll").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let visible = ui.clip_rect().expand(row_h);
            for grp in model.groups.iter() {
                let (g, favorites) = (grp.name.clone(), grp.favorites);
                let open_id = egui::Id::unique(("preset-group", favorites, &g));
                let open: bool = ui.data(|d| d.get_temp(open_id)).unwrap_or(true);
                let (_, r) = ui.allocate_space(vec2(ui.available_width(), 32.0));
                let label = builtin_label(text, &g, grp.builtin);
                let shown = group_row(ui, r, GroupRow { favorites, group: &g, label, open, starred: grp.pinned, text });
                let resp = shown.response;
                if !measuring {
                    registry::register_response(if favorites { "presetFavorites".to_string() } else { format!("presetGroup:{g}") }, r, &resp);
                    if let Some(change) = shown.open {
                        ui.data_mut(|d| d.insert_temp(open_id, change.open));
                    } else if craft::ui::contract::clicked(&resp) {
                        ui.data_mut(|d| d.insert_temp(open_id, !open));
                    }
                    if !favorites {
                        context_menu(ui, &resp, &g, |ui| group_menu(ui, grp, model, text, measuring, &mut output.actions));
                    }
                }
                if !open {
                    continue;
                }
                if grp.items.is_empty() {
                    let (r, note) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                    let note_text = text.text("No presets in this group");
                    if !measuring {
                        note.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, note_text));
                    }
                    ui.painter().text(pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, note_text, t.font(13.0), t.text_dim);
                    continue;
                }
                let (first, end) = rows_in_view(ui.cursor().top(), row_h, grp.items.len(), visible.top(), visible.bottom());
                if first > 0 {
                    ui.allocate_space(vec2(ui.available_width(), first as f32 * row_h));
                }
                for &i in grp.items.get(first..end).unwrap_or_default() {
                    let Some(pr) = model.entry(i) else { continue };
                    let name = builtin_label(text, &pr.name, pr.builtin).to_owned();
                    let (_, r) = ui.allocate_space(vec2(ui.available_width(), row_h));
                    let is_last = options.marked.as_deref() == Some(pr.id.as_str());
                    let texture = if thumbs && !measuring { host.thumbnail(&pr.id) } else { None };
                    let resp = SdkPresetRow {
                        favorites,
                        preset: &pr.id,
                        label: &name,
                        selected: is_last,
                        favorite: pr.favorite,
                        thumbnails: thumbs,
                        texture,
                        text,
                    }
                    .show_at(ui, r);
                    if !measuring {
                        registry::register_response(
                            if favorites { format!("presetFavorite:{}", pr.id) } else { format!("preset:{}", pr.id) },
                            r,
                            &resp,
                        );
                        if is_last {
                            registry::register_response("presetApplied", r, &resp);
                        }
                    }
                    let label = text.format("Preset: {name}", &[("name", name.clone())]);
                    if !measuring && resp.hovered() {
                        host.hover(ui.ctx(), &pr.id, &label);
                        if let Some(active) = options.active {
                            ui.data_mut(|d| d.insert_temp(egui::Id::unique("last-preset-hover"), (model.library, active, pr.id.clone(), label)));
                        }
                    }
                    let carrying = registry::carrying(ui.ctx());
                    if !measuring && !carrying && craft::ui::contract::clicked(&resp) {
                        output.actions.push(Action::Apply { id: pr.id.clone(), name });
                        ui.data_mut(|d| d.remove::<(u64, u64, String, String)>(egui::Id::unique("last-preset-hover")));
                    }
                    if !measuring {
                        preset_context_menu(ui, &resp, pr, &model.groups, text, &mut output.actions);
                    }
                }
                if end < grp.items.len() {
                    ui.allocate_space(vec2(ui.available_width(), (grp.items.len() - end) as f32 * row_h));
                }
            }
            ui.add_space(30.0);
        });
        restore_hover(ui, &scroll.inner_rect, model, options, host);
    });
}

fn workspace_panel(ui: &mut Ui, model: &PresetPanel, options: &Options, host: &mut dyn Host, text: &Labels, measuring: bool, output: &mut Output) {
    let t = Tokens::get(ui.ctx());
    egui::Frame::NONE.fill(t.chrome).stroke(egui::Stroke::new(1.0, t.divider)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let compact = options.workspace;
        let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), if compact { 32.0 } else { 46.0 }), Sense::hover());
        if compact && options.inline {
            let mut button = hr;
            button.max.x -= 78.0;
            let fold = ui.interact(button, ui.make_persistent_id("presets-fold"), Sense::click());
            announce_disclosure(&fold, true, true, text.text("Presets"));
            if !measuring {
                registry::register_response("section:shelf-presets", button, &fold);
            }
            let palette = crate::theme::palette(ui, &t);
            material::key_edges(ui, &palette, &fold, false);
            paint(ui.painter(), Rect::from_center_size(button.left_center() + vec2(18.0, 0.0), vec2(16.0, 16.0)), Icon::ChevronDown, t.text_dim);
            if fold.clicked() && !measuring {
                output.actions.push(Action::TogglePanel);
            }
        }
        let title = ui.painter().text(
            pos2(hr.left() + if compact && options.inline { 31.0 } else { 24.0 }, hr.center().y + if compact { 0.0 } else { 2.0 }),
            Align2::LEFT_CENTER,
            text.text("Presets"),
            t.semibold(if compact { 12.5 } else { 15.0 }),
            if compact { t.text_dim } else { t.text },
        );
        if compact {
            rule(ui, &t, title.right() + 7.0, hr.right() - 73.0, hr.center().y);
        }
        let mut hdr = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_max(pos2(hr.right() - 80.0, hr.top()), hr.right_bottom()))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        let create =
            icon_button::show(&mut hdr, "presetCreate", Icon::Plus, vec2(28.0, 28.0), false, options.active.is_some(), text.text("Create Preset…"));
        if create.clicked() && !measuring {
            output.actions.push(Action::OpenCreate);
        }
        more_menu_workspace(ui, &mut hdr, model, host, text, measuring, &mut output.actions);
        panel::divider(ui);
        if let Some(applied) = &options.applied {
            amount_row(ui, applied, options, text, &mut output.actions);
        }
        let thumbs = host.thumbnails() && options.active.is_some();
        let row_h = if thumbs {
            54.0
        } else if compact {
            32.0
        } else {
            26.0
        };
        let mut groups = model.groups.to_vec();
        let mut filtered = (false, false);
        if compact {
            let key = egui::Id::unique("shelf-preset-query");
            let mut query = ui.data(|data| data.get_temp::<String>(key)).unwrap_or_default();
            let filter = egui::Id::unique("shelf-starred-only");
            let mut starred = ui.data(|d| d.get_temp::<bool>(filter)).unwrap_or(false);
            let menu = field_options(text, true, ui.ctx());
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(9, 6)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let width = (ui.available_width() - 35.0).max(32.0);
                    crate::text_field::TextField::singleline("field:filterPresets", &mut query)
                        .hint(text.text("Search presets").to_owned())
                        .width(width)
                        .show(ui, menu);
                    let (r, resp) = ui.allocate_exact_size(vec2(30.0, 25.0), Sense::click());
                    announce_selected(&resp, text.text("Favorites"), starred);
                    if !measuring {
                        registry::register_response("presets:starred", r, &resp);
                    }
                    let palette = crate::theme::palette(ui, &t);
                    let center = material::bank_key(ui, &palette, &resp, Join::at(0, 1), starred);
                    paint_star(
                        ui.painter(),
                        Rect::from_center_size(center, vec2(16.0, 16.0)),
                        starred,
                        if starred { t.accent } else { t.text_label },
                    );
                    if resp.on_hover_text(text.text("Favorites")).clicked() && !measuring {
                        starred = !starred;
                        ui.data_mut(|d| d.insert_temp(filter, starred));
                    }
                });
            });
            let needle = query.trim().to_lowercase();
            filtered = (starred, !needle.is_empty());
            if starred || !needle.is_empty() {
                groups = search_groups(&groups, &model.entries, &needle, starred, |name, builtin| builtin_label(text, name, builtin).to_owned());
                let total: usize = groups.iter().map(|g| g.items.len()).sum();
                let summary = if total == 0 {
                    text.text("No results").to_owned()
                } else {
                    text.format("Matching presets · {count}", &[("count", total.to_string())])
                };
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(9, 3)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let show_all = text.text("Show All");
                        let w = (ui.available_width() - text_button::size(ui, show_all) - 10.0).max(1.0);
                        let line = ui.add_sized(
                            vec2(w, 24.0),
                            egui::Label::new(egui::RichText::new(&summary).font(t.font(11.5)).color(t.text_dim)).truncate(),
                        );
                        ui.ctx().accesskit_node_builder(line.id, |n| n.set_live(egui::accesskit::Live::Polite));
                        if text_button::show(ui, "presetShowAll", show_all, false).clicked() && !measuring {
                            query.clear();
                            ui.data_mut(|d| d.insert_temp(filter, false));
                            crate::text_field::focus_id(ui.ctx(), crate::text_field::id("field:filterPresets"));
                        }
                    });
                });
                if starred && needle.is_empty() && total == 0 {
                    ui.label(egui::RichText::new(text.text("Click a star to save a preset here")).color(t.text_dim));
                }
            }
            if !measuring {
                ui.data_mut(|data| data.insert_temp(key, query));
            }
        }
        let scroll = egui::ScrollArea::vertical().id_salt(("presets-scroll", filtered)).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let visible = ui.clip_rect().expand(row_h);
            for grp in groups.iter() {
                let (g, favorites) = (grp.name.clone(), grp.favorites);
                let open_id = egui::Id::unique(("preset-group", filtered, favorites, &g));
                let open: bool = ui.data(|d| d.get_temp(open_id)).unwrap_or(true);
                let label = builtin_label(text, &g, grp.builtin);
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                announce_disclosure(&resp, true, open, label);
                if !measuring {
                    registry::register(ui, if favorites { "presetFavorites".to_string() } else { format!("presetGroup:{g}") }, r);
                }
                paint(
                    ui.painter(),
                    Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), vec2(16.0, 16.0)),
                    if open { Icon::ChevronDown } else { Icon::ChevronRight },
                    t.text_label,
                );
                if grp.pinned {
                    paint_star(ui.painter(), Rect::from_center_size(pos2(r.right() - 18.0, r.center().y), vec2(16.0, 16.0)), true, t.star);
                }
                let title_w = r.width() - if grp.pinned { 64.0 } else { 46.0 };
                let galley = crate::one_line(ui.painter(), label, t.semibold(13.0), t.text_label, title_w.max(1.0));
                if galley.elided {
                    resp.clone().on_hover_text(label);
                }
                ui.painter().galley(pos2(r.left() + 36.0, r.center().y - galley.size().y / 2.0), galley, t.text_label);
                if resp.clicked() && !measuring {
                    ui.data_mut(|d| d.insert_temp(open_id, !open));
                }
                if !favorites {
                    context_menu(ui, &resp, &g, |ui| group_menu(ui, grp, model, text, measuring, &mut output.actions));
                }
                if !open {
                    continue;
                }
                let (first, end) = rows_in_view(ui.cursor().top(), row_h, grp.items.len(), visible.top(), visible.bottom());
                if first > 0 {
                    ui.allocate_space(vec2(ui.available_width(), first as f32 * row_h));
                }
                for &i in grp.items.get(first..end).unwrap_or_default() {
                    let Some(pr) = model.entry(i) else { continue };
                    let name = builtin_label(text, &pr.name, pr.builtin).to_owned();
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
                    let is_last = options.marked.as_deref() == Some(pr.id.as_str());
                    let (r, resp) = preset_row_workspace(ui, row, pr, favorites, compact, is_last, text);
                    let texture = if thumbs && !measuring { host.thumbnail(&pr.id) } else { None };
                    let mut text_x = r.left() + if compact { 34.0 } else { 40.0 };
                    if thumbs && let Some((texture, size)) = texture {
                        let tr = Rect::from_min_size(pos2(r.left() + 36.0, r.top() + 5.0), vec2(66.0, row_h - 10.0));
                        ui.painter().rect_filled(tr, 2.0, t.canvas);
                        let uv = uv([tr.width(), tr.height()], [size.x, size.y]);
                        ui.painter().image(texture, tr, Rect::from_min_max(pos2(uv[0], uv[1]), pos2(uv[2], uv[3])), Color32::WHITE);
                        text_x = tr.right() + 10.0;
                    }
                    let galley = crate::one_line(
                        ui.painter(),
                        &name,
                        t.font(13.0),
                        t.text_label,
                        (r.right() - text_x - if compact { 7.0 } else { 32.0 }).max(1.0),
                    );
                    if galley.elided {
                        resp.clone().on_hover_text(&name);
                    }
                    ui.painter().galley(pos2(text_x, r.center().y - galley.size().y / 2.0), galley, t.text_label);
                    if compact {
                        favorite_button(ui, r, row, pr, favorites, text, &mut output.actions);
                    } else if pr.favorite {
                        paint_star(ui.painter(), Rect::from_center_size(pos2(r.right() - 20.0, r.center().y), vec2(16.0, 16.0)), true, t.star);
                    }
                    let label = text.format("Preset: {name}", &[("name", name.clone())]);
                    if !measuring && resp.hovered() {
                        host.hover(ui.ctx(), &pr.id, &label);
                        if let Some(active) = options.active {
                            ui.data_mut(|d| d.insert_temp(egui::Id::unique("last-preset-hover"), (model.library, active, pr.id.clone(), label)));
                        }
                    }
                    if resp.clicked() && !measuring {
                        output.actions.push(Action::Apply { id: pr.id.clone(), name });
                        ui.data_mut(|d| d.remove::<(u64, u64, String, String)>(egui::Id::unique("last-preset-hover")));
                    }
                    if !measuring {
                        preset_context_menu(ui, &resp, pr, &model.groups, text, &mut output.actions);
                    }
                }
                if end < grp.items.len() {
                    ui.allocate_space(vec2(ui.available_width(), (grp.items.len() - end) as f32 * row_h));
                }
            }
            ui.add_space(30.0);
        });
        restore_hover(ui, &scroll.inner_rect, model, options, host);
    });
}

fn restore_hover(ui: &Ui, scroll_rect: &Rect, model: &PresetPanel, options: &Options, host: &mut dyn Host) {
    if measuring(ui) {
        return;
    }
    let id = egui::Id::unique("last-preset-hover");
    let pointer_in_scroll = ui.ctx().input(|i| i.pointer.hover_pos()).is_some_and(|pos| scroll_rect.contains(pos));
    if pointer_in_scroll {
        if !host.hover_active()
            && let Some(active) = options.active
            && let Some((library, saved_active, saved_id, saved_label)) = ui.data(|d| d.get_temp::<(u64, u64, String, String)>(id))
            && library == model.library
            && saved_active == active
            && model.find(&saved_id).is_some()
        {
            host.hover(ui.ctx(), &saved_id, &saved_label);
        }
    } else {
        ui.data_mut(|d| d.remove::<(u64, u64, String, String)>(id));
    }
}

/// Draw the Presets panel for `model` and return its typed actions.
pub fn show(ui: &mut Ui, model: &PresetPanel, options: &Options, host: &mut dyn Host, text: &Labels) -> Output {
    let measuring = measuring(ui);
    let mut output = Output::default();
    if options.workspace {
        workspace_panel(ui, model, options, host, text, measuring, &mut output);
    } else {
        standard_panel(ui, model, options, host, text, measuring, &mut output);
    }
    output
}

/// The Presets picker rows in list order with group headers, virtualized in the scroll viewport.
pub fn picker_rows(ui: &mut Ui, salt: &str, generation: u64, entries: &[PresetEntry], selected: Option<&str>, text: &Labels) -> Option<String> {
    let id = egui::Id::unique("preset-picker-rows");
    let rows = match ui.ctx().data(|d| d.get_temp::<(u64, std::sync::Arc<Vec<PickerRow>>)>(id)) {
        Some((known, rows)) if known == generation => rows,
        _ => {
            let rows = std::sync::Arc::new(lightcraft_workspace_api::presets::picker_rows(entries));
            ui.ctx().data_mut(|d| d.insert_temp(id, (generation, rows.clone())));
            rows
        }
    };
    let row_h = ui.spacing().interact_size.y;
    let mut out = None;
    egui::ScrollArea::vertical().id_salt(("preset-picker", salt)).max_height(300.0).auto_shrink([false, true]).show_rows(
        ui,
        row_h,
        rows.len(),
        |ui, range| {
            for row in rows.get(range).unwrap_or_default() {
                let size = vec2(ui.available_width(), row_h);
                match row {
                    PickerRow::Header { group, builtin } => {
                        let label = builtin_label(text, group, *builtin);
                        ui.add_sized(size, egui::Label::new(egui::RichText::new(label).size(10.5).weak()));
                    }
                    PickerRow::Preset(i) => {
                        let Some(p) = entries.get(*i) else { continue };
                        let label = builtin_label(text, &p.name, p.builtin);
                        if ui.add_sized(size, egui::Button::selectable(selected == Some(p.id.as_str()), label)).clicked() {
                            out = Some(p.id.clone());
                        }
                    }
                }
            }
        },
    );
    out
}
