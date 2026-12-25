//! Shared sidebar list/tree engine on the Craft SDK collection, menu and stack primitives.
use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{Hash as _, Hasher as _};
use std::sync::{Arc, LazyLock};

use craft::behavior::{ColumnKey, ColumnWidth, DisplayOrder, IconId, ItemSource, PartKey, Selection, SizeHint};
use craft::ui::contract::overlay::Anchor;
use craft::ui::contract::{
    ActivateOn, Bind, CollectionEvent, CollectionResponse, ColumnAlign, ColumnSpec, ListDrag, Pad, Props as _, SelectMode, Show as _,
    ShowCollection as _, ShowContainer as _,
};
use craft::ui::display::Divider;
use craft::ui::layout_components::Stack;
use craft::ui::list::{List, ListRow, ThumbSize, TreeIndent, TreeLeaves};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::primitives::IconSpec;
use craft::ui::runtime::env::{Env, ThemeScope, with_env};
use craft::ui::style::{StyleCx, TypeRole};
use egui::{Pos2, Rect, pos2, vec2};
use lightcraft_workspace_api::sidebar::albums::ClickMods;
use lightcraft_workspace_api::sidebar::{
    AlbumDrag, COLLAPSE_NAME, EXPAND_NAME, INDENT_STEP, REVEAL_RECT, ROW_HEIGHT, SCROLL_TO_ROW, Said, SideEvent, SideRole, SideRow, SideSpec, newest,
    step_for,
};

use crate::{
    labels::Labels,
    registry::{carrying, register, register_response},
    theme::{ThemeKind, Tokens, current, framework_theme},
};

/// The localized templates rows need beyond their already translated labels.
pub const KEYS: &[&str] = &[EXPAND_NAME, COLLAPSE_NAME, "{label}, {n} photos"];

/// What a disclosure triangle is called in the UI language.
pub fn disclosure_name(labels: &Labels, open: bool, name: &str) -> String {
    lightcraft_workspace_api::sidebar::disclosure_name(open, name, labels.text(EXPAND_NAME), labels.text(COLLAPSE_NAME))
}

/// Whether a layout is being measured or sized rather than shown: nothing is registered, run or
/// opened then.
pub fn measuring(ui: &egui::Ui) -> bool {
    ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx())
}

// ------------------------------------------------------------------------------ tree state

fn inside_key(key: egui::Id) -> egui::Id {
    key.with("inside")
}

fn say(ui: &egui::Ui, key: egui::Id, open: bool, with_inside: bool) {
    ui.data_mut(|d| {
        let now = d.get_temp_mut_or_default::<u64>(egui::Id::unique("tree-said"));
        *now += 1;
        let said = Said { open, at: *now };
        d.insert_temp(key, said);
        if with_inside {
            d.insert_temp(inside_key(key), said);
        }
    });
}

/// Whether the tree row `key` is open: the last thing said of it or of a row above it, else
/// `default`.
pub fn tree_open(ui: &egui::Ui, key: egui::Id, default: bool, above: Option<Said>) -> bool {
    tree_open_at(ui.ctx(), key, default, above)
}

/// The same state read without a drawing UI.
pub fn tree_open_at(ctx: &egui::Context, key: egui::Id, default: bool, above: Option<Said>) -> bool {
    newest(ctx.data(|d| d.get_temp(key)), above).map_or(default, |s| s.open)
}

/// What holds for the rows inside the tree row `key`.
pub fn tree_inside(ui: &egui::Ui, key: egui::Id, above: Option<Said>) -> Option<Said> {
    tree_inside_at(ui.ctx(), key, above)
}

/// The same inherited state read without a drawing UI.
pub fn tree_inside_at(ctx: &egui::Context, key: egui::Id, above: Option<Said>) -> Option<Said> {
    newest(ctx.data(|d| d.get_temp(inside_key(key))), above)
}

/// Open or close the tree row `key` from now on.
pub fn set_tree_open(ui: &egui::Ui, key: egui::Id, open: bool) {
    say(ui, key, open, false);
}

/// Open or close the tree row `key` and, when `with_inside`, every row inside it.
pub fn set_tree_open_with(ui: &egui::Ui, key: egui::Id, open: bool, with_inside: bool) {
    say(ui, key, open, with_inside);
}

// ------------------------------------------------------------------------------ the list

