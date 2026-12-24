//! Mask creation tiles, Craftone choices, Describe, AI status and model-download progress.
use std::time::Duration;

use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _};
use egui::{Align, Align2, Layout, Rect, RichText, Sense, Ui, pos2, vec2};
use lightcraft_workspace_api::masking::{
    Combine, CreateAction, CreateKind, CreationModel, DescribeDraft, DownloadStatus, GradientKind, GradientPlacement, MaskOp, Surface,
};

use super::Emitted;
use crate::{
    form::measuring,
    icons::{Icon, paint},
    labels::Labels,
    mask_hit::{Fill, Hit},
    material::{self, Join},
    one_line, panel, progress,
    registry::register_response,
    text_button::{self, Face},
    text_field::{self, Ending, TextField},
    theme::Tokens,
};

pub const TILE: f32 = 52.0;
pub const TILE_GAP: f32 = 6.0;
/// Room left and right of a tile's label.
pub const TILE_PAD: f32 = 3.0;

/// Columns, tile width and label size of the Create New Mask grid in `width`, `label(size)` being
/// the widest label at a font size: four tiles of up to 52 pt (at least 48), else three, else two —
/// the first that fits the labels at 10.5 pt, or at 9.5 pt before a column is dropped. A tile grows
/// past 52 pt for a long (translated) label. In a panel too narrow even for that, two tiles whose
/// labels are cut short.
pub fn tile_layout(width: f32, label: impl Fn(f32) -> f32) -> (usize, f32, f32) {
    let room = |n: usize| ((width - (n as f32 - 1.0) * TILE_GAP) / n as f32).floor();
    for n in [4, 3, 2] {
        let w = room(n);
        if n == 4 && w < 48.0 {
            continue;
        }
        for size in [10.5, 9.5] {
            let need = (label(size) + 2.0 * TILE_PAD).ceil();
            if need <= w {
                return (n, w.min(TILE.max(need)), size);
            }
        }
    }
    (2, room(2).max(24.0), 9.5)
}

/// Whether the segmenter has work (loading, analyzing, a request, a detail pass running or waiting
/// to start): nothing new starts then.
pub fn segmenter_working(analyzing: bool, busy: bool, detail_busy: bool, detail_due: bool) -> bool {
    analyzing || busy || detail_busy || detail_due
}

/// Enter in the Describe field is the Select button: it starts nothing while the segmenter works.
pub fn enter_submits(working: bool, lost_focus: bool, enter_pressed: bool) -> bool {
    !working && lost_focus && enter_pressed
}

/// The SAM model's download, `width` wide. The label is a percentage once the size is known and
/// just the model's name before, so the bar keeps its height and its accessible name.
pub fn sam_download_bar(ui: &mut Ui, done: u64, total: u64, width: f32) -> egui::Response {
    let fraction = progress::fraction_of(done, total);
    let label = match fraction {
        Some(f) => format!("SAM 3: {} %", progress::percent(f)),
        None => "SAM 3".to_string(),
    };
    progress::Progress::new(fraction).label(label).width(width).widget("maskSamProgress").show(ui)
}

fn icon(kind: CreateKind) -> Icon {
    match kind {
        CreateKind::Object => Icon::Target,
        CreateKind::Prompt => Icon::Chat,
        CreateKind::Subject => Icon::Subject,
        CreateKind::Sky => Icon::Sky,
        CreateKind::Background => Icon::Invert,
        CreateKind::Brush => Icon::Brush,
        CreateKind::Linear => Icon::Linear,
        CreateKind::Radial => Icon::Radial,
        CreateKind::LuminanceRange => Icon::Sliders,
        CreateKind::ColorRange => Icon::Picker,
        CreateKind::Highlights => Icon::Sun,
        CreateKind::People => Icon::Subject,
        CreateKind::FindPeople => Icon::Target,
    }
}

fn announce(resp: &egui::Response, name: impl Into<String>) {
    let name = name.into();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, resp.enabled(), name.clone()));
}

