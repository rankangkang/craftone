//! Hierarchical Keyword List panel: filter, virtualized tree rows, tri-state ticks, menus,
//! focus retention, reveal scrolling and drag/drop feedback. Engine work stays with the host.
use std::collections::BTreeSet;
use std::ops::Deref;
use std::sync::Arc;

use craft::behavior::{Metrics, PressPhase, Sense as CraftSense};
use craft::ui::buttons::IconButton;
use craft::ui::contract::{
    Bind, Common, Component, Cx, NoValue, Outcome, PaintUi, Pointer as _, Props as _, Role as CraftRole, Show, ShowContainer as _,
};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::primitives::IconSpec;
use craft::ui::runtime::access::{Access, SetPosition};
use craft::ui::runtime::focus::focused_rec;
use craft::ui::style::{ComponentStyle, Flags, FocusLook, StyleCx};
use craft::ui::text::TextField as SdkTextField;
use egui::{Align2, Color32, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, WidgetText, pos2, vec2};
use lightcraft_workspace_api::{
    keyword_list::{
        Action, DropTarget, FILTER, Flat, INDENT, INSIDE_NAMED, MenuAction, PhotoDrop, ROW_H, Row, Shown, Tick, Ticks, drag_leaf, hover_path,
        is_under, keyword_picked, one_line, rows_in_view, spoken_path,
    },
    keywords::same,
    sidebar::albums::{apply_click, prune_selection, select_context},
};

use crate::{
    form,
    icons::{Icon, paint},
    labels::Labels,
    panel,
    registry::{self, announce_disclosure},
    target::{self, IconGlyph, Target},
    text_field,
    theme::Tokens,
};

pub const KEYS: &[&str] = &[
    "Keyword List",
    "Drop here for the top level",
    "Filter Keywords",
    "Create Keyword Tag",
    "Delete Keyword",
    "No keywords yet",
    "No keywords match",
    "Keyword",
    "Show photos",
    "Show Photos with Keyword",
    "Add to Selected Photos",
    "Remove from Selected Photos",
    "Collapse {name}",
    "Expand {name}",
    "Inside: {names}",
    "+{n} more",
    "Can't go inside itself",
    "Already on these photos",
    "Add “{keyword}” to {n} photo{s}",
    "Create Keyword Tag Inside “{name}”…",
    "Edit Keyword Tag…",
    "Put New Keywords Inside This Keyword",
    "Use This as Keyword Shortcut",
    "Purge Unused Keywords",
    "Delete Keyword…",
    "Delete {n} Keywords",
    "Part of the keyword shortcut",
    "Cut",
    "Copy",
    "Paste",
    "Select All",
];

fn picks_id() -> egui::Id {
    egui::Id::unique("keyword-list-picks")
}

fn anchor_id() -> egui::Id {
    egui::Id::unique("keyword-list-anchor")
}

/// The Keyword List multi-selection kept for this window.
pub fn list_picks(ctx: &egui::Context) -> BTreeSet<String> {
    ctx.data(|d| d.get_temp(picks_id())).unwrap_or_default()
}

/// Drop the Keyword List's multi-selection and anchor (a library switch makes them stale).
pub fn clear_picks(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove::<BTreeSet<String>>(picks_id());
        d.remove::<Option<String>>(anchor_id());
    });
}

fn list_anchor(ctx: &egui::Context) -> Option<String> {
    ctx.data(|d| d.get_temp(anchor_id())).flatten()
}

fn store_picks(ctx: &egui::Context, picks: BTreeSet<String>, anchor: Option<String>) {
    ctx.data_mut(|d| {
        d.insert_temp(picks_id(), picks);
        d.insert_temp(anchor_id(), anchor);
    });
}

/// One Keyword List pass's catalog-derived inputs and retained UI state.
pub struct Model<'a> {
    pub open: &'a [String],
    pub selected: Option<&'a str>,
    pub dragging_keyword: Option<&'a str>,
    pub dragging_photos: Option<&'a [u64]>,
    pub reveal: Option<&'a str>,
    pub has_selection: bool,
    pub default_parent: Option<&'a str>,
    pub shortcuts: &'a [String],
    pub folded: bool,
}

/// Catalog snapshots and docking geometry needed while drawing.
pub trait Host {
    fn rows(&mut self, filter: &str, open: &[String]) -> (Arc<Flat>, Arc<Vec<Shown>>, Arc<Ticks>);
    fn shown_under(&self, ui: &Ui, rect: Rect, pointer: Option<Pos2>) -> bool;
    fn photo_drop(&self, path: &str) -> PhotoDrop;
}

#[derive(Default)]
pub struct Output {
    pub actions: Vec<Action>,
}

fn measuring(ui: &Ui) -> bool {
    form::measuring(ui)
}

fn elide_head(text: &str, max: f32, width: impl Fn(&str) -> f32) -> String {
    if width(text) <= max {
        return text.to_string();
    }
    let mut rest = text;
    while let Some(i) = rest.find('/') {
        rest = rest.get(i + 1..).unwrap_or("");
        let cand = format!("…/{rest}");
        if width(&cand) <= max {
            return cand;
        }
    }
    let n = rest.chars().count();
    for keep in (1..n).rev() {
        let cand: String = rest.chars().take(keep).chain(std::iter::once('…')).collect();
        if width(&cand) <= max {
            return cand;
        }
    }
    "…".to_string()
}