const NAME: ColumnKey = ColumnKey::new("side-caption");
const COUNT: ColumnKey = ColumnKey::new("side-count");
const GAP: ColumnKey = ColumnKey::new("side-gap");
const GAP_PLAIN: f32 = 4.0;
const GAP_MARK: f32 = 16.0;
const MAX_NAME_NEED: f32 = 140.0;
const MIN_COUNT_WIDTH: f32 = 40.0;
const COUNT_EDGE_ROOM: f32 = 18.0;
const MIN_COUNT_NAME_ROOM: f32 = 36.0;
const NAME_GAP: f32 = 8.0;
const WINDOW_FROM: usize = 80;
const WINDOW_MARGIN: usize = 1;

fn scroll_target(ui: &egui::Ui) -> Option<String> {
    ui.data(|d| d.get_temp::<String>(egui::Id::unique(SCROLL_TO_ROW)))
}

fn library_row_scope(ctx: &egui::Context) -> ThemeScope {
    use craft::theme::{ColorToken, Contrast, Size, ThemeDef};
    static THEMES: LazyLock<[Option<Arc<ThemeDef>>; ThemeKind::ALL.len()]> = LazyLock::new(|| {
        ThemeKind::ALL.map(|kind| {
            let mut theme = (*framework_theme(kind)?).clone();
            let t = Tokens::for_kind(kind);
            let pins = if kind.is_dark() { &mut theme.pins.dark } else { &mut theme.pins.light };
            let (selected, selected_hover, ink) = library_selection(kind, &t);
            for (token, color) in
                [(ColorToken::StateSelected, selected), (ColorToken::StateSelectedHover, selected_hover), (ColorToken::TextOnSelected, ink)]
            {
                pins.refs.remove(&token);
                pins.colors.insert(token, color);
            }
            Some(Arc::new(theme))
        })
    });
    let scope = ThemeScope::new().density(Size::Comfortable);
    if StyleCx::with_root(ctx, |cx| cx.contrast() == Contrast::High) {
        return scope;
    }
    let theme = current(ctx).and_then(|kind| ThemeKind::ALL.iter().position(|&k| k == kind)).and_then(|at| THEMES[at].clone());
    match theme {
        Some(theme) => scope.theme(theme),
        None => scope,
    }
}

/// Reuse the app's light grid selection fill, with a slightly darker selected-hover state.
pub fn library_selection(kind: ThemeKind, t: &Tokens) -> (craft::theme::Rgba, craft::theme::Rgba, craft::theme::Rgba) {
    let (selected, hover) = if kind.is_dark() { (t.cell_selected, t.inset) } else { (t.cell_selected, t.cell_selected.lerp_to_gamma(t.text, 0.06)) };
    (selected.into(), hover.into(), t.text.into())
}

fn label_lead(style: &StyleCx<'_>, disclosure: bool, icon: bool) -> f32 {
    let control = style.control();
    control.pad_x + if disclosure { control.icon } else { 0.0 } + if icon { control.icon + control.gap } else { 0.0 }
}

/// The leading edge of a top-level icon label in a Library tree.
pub fn tree_label_lead(ctx: &egui::Context) -> f32 {
    StyleCx::with_root_scoped(ctx, &library_row_scope(ctx), |style| label_lead(style, true, true))
}

/// Align a Compact section disclosure with a Comfortable source-row disclosure.
pub fn heading_gutter(ui: &egui::Ui) -> f32 {
    let center = |style: &StyleCx<'_>| {
        let c = style.control();
        c.pad_x + 0.5 * c.icon
    };
    let env = Env::of(ui);
    let heading = center(&StyleCx::of_env(ui.ctx(), &env));
    let list = StyleCx::with_root_scoped(ui.ctx(), &library_row_scope(ui.ctx()), center);
    (list - heading).max(0.0)
}

/// How tall the list row of a section's heading is.
pub fn heading_height(ui: &egui::Ui) -> f32 {
    ListRow::row_height(&StyleCx::of_env(ui.ctx(), &Env::of(ui)), ThumbSize::None, false)
}

/// Width of a count column after SDK cell padding.
pub fn count_width(style: &StyleCx<'_>, texts: impl IntoIterator<Item = (String, Option<TypeRole>)>) -> f32 {
    let mut seen = std::collections::HashSet::new();
    let ink = texts
        .into_iter()
        .filter(|value| seen.insert(value.clone()))
        .map(|(text, role)| match role {
            Some(role) => style.text_width(role, &text),
            None => style.text_width(TypeRole::Body, &text).max(style.text_width(TypeRole::BodyStrong, &text)),
        })
        .fold(0.0, f32::max);
    (ink.ceil() + 2.0 * style.control().pad_x).max(MIN_COUNT_WIDTH)
}