fn heading(ui: &mut Ui, title: &str) {
    let t = Tokens::get(ui.ctx());
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 24.0, r.center().y + 2.0), Align2::LEFT_CENTER, title, t.semibold(15.0), t.text);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title));
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_role(egui::accesskit::Role::Heading);
        node.set_level(2);
        node.clear_value();
        node.set_label(title);
    });
}

/// The Describe field: type what to select ("sky", "the red car") and press Return.
pub fn describe_field(ui: &mut Ui, model: &CreationModel, draft: &mut Option<DescribeDraft>, new_mask: bool, text: &Labels) -> Emitted<CreateAction> {
    let mut emitted = Emitted::default();
    let live = !measuring(ui);
    let Some(entry) = draft.as_mut() else { return emitted };
    if (entry.op == Combine::New) != new_mask {
        return emitted;
    }
    let op = entry.op;
    ui.add_space(8.0);
    let prompt = match op {
        Combine::Subtract => "Describe what to leave out",
        Combine::Intersect => "Describe what to keep",
        Combine::New | Combine::Add => "Describe what to select",
    };
    ui.label(text.text(prompt));
    let mut submit = false;
    let mut cancelled = false;
    let working = model.status.working();
    let mut fallback: String;
    let buffer: &mut String = if live {
        &mut entry.text
    } else {
        fallback = entry.text.clone();
        &mut fallback
    };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 24.0), Layout::right_to_left(Align::Center), |ui| {
        let go = Button::new(text.text("Select").to_owned())
            .id(egui::Id::unique("button:maskDescribeGo"))
            .size(craft::theme::ControlSize::Sm)
            .loading(working)
            .show(ui);
        if live {
            register_response("button:maskDescribeGo", go.response.rect, &go.response);
            if ui.is_enabled() && go.clicked() {
                submit = true;
            }
        }
        let r = TextField::singleline("maskDescribe", buffer)
            .hint(text.text("e.g. sky · the red car · car, road"))
            .width(ui.available_width())
            .show(ui, text_field::Options::default());
        if live && !r.editing && r.ending.is_none() && buffer.is_empty() {
            text_field::focus_id(ui.ctx(), r.response.id);
        }
        if live && enter_submits(working, r.ending.is_some(), r.ending == Some(Ending::Return)) {
            submit = true;
        }
        cancelled = r.cancelled();
    });
    if !live {
        return emitted;
    }
    if cancelled || super::take_overlay_escape(ui.ctx()) {
        *draft = None;
        return emitted;
    }
    if submit && !entry.text.trim().is_empty() {
        emitted.actions.push(CreateAction::SubmitDescribe { photo: model.photo, op, text: entry.text.clone() });
    }
    emitted
}

/// The AI working line and closed-dialog model download bar.
pub fn ai_status(ui: &mut Ui, model: &CreationModel, text: &Labels) -> Emitted<CreateAction> {
    let mut emitted = Emitted::default();
    let t = Tokens::get(ui.ctx());
    if let Some(status) = model.status.message() {
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            progress::spinner(ui, 14.0);
            ui.add(egui::Label::new(RichText::new(text.text(status)).color(t.text_dim)).wrap());
        });
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }
    if let Some(DownloadStatus { done, total }) = model.download {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let details = ui.spacing().interact_size.x + 30.0;
            sam_download_bar(ui, done, total, (ui.available_width() - details).max(96.0));
            let button = text_button::show_face(ui, "maskSamDetails", text.text("Details"), false, Face::Quiet);
            if !measuring(ui) && ui.is_enabled() && button.clicked() {
                emitted.actions.push(CreateAction::OpenSamDownload { photo: model.photo });
            }
        });
    }
    emitted
}

/// Describe, host extras (people, highlights), AI status and model download, in that order.
pub fn creation_status(
    ui: &mut Ui,
    model: &CreationModel,
    draft: &mut Option<DescribeDraft>,
    text: &Labels,
    extra: &mut dyn FnMut(&mut Ui, &mut Emitted<CreateAction>),
) -> Emitted<CreateAction> {
    let mut emitted = describe_field(ui, model, draft, true, text);
    extra(ui, &mut emitted);
    let status = ai_status(ui, model, text);
    emitted.actions.extend(status.actions);
    emitted
}