/// "Inside: Rome, Venice": the applied keywords inside a keyword, the first few by name.
pub fn inside_said(text: &Labels, inside: &[String]) -> Option<String> {
    let named = inside.iter().take(INSIDE_NAMED).map(|name| spoken_path(name)).collect::<Vec<_>>().join(", ");
    let more = inside.len().saturating_sub(INSIDE_NAMED);
    let names = if more > 0 { format!("{named} {}", text.format("+{n} more", &[("n", more.to_string())])) } else { named };
    (!inside.is_empty()).then(|| text.format("Inside: {names}", &[("names", names)]))
}

/// `ui.revealWidget` scrolling takes effect next pass; `reveal` is the requested canonical path.
pub fn reveal_target<'a>(flat: &Flat, rows: &[Shown], reveal: Option<&'a str>) -> Option<(usize, &'a str)> {
    let path = reveal?;
    let place = flat.place(path)?;
    rows.binary_search_by_key(&place, |shown| shown.at as usize).ok().map(|i| (i, path))
}

/// What keeps a Keyword List row built while it is out of view, from one pass to the next.
#[derive(Clone, Debug, Default)]
struct Held {
    focus: Option<(egui::Id, String)>,
    menu: Option<String>,
    focused: Option<egui::Id>,
}

impl Held {
    fn key() -> egui::Id {
        egui::Id::unique("keyword-list-held")
    }
    fn get(ctx: &egui::Context) -> Held {
        ctx.data(|d| d.get_temp(Self::key())).unwrap_or_default()
    }
    fn put(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(Self::key(), self));
    }
}

struct List<'a> {
    model: &'a Model<'a>,
    ticks: &'a Ticks,
    can_fold: bool,
    last: &'a Held,
    text: &'a Labels,
    visible: &'a [String],
    picks: &'a mut BTreeSet<String>,
    anchor: &'a mut Option<String>,
}

fn disclosure_name(text: &Labels, open: bool, name: &str) -> String {
    let key = if open { "Collapse {name}" } else { "Expand {name}" };
    text.format(key, &[("name", name.to_owned())])
}

fn walked(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(egui::Id::unique("lc-focus-walk-key"))).is_some_and(|noted| noted.saturating_add(3) >= ctx.cumulative_pass_nr())
}

fn disclosure(rect: Rect, down: bool, ink: Color32) -> Shape {
    let side = rect.width().min(rect.height()).min(16.0);
    let r = Rect::from_center_size(rect.center(), vec2(side, side));
    let k = side / 20.0;
    let points = if down { [(5.0, 7.5), (10.0, 12.5), (15.0, 7.5)] } else { [(7.5, 5.0), (12.5, 10.0), (7.5, 15.0)] };
    Shape::line(points.into_iter().map(|(x, y)| r.min + vec2(x * k, y * k)).collect(), Stroke::new((1.5 * k).max(1.0), ink))
}

fn drag_photos_hint(ctx: &egui::Context, text: String) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("drag-photos-hint"), (frame, text)));
}