/// Retain the largest section's trailing slots for the next layout pass.
pub fn note_count_room(ui: &egui::Ui, width: f32) {
    ui.data_mut(|d| {
        let room = d.get_temp_mut_or_insert_with::<f32>(egui::Id::unique("left-count-room"), || 0.0);
        *room = room.max(width);
    });
}

/// How wide the sidebar's content needs to be, from the deepest row of the last frame.
pub fn content_width(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(egui::Id::unique("left-content-width"))).unwrap_or(0.0)
}

fn note_steps(ui: &egui::Ui, steps: usize) {
    ui.data_mut(|d| {
        let m = d.get_temp_mut_or_insert_with::<usize>(egui::Id::unique("left-deepest-steps"), || 0);
        *m = (*m).max(steps);
    });
}

/// The step a level is drawn with this frame.
pub fn indent_step(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(egui::Id::unique("left-indent-step"))).unwrap_or(INDENT_STEP)
}

fn indent_x(ctx: &egui::Context, steps: usize) -> f32 {
    steps as f32 * indent_step(ctx)
}

/// Called once a frame after the lists: the step the deepest row leaves room for, and the width
/// it asks for, become next frame's.
pub fn settle_layout(ctx: &egui::Context, panel: f32) -> bool {
    let deepest = ctx.data_mut(|d| d.remove_temp::<usize>(egui::Id::unique("left-deepest-steps"))).unwrap_or(0);
    let lead = tree_label_lead(ctx);
    let count_room = ctx.data_mut(|d| d.remove_temp::<f32>(egui::Id::unique("left-count-room"))).unwrap_or(0.0);
    let step = step_for(panel, deepest, lead, count_room);
    let step_changed = (step - indent_step(ctx)).abs() > 0.01;
    if step_changed {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("left-indent-step"), step));
    }
    let wide = (deepest as f32 * step + lead + MAX_NAME_NEED + count_room).max(panel);
    let width_changed = (wide - content_width(ctx)).abs() > 0.5;
    if width_changed {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("left-content-width"), wide));
    }
    if step_changed || width_changed {
        ctx.request_repaint();
    }
    step_changed || width_changed
}

fn type_role(role: SideRole) -> TypeRole {
    match role {
        SideRole::Body => TypeRole::Body,
        SideRole::BodyStrong => TypeRole::BodyStrong,
        SideRole::Title => TypeRole::Title,
    }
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

/// What a row's count column shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Counts {
    shown: bool,
    column: bool,
    tree: bool,
}

impl Counts {
    fn text(self, item: &SideRow) -> Option<String> {
        item.note.clone().or_else(|| item.count.filter(|_| self.shown).map(|n| n.to_string()))
    }
}

fn steps_of(item: &SideRow) -> usize {
    craft::ui::list::tree_steps(item.depth, item.group)
}

struct Pinned {
    cells: Vec<(ColumnKey, Rect)>,
    label: String,
    cut: bool,
    label_rect: Rect,
    count: Option<Rect>,
    dot: Option<Rect>,
}