fn classic_action(kind: CreateKind, by_key: bool, photo: lightcraft_workspace_api::PhotoRef, clear_gradient: bool) -> Vec<CreateAction> {
    let mut actions = Vec::new();
    if clear_gradient {
        actions.push(CreateAction::ClearPickedGradient { photo });
    }
    let action = match kind {
        CreateKind::Object => CreateAction::BeginObject { photo, op: Combine::New },
        CreateKind::Prompt => CreateAction::BeginDescribe { photo, op: Combine::New },
        CreateKind::Brush => CreateAction::StartBrush { photo, new_mask: true, op: None, surface: Surface::Classic },
        CreateKind::Linear | CreateKind::Radial => {
            let gradient = if kind == CreateKind::Linear { GradientKind::Linear } else { GradientKind::Radial };
            CreateAction::StartGradient {
                photo,
                kind: gradient,
                op: None,
                placement: if by_key { GradientPlacement::Place } else { GradientPlacement::Draw },
            }
        }
        other => CreateAction::AddMask { photo, kind: other, surface: Surface::Classic },
    };
    actions.push(action);
    actions
}

/// Classic Create New Mask header, tile grid, Select Highlights and creation status.
pub fn classic_creation(
    ui: &mut Ui,
    panel_rect: Rect,
    model: &CreationModel,
    text: &Labels,
    selected_gradient: bool,
    draft: &mut Option<DescribeDraft>,
    extra: &mut dyn FnMut(&mut Ui, &mut Emitted<CreateAction>),
) -> Emitted<CreateAction> {
    let t = Tokens::get(ui.ctx());
    let live = !measuring(ui);
    let mut emitted = Emitted::default();
    heading(ui, text.text("Create New Mask"));
    let gutter = craft::ui::runtime::env::Env::of(ui).tokens.space.inset.page_margin;
    let left = (panel_rect.left() + gutter - ui.max_rect().left()).round().max(0.0) as i8;
    let right = (ui.max_rect().right() - panel_rect.right() + gutter).round().max(0.0) as i8;
    let margin = egui::Margin { left, right, top: 0, bottom: 10 };
    egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
        let tiles: Vec<CreateKind> = CreateKind::CLASSIC_TILES
            .into_iter()
            .filter(|kind| model.segmenter_available || !matches!(kind, CreateKind::Object | CreateKind::Prompt))
            .collect();
        let widest = |size: f32| {
            let font = t.font(size);
            tiles
                .iter()
                .map(|kind| ui.painter().layout_no_wrap(text.text(kind.tile_label()).to_owned(), font.clone(), t.text_dim).size().x)
                .fold(0.0, f32::max)
        };
        let (cols, tile, size) = tile_layout(ui.available_width(), widest);
        let grid_width = cols as f32 * tile + (cols - 1) as f32 * TILE_GAP;
        let inset = ((ui.available_width() - grid_width) * 0.5).max(0.0);
        let area = ui.available_rect_before_wrap().shrink2(vec2(inset, 0.0));
        let mut grid = ui.new_child(egui::UiBuilder::new().max_rect(area));
        let tile_grid = egui::Grid::new("mask-tiles").spacing(vec2(TILE_GAP, TILE_GAP)).show(&mut grid, |ui| {
            for (i, kind) in tiles.iter().enumerate() {
                let (_, r) = ui.allocate_space(vec2(tile, 52.0));
                let label = text.text(kind.tile_label());
                let resp = Hit::new(&format!("maskNew:{}", kind.key()), label).fill(Fill::new(t.inset, t.hover, 4.0)).show_at(ui, r);
                paint(ui.painter(), Rect::from_center_size(r.center() - vec2(0.0, 7.0), vec2(20.0, 20.0)), icon(*kind), t.text_label);
                let g = one_line(ui.painter(), label, t.font(size), t.text_dim, tile - 2.0 * TILE_PAD);
                let elided = g.elided;
                let at = pos2(r.center().x, r.bottom() - 9.0) - g.size() / 2.0;
                if live {
                    crate::form::register(ui, format!("maskNewLabel:{}", kind.key()), Rect::from_min_size(at, g.size()));
                }
                ui.painter().galley(at, g, t.text_dim);
                let resp = if elided { resp.on_hover_text(label) } else { resp };
                if live && resp.clicked() {
                    emitted.actions.extend(classic_action(*kind, resp.by_key(), model.photo, selected_gradient));
                }
                if i % cols == cols - 1 {
                    ui.end_row();
                }
            }
        });
        ui.advance_cursor_after_rect(tile_grid.response.rect);
        ui.vertical_centered(|ui| {
            let highlights = text_button::show(ui, "selectHighlights", text.text("Select Highlights"), false);
            if live {
                register_response("maskNew:highlights", highlights.response.rect, &highlights.response);
                if highlights.clicked() {
                    emitted.actions.push(CreateAction::BeginHighlights { photo: model.photo, op: Combine::New });
                }
            }
        });
        let status = creation_status(ui, model, draft, text, extra);
        emitted.actions.extend(status.actions);
    });
    emitted
}