/// The Keyword List panel: title, filter, header actions, virtualized rows and menus.
pub fn panel_view(ui: &mut Ui, model: &Model<'_>, host: &mut dyn Host, text: &Labels) -> Output {
    let mut output = Output::default();
    let t = Tokens::get(ui.ctx());
    let mut picks = list_picks(ui.ctx());
    let mut anchor = list_anchor(ui.ctx());
    panel::divider(ui);
    let (_, title) = ui.allocate_space(vec2(ui.available_width(), 46.0));
    let dragging = model.dragging_keyword;
    let heading = if dragging.is_some() { text.text("Drop here for the top level") } else { text.text("Keyword List") };
    let title_resp = target::target(ui, "keyword-list-title", title, Target::new(heading.to_owned())).response;
    if !measuring(ui) {
        registry::register(ui, "keywordList:topLevel", title);
    }
    let (pointer, released) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.any_released()));
    let over_title = host.shown_under(ui, title, pointer);
    if !measuring(ui) && dragging.is_some() && over_title {
        ui.painter().rect_stroke(title.shrink2(vec2(16.0, 6.0)), 4.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
    }
    let open = !model.folded;
    let visible_open = folder_title(ui, title, &title_resp, heading, open, &mut output.actions);
    if !measuring(ui)
        && released
        && over_title
        && let Some(k) = dragging
    {
        output.actions.push(Action::DropKeyword { keyword: k.to_string(), target: DropTarget::TopLevel });
    }
    if !visible_open {
        return output;
    }
    let fid = egui::Id::unique(FILTER);
    let mut filter: String = ui.data(|d| d.get_temp(fid)).unwrap_or_default();
    let mut queried: Option<(Arc<Flat>, Arc<Vec<Shown>>, Arc<Ticks>)> = None;
    ui.horizontal(|ui| {
        ui.add_space(24.0);
        let width = ui.available_width() - 82.0;
        live_filter(ui, &mut filter, width, text);
        let (flat, rows, ticks) = host.rows(&filter, model.open);
        let picked = model.selected.filter(|k| flat.has(k));
        if header_action(ui, "keywordList:create", "+", text.text("Create Keyword Tag"), true) && !measuring(ui) {
            output.actions.push(Action::CreateKeyword);
        }
        let many = picks.len() >= 2;
        let delete_label =
            if many { text.format("Delete {n} Keywords", &[("n", picks.len().to_string())]) } else { text.text("Delete Keyword").to_owned() };
        if header_action(ui, "keywordList:delete", "−", &delete_label, picked.is_some() || many)
            && !measuring(ui)
            && let Some(k) = picked.or(model.selected)
        {
            output.actions.push(Action::DeleteKeyword(k.to_string()));
        }
        queried = Some((flat, rows, ticks));
    });
    if !measuring(ui) {
        ui.data_mut(|d| d.insert_temp(fid, filter.clone()));
    }
    ui.add_space(6.0);
    let Some((flat, rows, ticks)) = queried else { return output };
    prune_selection(&mut picks, &mut anchor, |path| flat.has(path));
    let visible: Vec<String> = rows.iter().filter_map(|shown| flat.row(*shown).map(|row| row.path.to_string())).collect();
    if rows.is_empty() {
        let none = if filter.trim().is_empty() { "No keywords yet" } else { "No keywords match" };
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.label(egui::RichText::new(text.text(none)).color(t.text_dim));
        });
    }
    let pitch = ROW_H + ui.spacing().item_spacing.y;
    let top = ui.cursor().top();
    let (first, end) =
        rows_in_view(top, pitch, rows.len(), ui.clip_rect().expand2(vec2(0.0, pitch)).top(), ui.clip_rect().expand2(vec2(0.0, pitch)).bottom());
    let held = Held::get(ui.ctx());
    let at = |path: &str| flat.place(path).and_then(|p| rows.binary_search_by_key(&p, |s| s.at as usize).ok());
    let mut built: Vec<usize> = (first..end).collect();
    if let Some(i) = held.focus.as_ref().and_then(|(_, path)| at(path)) {
        built.extend([i.saturating_sub(1), i, i + 1].into_iter().filter(|&i| i < rows.len()));
    }
    built.extend(held.menu.as_deref().and_then(at));
    let reveal = if measuring(ui) { None } else { model.reveal };
    if let Some((i, _path)) = reveal_target(&flat, &rows, reveal) {
        let rect = Rect::from_min_size(pos2(ui.max_rect().left(), top + i as f32 * pitch), vec2(ui.available_width(), ROW_H));
        ui.scroll_to_rect_animation(rect, Some(egui::Align::Center), egui::style::ScrollAnimation::none());
        ui.ctx().request_discard("a script revealed a Keyword List row");
        built.push(i);
    }
    if !measuring(ui)
        && let Some(path) = reveal
    {
        output.actions.push(Action::RevealTaken(path.to_string()));
    }
    built.sort_unstable();
    built.dedup();
    let mut next = Held { focus: None, menu: None, focused: focused_rec(ui.ctx()).map(|rec| rec.stop.id) };
    let mut list = List {
        model,
        ticks: &ticks,
        can_fold: filter.trim().is_empty(),
        last: &held,
        text,
        visible: &visible,
        picks: &mut picks,
        anchor: &mut anchor,
    };
    let mut after = 0;
    for i in built {
        let Some(r) = rows.get(i).and_then(|&s| flat.row(s)) else { continue };
        if i > after {
            ui.add_space((i - after) as f32 * pitch);
        }
        let place = SetPosition::new(i).of(rows.len());
        row(ui, &r, place, &mut list, host, &mut next, &mut output.actions);
        after = i + 1;
    }
    if after < rows.len() {
        ui.add_space((rows.len() - after) as f32 * pitch);
    }
    if !measuring(ui) {
        next.put(ui.ctx());
        store_picks(ui.ctx(), picks, anchor);
    }
    ui.add_space(12.0);
    output
}

fn folder_title(ui: &Ui, r: Rect, resp: &Response, title: &str, open: bool, actions: &mut Vec<Action>) -> bool {
    let measuring = measuring(ui);
    let t = Tokens::get(ui.ctx());
    announce_disclosure(resp, true, open, title);
    if !measuring {
        registry::register(ui, "section:keywordList", r);
    }
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, 0.0, t.chrome.gamma_multiply(1.06));
    }
    if resp.has_focus() {
        p.rect_stroke(r.shrink(2.0), 4.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
    }
    p.text(pos2(r.left() + 24.0, r.center().y + 2.0), Align2::LEFT_CENTER, title, t.semibold(15.0), t.text);
    let chevron = Rect::from_center_size(pos2(r.right() - 30.0, r.center().y + 2.0), vec2(14.0, 14.0));
    paint(p, chevron, if open { Icon::ChevronDown } else { Icon::ChevronRight }, t.icon);
    if !measuring && craft::ui::contract::clicked(resp) {
        actions.push(Action::TogglePanel);
    }
    open
}

#[derive(Clone, Default)]
struct FilterLifetime {
    pass: Option<u64>,
    epoch: u64,
}