impl Pinned {
    fn of(style: &StyleCx<'_>, rect: Rect, cells: &[(ColumnKey, Rect)], item: &SideRow, counts: Counts) -> Self {
        let ctx = style.frame_ctx();
        let measure = |text: &str| style.text_width(type_role(item.label_role()), text);
        let disclosure = item.group || (counts.tree && item.depth == 0);
        let indent = if counts.tree { indent_x(ctx, steps_of(item)) } else { 0.0 };
        let lead = label_lead(style, disclosure, item.icon.is_some()) + indent;
        let count_text = counts.text(item);
        let name_at = cells.iter().position(|(column, _)| *column == NAME);
        let count_at = cells.iter().position(|(column, _)| *column == COUNT);
        let gap_at = cells.iter().position(|(column, _)| *column == GAP);
        let Some(name_cell) = name_at.and_then(|at| cells.get(at)).map(|(_, rect)| *rect) else {
            return Pinned { cells: cells.to_vec(), label: item.label.clone(), cut: false, label_rect: rect, count: None, dot: None };
        };
        let name_w = measure(&item.label);
        let mark_w = if item.mark.is_some() { GAP_MARK } else { 0.0 };
        let label_left = name_cell.left() + lead;
        let visible = super::sections::visible_right_of(ctx);
        let pinned = (counts.column && rect.right() > visible + 0.5).then(|| {
            let text = count_text.as_deref().map_or(0.0, measure);
            let after_name = label_left + name_w.min(MIN_COUNT_NAME_ROOM) + NAME_GAP + mark_w + text + COUNT_EDGE_ROOM;
            if after_name > visible && (count_text.is_some() || mark_w > 0.0) {
                (after_name - COUNT_EDGE_ROOM - text).max(visible + 4.0 + mark_w)
            } else {
                visible - COUNT_EDGE_ROOM - text
            }
        });
        let mut cells = cells.to_vec();
        let mut label = item.label.clone();
        let mut cut = false;
        let mut drawn = name_w;
        if let Some(count_left) = pinned {
            let room = (count_left - mark_w - NAME_GAP - label_left).max(0.0);
            if name_w > room {
                label = elide_head(&item.label, room, measure);
                cut = true;
            }
            drawn = measure(&label).min(room);
            if let Some(at) = gap_at {
                let width = cells[at].1.width();
                cells[at].1 = Rect::from_center_size(pos2(count_left - mark_w / 2.0, rect.center().y), vec2(width, rect.height()));
            }
            if let (Some(at), Some(text)) = (count_at, count_text.as_deref()) {
                let width = measure(text);
                let pad = style.control().pad_x;
                let (left, right) = (count_left - pad, count_left + width + pad);
                cells[at].1 = Rect::from_min_max(pos2(left, rect.top()), pos2(right, rect.bottom()));
            }
        }
        let count = count_at.and_then(|at| match pinned {
            Some(count_left) => {
                let width = count_text.as_deref().map_or(0.0, measure);
                count_text.as_ref().map(|_| Rect::from_x_y_ranges(count_left..=(count_left + width), rect.y_range()))
            }
            None => Some(cells[at].1),
        });
        let dot = item.mark.map(|mark| {
            let x = pinned.map_or_else(
                || gap_at.map_or_else(|| count.map_or(rect.right() - 18.0, |count| count.left() - 6.0), |at| cells[at].1.center().x),
                |count_left| count_left - mark_w / 2.0,
            );
            let _ = mark;
            Rect::from_center_size(pos2(x, rect.center().y), vec2(8.0, 8.0))
        });
        let label_rect = Rect::from_min_size(name_cell.min, vec2((lead + drawn).min(name_cell.width()), name_cell.height()));
        Pinned { cells, label, cut, label_rect, count, dot }
    }
}

struct SideRows {
    rows: Vec<SideRow>,
    index: HashMap<String, usize>,
    stamp: u64,
}

impl SideRows {
    fn new(rows: Vec<SideRow>) -> Self {
        let index = rows.iter().enumerate().map(|(at, row)| (row.key.clone(), at)).collect();
        let mut hasher = std::hash::DefaultHasher::new();
        rows.hash(&mut hasher);
        SideRows { rows, index, stamp: hasher.finish() }
    }
}

impl DisplayOrder<String> for SideRows {
    fn len(&self) -> usize {
        self.rows.len()
    }
    fn key(&self, at: usize) -> String {
        self.rows[at].key.clone()
    }
    fn index_of(&self, key: &String) -> Option<usize> {
        self.index.get(key).copied()
    }
    fn depth(&self, at: usize) -> usize {
        self.rows[at].depth
    }
    fn has_children(&self, at: usize) -> bool {
        self.rows[at].group
    }
    fn open(&self, at: usize) -> bool {
        self.rows[at].open
    }
    fn enabled(&self, _: usize) -> bool {
        true
    }
    fn text(&self, at: usize) -> Option<Cow<'_, str>> {
        Some(Cow::Borrowed(&self.rows[at].label))
    }
    fn revision(&self) -> Option<u64> {
        Some(self.stamp)
    }
}

impl ItemSource<String> for SideRows {
    fn size_hint(&self, at: usize) -> SizeHint {
        if self.rows[at].register && self.rows[at].detail.is_none() { SizeHint::Height(ROW_HEIGHT) } else { SizeHint::Auto }
    }
}

/// A row the list showed: where, and where its parts are.
#[derive(Clone, Debug)]
pub struct SideShown {
    pub key: String,
    pub rect: Rect,
    pub count: Option<Rect>,
}

/// What a sidebar list reports.
#[derive(Default)]
pub struct SideOutput {
    pub shown: Vec<SideShown>,
    pub events: Vec<SideEvent>,
    /// The list's own response, which a menu hangs from.
    pub response: Option<egui::Response>,
}

/// Compatibility name kept for the unmigrated sidebar sections.
pub type SideOut = SideOutput;

impl SideOutput {
    /// The rect of the row `key`, if it was built this frame.
    pub fn rect_of(&self, key: &str) -> Option<Rect> {
        self.shown.iter().find(|row| row.key == key).map(|row| row.rect)
    }
}

/// The click modifiers of this pass (Cmd/Ctrl and Shift).
pub fn click_mods(ui: &egui::Ui) -> ClickMods {
    ui.input(|i| ClickMods { command: i.modifiers.command, shift: i.modifiers.shift })
}