fn workbench_create_action(photo: lightcraft_workspace_api::PhotoRef, kind: CreateKind) -> CreateAction {
    match kind {
        CreateKind::Highlights => CreateAction::BeginHighlights { photo, op: Combine::New },
        CreateKind::FindPeople => CreateAction::FindPeople { photo },
        CreateKind::Object => CreateAction::BeginObject { photo, op: Combine::New },
        CreateKind::Prompt => CreateAction::BeginDescribe { photo, op: Combine::New },
        CreateKind::Brush => CreateAction::StartBrush { photo, new_mask: true, op: None, surface: Surface::Workspace },
        other => CreateAction::AddMask { photo, kind: other, surface: Surface::Workspace },
    }
}

fn workspace_component_action(photo: lightcraft_workspace_api::PhotoRef, op: MaskOp, kind: CreateKind) -> CreateAction {
    match kind {
        CreateKind::Highlights => CreateAction::BeginHighlights { photo, op: Combine::from(op) },
        CreateKind::Object => CreateAction::BeginObject { photo, op: Combine::from(op) },
        CreateKind::Prompt => CreateAction::BeginDescribe { photo, op: Combine::from(op) },
        CreateKind::Brush => CreateAction::StartBrush { photo, new_mask: false, op: Some(op), surface: Surface::Workspace },
        other => CreateAction::AddComponent { photo, op, kind: other, part: None, surface: Surface::Workspace },
    }
}