fn live_filter(ui: &mut Ui, filter: &mut String, width: f32, text: &Labels) {
    const WIDGET: &str = "field:keywordFilter";
    let key = text_field::id(WIDGET).with("sdk-live-filter");
    let pass = ui.ctx().cumulative_pass_nr();
    let mut lifetime: FilterLifetime = ui.data(|data| data.get_temp(key)).unwrap_or_default();
    if lifetime.pass.is_some_and(|last| last != pass && last.checked_add(1) != Some(pass)) {
        lifetime.epoch = lifetime.epoch.wrapping_add(1);
    }
    let field = key.with(lifetime.epoch);
    let width = width.min(ui.available_width()).max(1.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
    let label = text.text("Filter Keywords").to_owned();
    let enabled = ui.is_enabled();
    let (shown, record) = craft::ui::runtime::inspect::record(ui, field.with("inspect"), |ui| {
        SdkTextField::new(label.clone(), Bind::bound(filter)).id(field).enabled(enabled).placeholder(label).limit(None).submits().show_at(ui, rect)
    });
    if measuring(ui) {
        return;
    }
    if let Some(record) = record.as_deref() {
        for element in &record.elements {
            if element.component != "MenuItem" {
                continue;
            }
            let name = element.facts.as_ref().and_then(|facts| facts.name.as_deref());
            let action = [("Cut", "cut"), ("Copy", "copy"), ("Paste", "paste"), ("Select All", "selectAll")]
                .into_iter()
                .find(|(label, _)| name == Some(text.text(label)));
            if let Some((_, action)) = action
                && let Some(response) = ui.ctx().read_response(element.id)
            {
                registry::register_response(format!("{WIDGET}:{action}"), response.rect, &response);
            }
        }
    }
    if shown.response.interact_rect.is_positive() {
        registry::register_response(WIDGET, rect, &shown.response);
    } else {
        registry::register_geometry(ui.ctx(), WIDGET, rect);
    }
    if (shown.submitted || shown.escaped)
        && let Some(focused) = focused_rec(ui.ctx()).filter(|rec| rec.stop.id == field)
    {
        ui.memory_mut(|memory| memory.surrender_focus(focused.stop.root));
    }
    lifetime.pass = Some(pass);
    ui.data_mut(|data| data.insert_temp(key, lifetime));
}

fn header_action(ui: &mut Ui, widget: &str, face: &'static str, label: &str, enabled: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
    let icon = if face == "+" { Icon::Plus } else { Icon::Minus };
    let glyph = IconGlyph(icon);
    let shown = IconButton::new(IconSpec::glyph(&glyph))
        .id(egui::Id::unique(widget))
        .label(label.to_owned())
        .enabled(enabled && ui.is_enabled())
        .show_at(ui, rect);
    if measuring(ui) {
        return false;
    }
    registry::register_response(widget, rect, &shown.response);
    let _ = shown.response.clone().on_hover_text(label.to_owned());
    shown.clicked()
}

fn row(ui: &mut Ui, r: &Row<'_>, place: SetPosition, list: &mut List<'_>, host: &mut dyn Host, next: &mut Held, actions: &mut Vec<Action>) {
    let List { model, ticks, can_fold, last, text, visible, picks, anchor } = list;
    let (model, ticks, can_fold, last, text, visible) = (*model, *ticks, *can_fold, *last, *text, *visible);
    let (picks, anchor) = (&mut **picks, &mut **anchor);
    let t = Tokens::get(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    let picked = model.selected.is_some_and(|k| same(k, r.path)) || keyword_picked(picks, r.path);
    let visible_path = spoken_path(r.path);
    let place = place.level(r.depth + 1);
    let resp =
        controls::show(ui, &format!("keywordRow:{}", r.path), rect, controls::Face::Row { selected: picked, place }, visible_path.clone(), true);
    if measuring(ui) {
        return;
    }
    let mut note = |response: &Response| {
        if next.focused == Some(response.id) {
            next.focus = Some((response.id, r.path.to_string()));
            let walked_now = walked(&response.ctx) && !response.ctx.input(|i| i.pointer.any_pressed() || i.pointer.any_down());
            if last.focused != Some(response.id) && walked_now {
                response.scroll_to_me(None);
            }
        }
    };
    note(&resp);
    if resp.drag_started() {
        actions.push(Action::StartKeywordDrag(r.path.to_string()));
    }
    if resp.cancelled && model.dragging_keyword.is_some_and(|path| same(path, r.path)) {
        actions.push(Action::CancelKeywordDrag(r.path.to_string()));
    }
    drop_target(ui, host, text, rect, r.path, model, actions);
    let inner = Rect::from_min_max(rect.min + vec2(16.0, 0.0), rect.max - vec2(16.0, 0.0));
    let x = inner.left() + 4.0 + r.depth as f32 * INDENT;
    let cy = rect.center().y;
    if r.has_children {
        let c = pos2(x + 6.0, cy);
        let tri = Rect::from_center_size(c, vec2(16.0, 16.0));
        let tr = controls::show(
            ui,
            &format!("keywordRowToggle:{}", r.path),
            tri,
            controls::Face::Disclosure { open: r.open, can_fold },
            disclosure_name(text, r.open, r.name),
            true,
        );
        note(&tr);
        if tr.clicked() && can_fold {
            actions.push(Action::ToggleOpen { path: r.path.to_string(), open: !r.open });
        }
    }
    let state = ticks.tick(r.path);
    let inside = ticks.inside(r.path);
    let boxr = Rect::from_center_size(pos2(x + 22.0, cy), vec2(13.0, 13.0));
    let on = model.has_selection;
    let tb = controls::show(
        ui,
        &format!("keywordCheck:{}", r.path),
        boxr.expand(3.0),
        controls::Face::Check { state, inside: !inside.is_empty(), on },
        format!("{} {}", text.text("Keyword"), visible_path),
        on,
    );
    note(&tb);
    if state == Tick::No && !inside.is_empty() {
        let dot = Rect::from_center_size(boxr.center(), vec2(5.0, 5.0));
        registry::register_geometry(ui.ctx(), format!("keywordInside:{}", r.path), dot);
    }
    let tb = if on {
        let does = text.text(match state {
            Tick::All => "Remove from Selected Photos",
            _ => "Add to Selected Photos",
        });
        match inside_said(text, inside) {
            Some(said) => tb.on_hover_text(format!("{said}\n{does}")),
            None => tb.on_hover_text(does.to_owned()),
        }
    } else {
        tb
    };
    if tb.clicked() {
        actions.push(Action::Check { path: r.path.to_string(), remove: state == Tick::All });
    }
    let count = ui.painter().layout_no_wrap(r.count.to_string(), t.font(12.0), t.text_dim);
    let count_rect = Rect::from_min_size(pos2(inner.right() - 6.0 - count.size().x, cy - count.size().y / 2.0), count.size());
    registry::register(ui, format!("keywordCount:{}", r.path), count_rect);
    ui.painter().galley(count_rect.min, count, t.text_dim);
    let arrow = Rect::from_center_size(pos2(count_rect.left() - 12.0, cy), vec2(16.0, 16.0));
    let ar = controls::show(
        ui,
        &format!("keywordShow:{}", r.path),
        arrow,
        controls::Face::Arrow { revealed: resp.hovered() },
        text.text("Show photos").to_owned(),
        true,
    );
    note(&ar);
    if ar.on_hover_text(text.text("Show Photos with Keyword")).clicked() {
        actions.push(Action::ShowPhotos(r.path.to_string()));
    }
    let is_default = model.default_parent.is_some_and(|k| same(k, r.path));
    let in_shortcut = model.shortcuts.iter().any(|k| same(k, r.path));
    let font = t.font(13.0);
    let measure = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), t.text_label).size().x;
    let marks = if is_default { 10.0 } else { 0.0 } + if in_shortcut { 5.0 + measure("+") } else { 0.0 };
    let room = (arrow.left() - 4.0 - (x + 34.0) - marks).max(0.0);
    let flat_name = one_line(r.name);
    let name = if measure(&flat_name) <= room { flat_name.to_string() } else { elide_head(&flat_name, room, measure) };
    let label = ui.painter().text(pos2(x + 34.0, cy), Align2::LEFT_CENTER, name, font.clone(), if picked { t.text } else { t.text_label });
    let mut after = label.right();
    if is_default {
        let dot = Rect::from_center_size(pos2(label.right() + 7.0, cy), vec2(6.0, 6.0));
        ui.painter().circle_filled(dot.center(), 3.0, t.accent);
        registry::register(ui, format!("keywordDefault:{}", r.path), dot);
        after = dot.right();
    }
    if in_shortcut {
        let plus = Rect::from_min_size(pos2(after + 5.0, cy - 8.0), vec2(measure("+"), 16.0));
        ui.painter().text(plus.left_center(), Align2::LEFT_CENTER, "+", font.clone(), t.accent);
        target::target(
            ui,
            ("keyword-list-shortcut", r.path.to_lowercase()),
            plus,
            Target::new(text.text("Part of the keyword shortcut")).tooltip(text.text("Part of the keyword shortcut")).hover_only(),
        );
        registry::register(ui, format!("keywordShortcut:{}", r.path), plus);
    }
    let resp = resp.on_hover_text(hover_path(r.path));
    if resp.clicked() {
        let mods = ui.input(|i| lightcraft_workspace_api::sidebar::albums::ClickMods { command: i.modifiers.command, shift: i.modifiers.shift });
        let run = apply_click(picks, anchor, visible, r.path.to_string(), mods, model.selected.map(str::to_string));
        if run {
            actions.push(Action::Select(r.path.to_string()));
        }
    }
    if resp.double_clicked() {
        actions.push(Action::Edit(r.path.to_string()));
    }
    if !registry::carrying(ui.ctx()) {
        Menu::context(r.path.to_string(), &resp.response).id_salt(("keyword-context", r.path)).show(ui, |ui, _| {
            next.menu = Some(r.path.to_string());
            let batch = select_context(&mut *picks, &mut *anchor, r.path.to_string());
            if batch {
                let delete = text.format("Delete {n} Keywords", &[("n", picks.len().to_string())]);
                if MenuItem::new(delete).id_salt(("keyword-menu", r.path, "delete-many")).show(ui).ran && !measuring(ui) {
                    actions.push(Action::DeleteKeyword(r.path.to_string()));
                }
            } else {
                menu(ui, r.path, model, text, actions);
            }
        });
    }
}