/// A sidebar list on the framework's collection.
pub fn side_list(ui: &mut egui::Ui, spec: SideSpec<'_>, rows: Vec<SideRow>, labels: &Labels) -> SideOutput {
    side_list_picked(ui, spec, rows, labels, &[])
}

/// [`side_list`] with extra rows shown as selected (sidebar multi-selection).
pub fn side_list_picked(ui: &mut egui::Ui, spec: SideSpec<'_>, rows: Vec<SideRow>, labels: &Labels, picked: &[String]) -> SideOutput {
    if craft::ui::runtime::measure::active(ui.ctx()) && !ui.is_sizing_pass() {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
        side_list_in(&mut child, spec, rows, labels, picked)
    } else {
        side_list_in(ui, spec, rows, labels, picked)
    }
}

fn window(ui: &egui::Ui, total: usize, top: f32, height: f32, reveal: Option<usize>) -> std::ops::Range<usize> {
    let view = ui.clip_rect();
    let first = ((view.top() - top) / height).floor().max(0.0) as usize;
    let last = ((view.bottom() - top) / height).ceil().max(0.0) as usize;
    let mut from = first.min(total);
    let mut to = (last + WINDOW_MARGIN).min(total);
    if let Some(at) = reveal.filter(|at| *at < total) {
        from = from.min(at.saturating_sub(2));
        to = to.max((at + 3).min(total));
    }
    from..to.max(from)
}

/// How tall a list's rows are.
pub fn row_height(ui: &egui::Ui, salt: &str) -> f32 {
    ui.data(|d| d.get_temp::<f32>(egui::Id::unique(("side-row-height", salt.to_owned())))).unwrap_or(ROW_HEIGHT).max(1.0)
}

/// Remember the height of the first row a list showed.
pub fn note_row_height(ui: &egui::Ui, salt: &str, height: f32) {
    ui.data_mut(|d| d.insert_temp(egui::Id::unique(("side-row-height", salt.to_owned())), height));
}

/// The rows of a long list to build this pass, plus the space above and below.
pub fn rows_in_view(ui: &egui::Ui, total: usize, height: f32, reveal: Option<usize>) -> (std::ops::Range<usize>, f32, f32) {
    if total <= WINDOW_FROM {
        return (0..total, 0.0, 0.0);
    }
    let built = window(ui, total, ui.cursor().top(), height, reveal);
    (built.clone(), built.start as f32 * height, (total - built.end) as f32 * height)
}

fn built_rows(ui: &egui::Ui, rows: Vec<SideRow>, salt: &str, want: Option<&String>) -> (Vec<SideRow>, f32, f32) {
    let total = rows.len();
    let height = row_height(ui, salt);
    let top = ui.cursor().top();
    let reveal = want.and_then(|want| rows.iter().position(|row| row.id.to_lowercase() == *want));
    let (built, above, below) = rows_in_view(ui, total, height, reveal);
    let shown: Vec<SideRow> = rows[built.clone()].to_vec();
    let (left, width) = (ui.cursor().left(), ui.available_width());
    for (at, row) in rows.iter().enumerate().filter(|(at, row)| !built.contains(at) && row.register) {
        register(ui, format!("source:{}", row.id), Rect::from_min_size(pos2(left, top + at as f32 * height), vec2(width, height)));
    }
    (shown, above, below)
}

fn list_row(item: &SideRow, pinned: &Pinned, tree: bool, show_counts: bool, labels: &Labels) -> ListRow<'static> {
    let mut row = ListRow::new(pinned.label.clone()).cells(&pinned.cells);
    if let Some(icon) = item.icon {
        row = row.icon(IconSpec::svg(IconId::new(icon)));
    }
    if tree {
        row = row.depth(item.depth);
    }
    if item.strong {
        row = row.strong(true).role(type_role(item.label_role()));
    }
    if let Some(detail) = &item.detail {
        row = row.detail(detail.clone());
    }
    let name = item.spoken.clone().unwrap_or_else(|| item.label.clone());
    row = match item.count {
        Some(n) => row.accessible_name(labels.format("{label}, {n} photos", &[("label", name), ("n", n.to_string())])),
        None => row.accessible_name(name),
    };
    if item.group {
        row = row.group(item.open);
    }
    if let Some(note) = &item.note {
        row = row.cell(COUNT, note.clone());
    } else if show_counts && let Some(n) = item.count {
        row = row.cell(COUNT, n.to_string()).cell_muted(COUNT);
    }
    row
}