/// The choices of a Craftone creation or component menu. Returns the picked kind in a real pass.
fn choices(ui: &mut Ui, prefix: &str, height: f32, restore_highlights: bool, text: &Labels) -> Option<CreateKind> {
    const CHOICES: [CreateKind; 13] = [
        CreateKind::Object,
        CreateKind::Prompt,
        CreateKind::Subject,
        CreateKind::Sky,
        CreateKind::Background,
        CreateKind::Brush,
        CreateKind::Linear,
        CreateKind::Radial,
        CreateKind::LuminanceRange,
        CreateKind::ColorRange,
        CreateKind::Highlights,
        CreateKind::People,
        CreateKind::FindPeople,
    ];
    const TWO_COLUMN: [usize; 13] = [5, 2, 6, 3, 7, 4, 8, 0, 9, 1, 10, 11, 12];
    const ONE_COLUMN: [usize; 13] = [5, 6, 7, 8, 9, 10, 2, 3, 4, 0, 1, 11, 12];

    let t = Tokens::get(ui.ctx());
    let live = !measuring(ui);
    let cols = if ui.available_width() >= 250.0 { 2 } else { 1 };
    let width = ((ui.available_width() - 5.0 * (cols - 1) as f32) / cols as f32).floor();
    let mut picked = None;
    let order: &[usize] = match cols {
        2 => &TWO_COLUMN,
        _ => &ONE_COLUMN,
    };
    let order = if prefix == "maskNew" { order } else { &order[..order.len() - 1] };
    let height = if cols == 1 { height.min(30.0) } else { height };
    for (row, pair) in order.chunks(cols).enumerate() {
        if cols == 1 && row == 6 {
            ui.add_space(4.0);
            panel::divider(ui);
            ui.add_space(8.0);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
            for &index in pair {
                let kind = CHOICES.get(index).copied().unwrap_or(CreateKind::Object);
                let cell = if cols == 1 { kind.long_label() } else { kind.tile_label() };
                let name = text.text(cell);
                let width = if pair.len() == 1 { ui.available_width() } else { width };
                let (r, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
                if live {
                    announce(&resp, name);
                    register_response(format!("{prefix}:{}", kind.key()), r, &resp);
                    if kind == CreateKind::FindPeople {
                        register_response("button:findPeople", r, &resp);
                    }
                    if restore_highlights && kind == CreateKind::Highlights {
                        resp.request_focus();
                        resp.scroll_to_me(None);
                    }
                }
                let palette = crate::theme::palette(ui, &t);
                let center = material::bank_key(ui, &palette, &resp, Join::at(0, 1), false);
                paint(ui.painter(), Rect::from_center_size(pos2(r.left() + 19.0, center.y), vec2(17.0, 17.0)), icon(kind), t.text_label);
                let g = one_line(ui.painter(), name, t.font(12.0), t.text_label, width - 39.0);
                let at = pos2(r.left() + 34.0, center.y - g.size().y / 2.0);
                if live && prefix == "maskNew" {
                    crate::form::register(ui, format!("maskNewLabel:{}", kind.key()), Rect::from_min_size(at, g.size()));
                }
                ui.painter().galley(at, g, t.text_label);
                let resp = resp.on_hover_text(name);
                if live && resp.clicked() {
                    picked = Some(kind);
                }
            }
        });
        ui.add_space(4.0);
    }
    picked
}

fn instrument_key(ui: &mut Ui, id: &str, icon: Icon, size: egui::Vec2, active: bool, enabled: bool, tooltip: &str) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, active, tooltip));
    if !measuring(ui) {
        crate::registry::register(ui, format!("icon:{id}"), r);
    }
    let p = ui.painter();
    let sq = Rect::from_center_size(r.center(), vec2(32.0f32.min(size.x), 32.0f32.min(size.y)));
    let down = active || resp.is_pointer_button_down_on();
    let fill = if down {
        t.tool_active
    } else if resp.hovered() && enabled {
        t.hover
    } else {
        t.button
    };
    p.add(material::key_face(sq, fill, t.divider, down));
    let color = if !enabled {
        t.text_disabled
    } else if active {
        t.pick
    } else if resp.hovered() {
        t.text
    } else {
        t.icon
    };
    let glyph = (size.x.min(size.y) * 0.62).min(22.0);
    paint(p, Rect::from_center_size(r.center(), vec2(glyph, glyph)), icon, color);
    if !tooltip.is_empty() { resp.on_hover_text(tooltip) } else { resp }
}