fn drop_target(ui: &mut Ui, host: &dyn Host, text: &Labels, rect: Rect, path: &str, model: &Model<'_>, actions: &mut Vec<Action>) {
    let (pointer, released) =
        ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_released() || (model.dragging_keyword.is_some() && i.pointer.any_released())));
    if !host.shown_under(ui, rect, pointer) || measuring(ui) {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let outline = |ui: &Ui| {
        ui.painter().rect_stroke(rect.shrink2(vec2(16.0, 1.0)), 4.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
    };
    if let Some(k) = model.dragging_keyword {
        let moving = {
            let picks = list_picks(ui.ctx());
            if picks.len() >= 2 && keyword_picked(&picks, k) { picks.into_iter().collect::<Vec<_>>() } else { vec![k.to_string()] }
        };
        if moving.iter().any(|dragged| is_under(path, dragged)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
            let frame = ui.ctx().cumulative_frame_nr();
            ui.data_mut(|d| d.insert_temp(egui::Id::unique("drag-keyword-hint"), (frame, text.text("Can't go inside itself").to_owned())));
            return;
        }
        outline(ui);
        if released {
            actions.push(Action::DropKeyword { keyword: k.to_string(), target: DropTarget::Keyword(path.to_string()) });
        }
    } else if let Some(ids) = model.dragging_photos {
        let released = ui.input(|i| i.pointer.primary_released());
        let drop = host.photo_drop(path);
        if drop.lacking == 0 {
            drag_photos_hint(ui.ctx(), text.text("Already on these photos").to_owned());
            if released {
                actions.push(Action::EndPhotoDrag);
            }
            return;
        }
        let keyword = hover_path(path);
        let suffix = if drop.lacking == 1 { "" } else { "s" };
        let msg = text.format("Add “{keyword}” to {n} photo{s}", &[("keyword", keyword), ("n", drop.lacking.to_string()), ("s", suffix.to_owned())]);
        drag_photos_hint(ui.ctx(), msg);
        outline(ui);
        if released {
            actions.push(Action::DropPhotos { ids: ids.to_vec(), path: path.to_string() });
        }
    }
}

fn menu(ui: &mut Ui, path: &str, model: &Model<'_>, text: &Labels, actions: &mut Vec<Action>) {
    let name = hover_path(path);
    let item = |ui: &mut Ui, id: &str, label: &str, enabled: bool| {
        let shown = MenuItem::new(label.to_owned()).id_salt(("keyword-menu", path, id)).enabled(enabled).show(ui);
        if !measuring(ui) {
            registry::register_response(format!("keywordMenu:{id}"), shown.response.rect, &shown.response);
        }
        !measuring(ui) && shown.ran
    };
    if item(ui, "create", &text.format("Create Keyword Tag Inside “{name}”…", &[("name", name.clone())]), true) {
        actions.push(Action::Menu(MenuAction::CreateInside(path.to_string())));
    }
    if item(ui, "edit", text.text("Edit Keyword Tag…"), true) {
        actions.push(Action::Menu(MenuAction::Edit(path.to_string())));
    }
    let is_default = model.default_parent.is_some_and(|k| same(k, path));
    let label = format!("{}{}", if is_default { "✓ " } else { "" }, text.text("Put New Keywords Inside This Keyword"));
    if item(ui, "defaultParent", &label, true) {
        actions.push(Action::Menu(MenuAction::SetDefaultParent { path: path.to_string(), on: !is_default }));
    }
    if item(ui, "useAsShortcut", text.text("Use This as Keyword Shortcut"), true) {
        actions.push(Action::Menu(MenuAction::UseAsShortcut(path.to_string())));
    }
    ui.separator();
    let some = model.has_selection;
    if item(ui, "add", text.text("Add to Selected Photos"), some) {
        actions.push(Action::Menu(MenuAction::AddToSelected(path.to_string())));
    }
    if item(ui, "remove", text.text("Remove from Selected Photos"), some) {
        actions.push(Action::Menu(MenuAction::RemoveFromSelected(path.to_string())));
    }
    if item(ui, "show", text.text("Show Photos with Keyword"), true) {
        actions.push(Action::Menu(MenuAction::ShowPhotos(path.to_string())));
    }
    ui.separator();
    if item(ui, "purge", text.text("Purge Unused Keywords"), true) {
        actions.push(Action::Menu(MenuAction::PurgeUnused));
    }
    if item(ui, "delete", text.text("Delete Keyword…"), true) {
        actions.push(Action::Menu(MenuAction::Delete(path.to_string())));
    }
}

/// Draw the dragged keyword's label and return whether its button is still down.
pub fn drag_feedback(ctx: &egui::Context, keyword: &str) -> bool {
    let (released, down, at) = ctx.input(|i| (i.pointer.any_released(), i.pointer.any_down(), i.pointer.latest_pos()));
    if released || !down {
        return false;
    }
    let Some(at) = at else { return true };
    let t = Tokens::get(ctx);
    if ctx.output(|o| o.cursor_icon) != egui::CursorIcon::NotAllowed {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    let frame = ctx.cumulative_frame_nr();
    let hint = ctx.data(|d| d.get_temp::<(u64, String)>(egui::Id::unique("drag-keyword-hint"))).filter(|(f, _)| *f == frame).map(|(_, text)| text);
    let name = hint.unwrap_or_else(|| drag_leaf(keyword));
    egui::Area::new(egui::Id::unique("drag-keyword")).order(egui::Order::Tooltip).interactable(false).fixed_pos(at + vec2(14.0, 10.0)).show(
        ctx,
        |ui| {
            egui::Frame::NONE.fill(t.accent).corner_radius(10.0).inner_margin(egui::Margin::symmetric(9, 3)).show(ui, |ui| {
                ui.label(egui::RichText::new(name).color(Color32::WHITE).font(t.semibold(12.0)));
            });
        },
    );
    true
}

/// The Keyword List row controls on the SDK component pipeline.
pub mod controls {
    use super::*;
    use crate::theme::Tokens;

    #[derive(Clone, Copy)]
    pub enum Face {
        Row { selected: bool, place: SetPosition },
        Disclosure { open: bool, can_fold: bool },
        Check { state: Tick, inside: bool, on: bool },
        Arrow { revealed: bool },
    }

    #[derive(Clone, Debug, PartialEq, ComponentStyle)]
    struct ControlStyle {
        #[style(focus)]
        focus: FocusLook,
        #[style(metrics)]
        metrics: Metrics,
    }

    #[derive(Component)]
    struct KeywordControl {
        #[common]
        common: Common,
        #[style_key]
        focus: Color32,
        face: Face,
        tokens: Tokens,
        opacity: f32,
    }

    impl Component for KeywordControl {
        const ROLE: CraftRole = CraftRole::BUTTON;
        const ALT_ROLES: &'static [CraftRole] = &[CraftRole::LIST_ITEM, CraftRole::CHECK_BOX];
        const PARTS: bool = false;
        type Style = ControlStyle;
        type Output = ControlOutput;

        fn style(_: &StyleCx<'_>, key: KeywordControlStyleKey) -> ControlStyle {
            ControlStyle { focus: FocusLook::new(Stroke::new(1.5, key.focus), -2.0), metrics: Metrics::new() }
        }

        fn sense(&self) -> CraftSense {
            let mut sense = CraftSense::CLICK | CraftSense::FOCUS;
            if matches!(self.face, Face::Row { .. } | Face::Check { .. }) {
                sense |= CraftSense::DRAG;
            }
            sense
        }

        fn flags(&self) -> Flags {
            match self.face {
                Face::Row { selected: true, .. } => Flags::SELECTED,
                Face::Check { state: Tick::All, .. } => Flags::CHECKED,
                Face::Check { state: Tick::Some, .. } => Flags::MIXED,
                _ => Flags::empty(),
            }
        }

        fn access(&self, access: &mut Access, _: &Cx<'_, Self>) {
            match self.face {
                Face::Row { place, .. } => {
                    access.role(CraftRole::LIST_ITEM).position(place);
                    if let Some(level) = place.level {
                        access.level(level);
                    }
                }
                Face::Check { .. } => {
                    access.role(CraftRole::CHECK_BOX);
                }
                Face::Disclosure { open, .. } => {
                    access.expanded(open);
                }
                Face::Arrow { .. } => {}
            }
        }

        fn paint(&mut self, ui: &mut PaintUi<'_>, cx: &Cx<'_, Self>) {
            let t = self.tokens;
            let ink = |color: Color32| color.gamma_multiply(self.opacity);
            let r = cx.rect;
            let hover = cx.response.hovered();
            let mut shapes = Vec::with_capacity(3);
            match self.face {
                Face::Row { selected, .. } => {
                    let inner = Rect::from_min_max(r.min + vec2(16.0, 0.0), r.max - vec2(16.0, 0.0));
                    if selected || hover {
                        shapes.push(Shape::rect_filled(inner, 4.0, if selected { ink(t.canvas) } else { ink(t.hover).gamma_multiply(0.6) }));
                    }
                }
                Face::Disclosure { open, can_fold } => {
                    shapes.push(disclosure(r, open, if hover && can_fold { ink(t.text) } else { ink(t.text_dim) }));
                }
                Face::Check { state, inside, on } => {
                    let boxr = r.shrink(3.0);
                    let edge = if on { ink(t.text_label) } else { ink(t.text_dim).gamma_multiply(0.5) };
                    match state {
                        Tick::All => {
                            shapes.push(Shape::rect_filled(boxr, 2.0, ink(t.accent)));
                            shapes.push(Shape::line(
                                vec![
                                    boxr.left_center() + vec2(2.5, 0.0),
                                    boxr.center_bottom() + vec2(-1.0, -3.0),
                                    boxr.right_top() + vec2(-2.5, 3.0),
                                ],
                                Stroke::new(1.6, ink(Color32::WHITE)),
                            ));
                        }
                        Tick::Some => {
                            shapes.push(Shape::rect_stroke(boxr, 2.0, Stroke::new(1.0, edge), StrokeKind::Inside));
                            shapes.push(Shape::line_segment(
                                [boxr.left_center() + vec2(3.0, 0.0), boxr.right_center() - vec2(3.0, 0.0)],
                                Stroke::new(1.6, ink(t.text)),
                            ));
                        }
                        Tick::No => {
                            shapes.push(Shape::rect_stroke(boxr, 2.0, Stroke::new(1.0, edge), StrokeKind::Inside));
                            if inside {
                                shapes.push(Shape::circle_filled(boxr.center(), 2.5, ink(t.text)));
                            }
                        }
                    }
                }
                Face::Arrow { revealed } => {
                    if revealed || hover || cx.response.has_focus() {
                        shapes.push(disclosure(r, false, if hover { ink(t.text) } else { ink(t.text_dim) }));
                    }
                }
            }
            ui.reserve_slot(cx.visible).extend(&cx.response.ctx, shapes);
        }

        fn finish(self, cx: Cx<'_, Self>) -> ControlOutput {
            let clicks = if cx.activation().is_some() {
                match cx.press().phase {
                    PressPhase::Release { start, click: true, .. } => start.clicks,
                    _ => 1,
                }
            } else {
                0
            };
            ControlOutput { response: cx.response.clone(), clicks, cancelled: matches!(cx.press().phase, PressPhase::Cancel { .. }) }
        }
    }

    pub struct ControlOutput {
        pub response: Response,
        pub cancelled: bool,
        clicks: u32,
    }

    impl ControlOutput {
        pub fn clicked(&self) -> bool {
            craft::ui::contract::clicked(&self.response)
        }
        pub fn double_clicked(&self) -> bool {
            self.clicked() && self.clicks >= 2
        }
        pub fn on_hover_text(mut self, text: impl Into<WidgetText>) -> Self {
            self.response = self.response.on_hover_text(text);
            self
        }
    }

    impl Deref for ControlOutput {
        type Target = Response;
        fn deref(&self) -> &Response {
            &self.response
        }
    }

    impl Outcome for ControlOutput {
        type Value = NoValue;
        fn response(&self) -> &Response {
            &self.response
        }
    }

    pub fn show(ui: &mut Ui, widget: &str, rect: Rect, face: Face, label: String, enabled: bool) -> ControlOutput {
        let t = Tokens::get(ui.ctx());
        let control = KeywordControl { common: Common::new(), focus: t.focus, face, tokens: t, opacity: ui.opacity() };
        let shown = control.label(label).id(egui::Id::unique(widget)).enabled(enabled && ui.is_enabled()).show_at(ui, rect);
        if !super::measuring(ui) {
            let visual = if matches!(face, Face::Check { .. }) { rect.shrink(3.0) } else { rect };
            crate::registry::register_response(widget, visual, &shown.response);
        }
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_workspace_api::keyword_list::KeywordNode;

    struct FakeHost {
        flat: Arc<Flat>,
        rows: Arc<Vec<Shown>>,
        ticks: Arc<Ticks>,
    }

    impl Host for FakeHost {
        fn rows(&mut self, _filter: &str, _open: &[String]) -> (Arc<Flat>, Arc<Vec<Shown>>, Arc<Ticks>) {
            (self.flat.clone(), self.rows.clone(), self.ticks.clone())
        }

        fn shown_under(&self, _ui: &Ui, _rect: Rect, _pointer: Option<Pos2>) -> bool {
            false
        }

        fn photo_drop(&self, _path: &str) -> PhotoDrop {
            PhotoDrop { total: 0, lacking: 0 }
        }
    }

    #[test]
    fn cmd_and_shift_clicks_keep_picks_after_teardown_and_do_not_select() {
        let ctx = egui::Context::default();
        assert!(crate::install(&ctx, craft::host::target::ShellInfo::default(), false).is_ok());
        let mut fonts = egui::FontDefinitions::default();
        let family = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts.families.insert(egui::FontFamily::Name(crate::theme::FONT_SEMIBOLD.into()), family);
        ctx.set_fonts(fonts);
        crate::theme::apply_kind(&ctx, crate::theme::ThemeKind::default(), 0.0);

        let nodes: Vec<KeywordNode> = ["Alpha", "Beta", "Gamma"]
            .into_iter()
            .map(|name| KeywordNode { path: name.into(), name: name.into(), count: 1, children: Vec::new() })
            .collect();
        let flat = Arc::new(Flat::of(&nodes));
        let mut host = FakeHost { flat: flat.clone(), rows: Arc::new(flat.rows("", &[])), ticks: Arc::new(Ticks::default()) };
        let labels = Labels::default();
        let open: Vec<String> = Vec::new();
        let shortcuts: Vec<String> = Vec::new();
        let model = Model {
            open: &open,
            selected: Some("Alpha"),
            dragging_keyword: None,
            dragging_photos: None,
            reveal: None,
            has_selection: false,
            default_parent: None,
            shortcuts: &shortcuts,
            folded: false,
        };
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(360.0, 600.0));
        let pass = |time: f64, extra: Vec<egui::Event>, host: &mut FakeHost| -> Vec<Action> {
            let mut input = egui::RawInput { screen_rect: Some(screen), time: Some(time), ..Default::default() };
            input.events.extend(extra);
            let mut actions = Vec::new();
            let mut output = ctx.run_ui(input, |ui| {
                actions.extend(panel_view(ui, &model, host, &labels).actions);
            });
            output.textures_delta.clear();
            actions
        };

        let _ = pass(0.0, Vec::new(), &mut host);
        let rects = crate::registry::take_registry(&ctx);
        let rect = |name: &str| rects.iter().rev().find(|(id, _)| id == name).map(|(_, r)| *r).expect(name);
        let beta = rect("keywordRow:Beta").center();
        let gamma = rect("keywordRow:Gamma").center();

        let cmd = egui::Modifiers { command: true, ..egui::Modifiers::NONE };
        let _ = pass(
            0.1,
            vec![
                egui::Event::ModifiersChanged(cmd),
                egui::Event::PointerMoved(beta),
                egui::Event::PointerButton { pos: beta, button: egui::PointerButton::Primary, pressed: true, modifiers: cmd },
            ],
            &mut host,
        );
        let actions = pass(
            0.2,
            vec![egui::Event::PointerButton { pos: beta, button: egui::PointerButton::Primary, pressed: false, modifiers: cmd }],
            &mut host,
        );
        assert!(!actions.iter().any(|a| matches!(a, Action::Select(_))), "Cmd-click must not run the single-row Select: {actions:?}");
        assert_eq!(
            list_picks(&ctx),
            BTreeSet::from(["Alpha".to_string(), "Beta".to_string()]),
            "Cmd-click seeds from the active row and keeps the toggle pick after the panel pass"
        );
        let _ = pass(0.3, vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)], &mut host);
        assert_eq!(list_picks(&ctx), BTreeSet::from(["Alpha".to_string(), "Beta".to_string()]), "picks survive the next pass");

        let shift = egui::Modifiers { shift: true, ..egui::Modifiers::NONE };
        let _ = pass(
            0.4,
            vec![
                egui::Event::ModifiersChanged(shift),
                egui::Event::PointerMoved(gamma),
                egui::Event::PointerButton { pos: gamma, button: egui::PointerButton::Primary, pressed: true, modifiers: shift },
            ],
            &mut host,
        );
        let actions = pass(
            0.5,
            vec![egui::Event::PointerButton { pos: gamma, button: egui::PointerButton::Primary, pressed: false, modifiers: shift }],
            &mut host,
        );
        assert!(!actions.iter().any(|a| matches!(a, Action::Select(_))), "Shift-click must not run the single-row Select: {actions:?}");
        assert_eq!(
            list_picks(&ctx),
            BTreeSet::from(["Beta".to_string(), "Gamma".to_string()]),
            "Shift-click selects the visible range from the last anchor"
        );
        let _ = pass(0.6, vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)], &mut host);
        assert_eq!(list_picks(&ctx), BTreeSet::from(["Beta".to_string(), "Gamma".to_string()]), "picks survive teardown");
    }
}