fn side_list_in(ui: &mut egui::Ui, spec: SideSpec<'_>, rows: Vec<SideRow>, labels: &Labels, picked: &[String]) -> SideOutput {
    if spec.tree {
        let step = indent_step(ui.ctx());
        with_env(
            ui,
            |env| {
                env.values.set(TreeIndent::new(step));
            },
            move |ui| side_list_rows(ui, spec, rows, labels, picked),
        )
    } else {
        side_list_rows(ui, spec, rows, labels, picked)
    }
}

fn is_picked(key: &str, selected: Option<&str>, picked: &[String]) -> bool {
    selected == Some(key) || picked.iter().any(|item| item == key)
}

fn side_list_rows(ui: &mut egui::Ui, spec: SideSpec<'_>, rows: Vec<SideRow>, labels: &Labels, picked: &[String]) -> SideOutput {
    if rows.is_empty() {
        return SideOutput::default();
    }
    let SideSpec { salt, build_all, tree, .. } = spec;
    let want = scroll_target(ui);
    let (mut rows, above, below) = if !build_all && rows.len() > WINDOW_FROM { built_rows(ui, rows, salt, want.as_ref()) } else { (rows, 0.0, 0.0) };
    for row in rows.iter_mut().filter(|row| row.register && is_picked(&row.key, spec.selected, picked)) {
        row.strong = true;
    }
    if tree && let Some(deepest) = rows.iter().map(steps_of).max() {
        note_steps(ui, deepest);
    }
    let source = SideRows::new(rows);
    if above > 0.0 {
        ui.add_space(above);
    }
    let draw = |ui: &mut egui::Ui| show_side_list(ui, &spec, &source, labels, picked);
    let out = if source.rows.iter().any(|row| row.register) {
        let origin = ui.cursor().min;
        let width = ui.available_width();
        let rows_high = source.rows.len() as f32 * ROW_HEIGHT;
        let out = library_rows(ui, salt, vec2(width, rows_high), draw).unwrap_or_default();
        if !measuring(ui)
            && let Some(at) = want.and_then(|want| source.rows.iter().position(|row| row.id.to_lowercase() == want))
        {
            let row = out
                .rect_of(&source.rows[at].key)
                .unwrap_or_else(|| Rect::from_min_size(origin + vec2(0.0, at as f32 * ROW_HEIGHT), vec2(width, ROW_HEIGHT)));
            ui.data_mut(|d| d.insert_temp(egui::Id::unique(REVEAL_RECT), Some(row)));
        }
        out
    } else {
        draw(ui)
    };
    if below > 0.0 {
        ui.add_space(below);
    }
    out
}

/// Install the Library density and row palette without creating another input or AX owner.
pub fn library_rows<R>(ui: &mut egui::Ui, salt: &str, size: egui::Vec2, mut draw: impl FnMut(&mut egui::Ui) -> R) -> Option<R> {
    let scope = library_row_scope(ui.ctx());
    let mut out = None;
    let rect = Rect::from_min_size(ui.cursor().min, size);
    Stack::new().id_salt(("sidebar-row-theme", salt)).pad(Pad::None).theme(scope).show_at_taking_room(ui, rect, |ui, _| {
        let shown = draw(ui);
        if !measuring(ui) {
            out = Some(shown);
        }
    });
    out
}