/// Craftone's Create New Mask picker: empty-state grid or collapsed quick-shortcut bank.
pub fn workbench_picker(ui: &mut Ui, count: usize, model: &CreationModel, text: &Labels, restore: bool) -> Emitted<CreateAction> {
    let t = Tokens::get(ui.ctx());
    let live = !measuring(ui);
    let mut emitted = Emitted::default();
    let id = ui.make_persistent_id("create-mask");
    let mut open = count == 0 || ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    ui.horizontal(|ui| {
        let name = if count == 0 { text.text("Create New Mask").to_owned() } else { format!("{}  ·  {count}", text.text("Masks")) };
        ui.label(RichText::new(name).font(t.semibold(13.0)).color(t.text));
        if count > 0 {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let new = instrument_key(ui, "newMask", Icon::Plus, vec2(30.0, 24.0), open, true, text.text("Create New Mask"));
                if live {
                    register_response("button:maskCreate", new.rect, &new);
                    if restore && count > 0 {
                        new.request_focus();
                    }
                    if new.clicked() {
                        open = !open;
                        ui.data_mut(|d| d.insert_temp(id, open));
                    }
                }
            });
        }
    });
    if !open {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let shortcuts = CreateKind::SHORTCUTS;
            let slots = shortcuts.len();
            let w = ui.available_width() / slots as f32;
            let palette = crate::theme::palette(ui, &t);
            for (i, kind) in shortcuts.into_iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(w, 27.0), Sense::click());
                let center = material::bank_key(ui, &palette, &resp, Join::at(i, slots), false);
                let glyph = if kind == CreateKind::FindPeople { Icon::Subject } else { icon(kind) };
                paint(ui.painter(), Rect::from_center_size(center, vec2(16.0, 16.0)), glyph, t.text_label);
                let label = format!("{} · {}", text.text("Create New Mask"), text.text(kind.tile_label()));
                if live {
                    announce(&resp, &label);
                    register_response(format!("maskNew:{}", kind.key()), r, &resp);
                    if kind == CreateKind::FindPeople {
                        register_response("button:findPeople", r, &resp);
                    }
                }
                let resp = resp.on_hover_text(label);
                if live && resp.clicked() {
                    emitted.actions.push(workbench_create_action(model.photo, kind));
                }
            }
        });
    } else {
        ui.add_space(6.0);
        if let Some(kind) = choices(ui, "maskNew", if count == 0 { 33.0 } else { 27.0 }, restore && count == 0, text) {
            if live {
                ui.data_mut(|d| d.insert_temp(id, false));
            }
            emitted.actions.push(workbench_create_action(model.photo, kind));
        }
    }
    emitted
}

/// The component picker inside a Craftone Add/Subtract/Intersect menu.
pub fn component_picker(ui: &mut Ui, model: &CreationModel, op: MaskOp, text: &Labels) -> Emitted<CreateAction> {
    let mut emitted = Emitted::default();
    ui.set_width(288.0);
    ui.label(RichText::new(text.text(op.label())).font(Tokens::get(ui.ctx()).semibold(12.0)));
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.add_space(4.0);
    if let Some(kind) = choices(ui, &format!("maskComp:{}", op.key()), 30.0, false, text) {
        if !measuring(ui) {
            ui.close();
        }
        emitted.actions.push(workspace_component_action(model.photo, op, kind));
    }
    emitted
}

/// A single choice in the Classic component menu.
pub fn classic_component_action(
    ui: &mut Ui,
    model: &CreationModel,
    op: MaskOp,
    kind: CreateKind,
    scope: impl std::hash::Hash + std::fmt::Debug + Copy,
    text: &Labels,
) -> Option<CreateAction> {
    use craft::ui::menu::MenuItem;

    let enabled = ui.is_enabled();
    let label = text.text(kind.menu_label());
    let shown = MenuItem::new(label.to_owned()).id_salt(("mask-comp", scope, op.key(), kind.key())).enabled(enabled).show(ui);
    if measuring(ui) {
        return None;
    }
    if crate::registry::on_live_layer(&shown.response) {
        register_response(format!("maskComp:{}:{}", op.key(), kind.key()), shown.response.rect, &shown.response);
    }
    if !enabled || !shown.ran {
        return None;
    }
    let photo = model.photo;
    let by_pointer = crate::registry::pointer_clicked(&shown.response);
    Some(match kind {
        CreateKind::Object => CreateAction::BeginObject { photo, op: Combine::from(op) },
        CreateKind::Prompt => CreateAction::BeginDescribe { photo, op: Combine::from(op) },
        CreateKind::Brush => CreateAction::StartBrush { photo, new_mask: false, op: Some(op), surface: Surface::Classic },
        CreateKind::Highlights => CreateAction::BeginHighlights { photo, op: Combine::from(op) },
        CreateKind::Linear | CreateKind::Radial if by_pointer => CreateAction::StartGradient {
            photo,
            kind: if kind == CreateKind::Linear { GradientKind::Linear } else { GradientKind::Radial },
            op: Some(op),
            placement: GradientPlacement::Draw,
        },
        CreateKind::Linear | CreateKind::Radial => CreateAction::AddComponent { photo, op, kind, part: None, surface: Surface::Classic },
        other => CreateAction::AddComponent { photo, op, kind: other, part: None, surface: Surface::Classic },
    })
}