fn show_side_list(ui: &mut egui::Ui, spec: &SideSpec<'_>, source: &SideRows, labels: &Labels, picked: &[String]) -> SideOutput {
    let SideSpec { salt, name, selected, show_counts, tree, focus_on_press, section_drag, album_drag, .. } = *spec;
    let has_notes = source.rows.iter().any(|row| row.note.is_some());
    let has_marks = source.rows.iter().any(|row| row.mark.is_some());
    let ctx = ui.ctx().clone();
    let env = Env::of(ui);
    let style = StyleCx::of_env(&ctx, &env);
    const DISCLOSURE: PartKey = PartKey::new("disclosure");
    let mut columns = vec![ColumnSpec::new(NAME, "", ColumnWidth::fill(1.0))];
    let counts = Counts { shown: show_counts, column: show_counts || has_notes, tree };
    let gap = if has_marks { GAP_MARK } else { GAP_PLAIN };
    let width = if counts.column {
        let width = count_width(
            &style,
            source.rows.iter().filter_map(|item| counts.text(item).map(|text| (text, (!item.register).then(|| type_role(item.label_role()))))),
        );
        columns.push(ColumnSpec::new(GAP, "", ColumnWidth::Fixed(gap)));
        columns.push(ColumnSpec::new(COUNT, "", ColumnWidth::Fixed(width)).align(ColumnAlign::End));
        width + gap
    } else {
        0.0
    };
    if source.rows.iter().any(|row| row.register) {
        note_count_room(ui, width);
    }
    let mut items: Vec<String> = picked.to_vec();
    if let Some(key) = selected
        && !items.iter().any(|item| item == key)
    {
        items.push(key.to_owned());
    }
    let lead = selected.map(str::to_owned).or_else(|| items.first().cloned());
    let mut chosen = if items.is_empty() { Selection::default() } else { Selection::new(items, lead.clone(), lead) };
    let mut list = List::<String>::new(name.to_owned())
        .id_salt(("left-list", salt))
        .header(false)
        .natural_height(true)
        .select(SelectMode::Single)
        .activate(ActivateOn::Click)
        .selection(Bind::bound(&mut chosen))
        .columns(columns)
        .focus_on_press(focus_on_press)
        .enabled(ui.is_enabled());
    if tree {
        list = list.tree(true).tree_leaves(TreeLeaves::Aligned);
    }
    if let Some(drag) = section_drag {
        list = list.drag_payload(move |_drag: &ListDrag<String>| Some(drag));
    }
    if album_drag {
        list = list.drag_payload(|drag: &ListDrag<String>| drag.grabbed.rsplit(':').next().and_then(|id| id.parse::<u64>().ok()).map(AlbumDrag));
    }
    let out = list.show_items(ui, source, &mut |key, icx| {
        let item = &source.rows[source.index[key]];
        let pinned = Pinned::of(&style, icx.rect, icx.cells(), item, counts);
        if item.group {
            icx.part_opener(DISCLOSURE);
        }
        if pinned.cut || item.tip.is_some() {
            let (full, cut, tip) = (item.label.clone(), pinned.cut, item.tip.clone());
            icx.tip(move |ui| {
                if cut {
                    ui.label(full);
                }
                if let Some(tip) = &tip {
                    ui.label(tip.as_str());
                }
            });
        }
        list_row(item, &pinned, tree, show_counts, labels)
    });
    let live = !measuring(ui) && ui.is_enabled() && ui.is_visible() && out.response.enabled();
    if !live {
        return SideOutput::default();
    }
    if let Some(first) = out.shown.first() {
        note_row_height(ui, salt, first.rect.height());
    }
    let shown = list_shown(ui, &out, source, selected, picked, counts, &style);
    let mut events = list_events(&out, source);
    let secondary = ui.input(|i| if i.pointer.button_clicked(egui::PointerButton::Secondary) { i.pointer.interact_pos() } else { None });
    if let Some(at) = secondary {
        for row in out.shown.iter().filter(|row| row.openers.iter().any(|(_, response)| response.rect.contains(at))) {
            if !events.iter().any(|event| matches!(event, SideEvent::Menu { key, .. } if *key == row.key)) {
                events.push(SideEvent::Menu { key: row.key.clone(), at: [at.x, at.y] });
            }
        }
    }
    SideOutput { shown, events, response: Some(out.response.clone()) }
}

fn list_shown<E>(
    ui: &mut egui::Ui,
    out: &CollectionResponse<String, E>,
    source: &SideRows,
    selected: Option<&str>,
    picked: &[String],
    counts: Counts,
    style: &StyleCx<'_>,
) -> Vec<SideShown> {
    let mut shown = Vec::new();
    for row in &out.shown {
        let item = &source.rows[source.index[&row.key]];
        let pinned = Pinned::of(style, row.rect, &row.cells, item, counts);
        if item.register {
            register_row(ui, item, row.rect, &pinned, is_picked(&item.key, selected, picked));
        }
        if let Some(toggle) = &item.toggle {
            for (_, response) in &row.openers {
                register_response(toggle.clone(), response.rect, response);
            }
        }
        shown.push(SideShown { key: row.key.clone(), rect: row.rect, count: pinned.count });
    }
    shown
}

fn register_row(ui: &egui::Ui, item: &SideRow, rect: Rect, pinned: &Pinned, chosen: bool) {
    let id = &item.id;
    let mut clip = ui.clip_rect();
    clip.max.x = clip.max.x.min(super::sections::visible_right(ui));
    let visible = rect.intersect(clip);
    let visible = if visible.is_positive() { visible } else { rect };
    register(ui, format!("source:{id}"), visible);
    if chosen {
        register(ui, format!("highlight:{id}"), visible);
    }
    register(ui, format!("label:{id}"), pinned.label_rect);
    if item.count.is_some()
        && let Some(count) = pinned.count
    {
        register(ui, format!("count:{id}"), count);
    }
    if let (Some(mark), Some(dot)) = (item.mark, pinned.dot) {
        let color = egui::Color32::from_rgba_premultiplied(mark[0], mark[1], mark[2], mark[3]);
        ui.painter().circle_filled(dot.center(), 4.0, color);
        register(ui, format!("labelMark:{id}"), dot);
    }
}

fn list_events<E>(out: &CollectionResponse<String, E>, source: &SideRows) -> Vec<SideEvent> {
    let known = |key: &String| source.index.contains_key(key);
    let mut events = Vec::new();
    for event in &out.events {
        match event {
            CollectionEvent::Open(change) if known(&change.key) && source.rows[source.index[&change.key]].group => {
                events.push(SideEvent::Open { key: change.key.clone(), open: change.open });
            }
            CollectionEvent::Activate(key) if known(key) => events.push(SideEvent::Activate(key.clone())),
            CollectionEvent::ContextMenu(request) if known(&request.key) => {
                events.push(SideEvent::Menu { key: request.key.clone(), at: [request.at.x, request.at.y] });
            }
            _ => {}
        }
    }
    events
}

// ------------------------------------------------------------------------------ menus

/// Where a row's menu hangs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuAt {
    Point(Pos2),
    Rect(Rect),
}

/// The menu a sidebar row asked for, remembered until it closes.
pub fn host_menu(
    ui: &mut egui::Ui,
    slot: &str,
    name: &str,
    response: Option<&egui::Response>,
    request: Option<(String, MenuAt)>,
    mut body: impl FnMut(&mut egui::Ui, &str),
) {
    if measuring(ui) {
        return;
    }
    let stored = egui::Id::unique(("left-menu-target", slot.to_owned()));
    if let Some(request) = request.filter(|_| ui.is_enabled() && !carrying(ui.ctx())) {
        ui.data_mut(|d| d.insert_temp(stored, request));
    }
    let Some((key, at)) = ui.data(|d| d.get_temp::<(String, MenuAt)>(stored)) else { return };
    let Some(response) = response else {
        ui.data_mut(|d| d.remove::<(String, MenuAt)>(stored));
        return;
    };
    let anchor = match at {
        MenuAt::Point(point) => Anchor::Point(point),
        MenuAt::Rect(rect) => Anchor::Rect(rect),
    };
    let mut open = true;
    let shown = Menu::context(name.to_owned(), response)
        .id_salt(("left-menu", slot))
        .anchor(anchor)
        .open(Bind::bound(&mut open))
        .show(ui, |ui, _| body(ui, &key));
    if shown.output.closed.is_some() || !open {
        ui.data_mut(|d| d.remove::<(String, MenuAt)>(stored));
    }
}

/// A row of a menu.
pub struct Entry<'a> {
    salt: &'a str,
    label: &'a str,
    enabled: bool,
    widget: Option<String>,
    tip: Option<&'a str>,
    checked: Option<bool>,
}

pub fn entry<'a>(salt: &'a str, label: &'a str) -> Entry<'a> {
    Entry { salt, label, enabled: true, widget: None, tip: None, checked: None }
}

impl<'a> Entry<'a> {
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }

    pub fn widget(mut self, name: impl Into<String>) -> Self {
        self.widget = Some(name.into());
        self
    }

    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = Some(tip);
        self
    }

    pub fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }

    pub fn show(self, ui: &mut egui::Ui) -> bool {
        let live = !measuring(ui);
        let mut item = MenuItem::new(self.label.to_owned()).id_salt(("left-menu-item", self.salt, self.label)).enabled(self.enabled);
        if let Some(on) = self.checked {
            item = item.check(on);
        }
        if let Some(tip) = self.tip {
            item = item.tooltip(tip.to_owned());
        }
        let shown = item.show(ui);
        if live && let Some(widget) = self.widget {
            register_response(widget, shown.response.rect, &shown.response);
        }
        live && self.enabled && shown.ran
    }
}

/// A rule between groups of a menu's rows.
pub fn rule(ui: &mut egui::Ui) {
    Divider::horizontal().show(ui);
}

/// A row that opens a submenu with the rows `body` shows.
pub fn submenu(
    ui: &mut egui::Ui,
    label: &str,
    widget: Option<&str>,
    enabled: bool,
    body: impl FnMut(&mut egui::Ui, &mut craft::ui::contract::BodyCx<'_>),
) {
    let head = Menu::submenu_row_enabled(ui, label.to_owned(), enabled, body);
    if !measuring(ui)
        && let Some(widget) = widget
    {
        register_response(widget.to_owned(), head.response.rect, &head.response);
    }
}
