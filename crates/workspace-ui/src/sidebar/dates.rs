//! By Date tree on the framework's virtualized collection lifecycle.
use std::borrow::Cow;
use std::collections::HashMap;

use craft::behavior::{DisplayOrder, ItemSource, PartKey, Selection, SizeHint};
use craft::ui::contract::{ActivateOn, Bind, ColumnAlign, ColumnSpec, Props as _, SelectMode, ShowCollection as _};
use craft::ui::list::{List, ListRow};
use craft::ui::primitives::IconSpec;
use craft::ui::runtime::env::Env;
use craft::ui::style::StyleCx;
use lightcraft_workspace_api::sidebar::{DateGroup, DateSnapshot, ROW_HEIGHT, Said};

use crate::{labels::Labels, registry::register, registry::register_response};

use super::rows::{
    count_width, library_rows, note_count_room, note_row_height, row_height, rows_in_view, set_tree_open_with, tree_inside, tree_open,
};
use super::sections::visible_right;

pub const KEYS: &[&str] = &["By Date"];

/// The id of the open state of the By Date row `key`.
pub fn date_open_id(key: &str) -> egui::Id {
    egui::Id::unique(("date-open", key.to_owned()))
}

/// What one By Date pass emits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DateOutput {
    pub activate: Option<String>,
}

/// Draw the By Date tree, on the framework's collection lifecycle.
pub fn date_tree(ui: &mut egui::Ui, snapshot: &DateSnapshot, show_counts: bool, labels: &Labels, date_label: impl Fn(&str) -> String) -> DateOutput {
    if craft::ui::runtime::measure::active(ui.ctx()) && !ui.is_sizing_pass() {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
        sdk_date_rows(&mut child, snapshot, show_counts, labels, &date_label)
    } else {
        sdk_date_rows(ui, snapshot, show_counts, labels, &date_label)
    }
}

#[derive(Hash)]
struct DateItem {
    key: String,
    label: String,
    count: usize,
    depth: usize,
    group: bool,
    open: bool,
}

struct DateItems {
    shown: Vec<DateItem>,
    index: HashMap<String, usize>,
    stamp: u64,
}

impl DisplayOrder<String> for DateItems {
    fn len(&self) -> usize {
        self.shown.len()
    }
    fn key(&self, at: usize) -> String {
        self.shown[at].key.clone()
    }
    fn index_of(&self, key: &String) -> Option<usize> {
        self.index.get(key).copied()
    }
    fn depth(&self, at: usize) -> usize {
        self.shown[at].depth
    }
    fn has_children(&self, at: usize) -> bool {
        self.shown[at].group
    }
    fn open(&self, at: usize) -> bool {
        self.shown[at].open
    }
    fn text(&self, at: usize) -> Option<Cow<'_, str>> {
        Some(Cow::Borrowed(&self.shown[at].label))
    }
    fn revision(&self) -> Option<u64> {
        Some(self.stamp)
    }
}

impl ItemSource<String> for DateItems {
    fn size_hint(&self, _: usize) -> SizeHint {
        SizeHint::Height(ROW_HEIGHT)
    }
}

impl DateItems {
    fn of(shown: Vec<DateItem>) -> Self {
        use std::hash::{Hash as _, Hasher as _};
        let index = shown.iter().enumerate().map(|(at, row)| (row.key.clone(), at)).collect();
        let mut hasher = std::hash::DefaultHasher::new();
        shown.hash(&mut hasher);
        Self { shown, index, stamp: hasher.finish() }
    }

    fn windowed(mut self, built: std::ops::Range<usize>) -> Self {
        let shown = self.shown.drain(built).collect();
        Self::of(shown)
    }

    fn from_groups(ui: &egui::Ui, groups: &[DateGroup], date_label: &dyn Fn(&str) -> String) -> Self {
        let mut shown = Vec::new();
        let item = |key: &str, count: usize, depth: usize, above: Option<Said>| DateItem {
            key: key.into(),
            label: date_label(key),
            count,
            depth,
            group: key.len() < 10,
            open: tree_open(ui, date_open_id(key), false, above),
        };
        for group in groups {
            let year = item(&group.year, group.count, 0, None);
            let opened = year.open;
            let year_id = date_open_id(&group.year);
            shown.push(year);
            if !opened {
                continue;
            }
            let in_the_year = tree_inside(ui, year_id, None);
            for (month, count) in &group.months {
                let row = item(month, *count, 1, in_the_year);
                let opened = row.open;
                shown.push(row);
                if opened {
                    for (day, count) in group.days.iter().filter(|(day, _)| day.starts_with(month.as_str())) {
                        shown.push(item(day, *count, 2, None));
                    }
                }
            }
        }
        Self::of(shown)
    }
}

fn sdk_date_rows(ui: &mut egui::Ui, snapshot: &DateSnapshot, show_counts: bool, labels: &Labels, date_label: &dyn Fn(&str) -> String) -> DateOutput {
    use craft::behavior::{ColumnKey, ColumnWidth};
    use craft::ui::contract::CollectionEvent;
    const NAME: ColumnKey = ColumnKey::new("by-date-caption");
    const COUNT: ColumnKey = ColumnKey::new("by-date-count");
    const SALT: &str = "by-date";
    let all = DateItems::from_groups(ui, &snapshot.groups, date_label);
    if all.shown.is_empty() {
        return DateOutput::default();
    }
    let height = row_height(ui, SALT);
    let (built, above, below) = rows_in_view(ui, all.shown.len(), height, None);
    let (left, top) = (ui.cursor().left(), ui.cursor().top());
    let width = ui.available_width().min((visible_right(ui) - left).max(0.0));
    for (at, row) in all.shown.iter().enumerate().filter(|(at, _)| !built.contains(at)) {
        let place = egui::Rect::from_min_size(egui::pos2(left, top + at as f32 * height), egui::vec2(width, height));
        register(ui, format!("source:date:{}", row.key), place);
    }
    let source = all.windowed(built);
    let picked = snapshot.selected.as_deref();
    if above > 0.0 {
        ui.add_space(above);
    }
    if source.shown.is_empty() {
        ui.add_space(below);
        return DateOutput::default();
    }
    let out = library_rows(ui, SALT, egui::vec2(width, source.shown.len() as f32 * ROW_HEIGHT), |ui| {
        let env = Env::of(ui);
        let style = StyleCx::of_env(ui.ctx(), &env);
        let mut columns = vec![ColumnSpec::new(NAME, "", ColumnWidth::fill(1.0))];
        let width = if show_counts {
            let width = count_width(&style, source.shown.iter().map(|item| (item.count.to_string(), None)));
            columns.push(ColumnSpec::new(COUNT, "", ColumnWidth::Fixed(width)).align(ColumnAlign::End));
            width
        } else {
            0.0
        };
        note_count_room(ui, width);
        let mut selected = picked.map(|key| Selection::single(key.to_owned())).unwrap_or_default();
        List::<String>::new(labels.text("By Date").to_owned())
            .id_salt("by-date-tree")
            .header(false)
            .tree(true)
            .natural_height(true)
            .select(SelectMode::Single)
            .activate(ActivateOn::Click)
            .selection(Bind::bound(&mut selected))
            .columns(columns)
            .enabled(ui.is_enabled())
            .show_items(ui, &source, &mut |key, icx| {
                let item = &source.shown[source.index[key]];
                let mut row =
                    ListRow::new(item.label.clone()).depth(item.depth).cells(icx.cells()).icon(IconSpec::svg(craft::behavior::IconId::new("clock")));
                if item.depth == 1 {
                    row = row.accessible_name(format!("{} {}", item.label, &item.key[..4]));
                }
                if item.group {
                    row = row.group(item.open);
                    icx.part_opener(PartKey::new("disclosure"));
                }
                if picked == Some(key) {
                    row = row.strong(true);
                }
                if show_counts {
                    row = row.cell(COUNT, item.count.to_string()).cell_muted(COUNT);
                }
                row
            })
    });
    if below > 0.0 {
        ui.add_space(below);
    }
    let Some(out) = out else { return DateOutput::default() };
    let live = ui.is_enabled()
        && ui.is_visible()
        && !ui.is_sizing_pass()
        && !craft::ui::runtime::measure::active(ui.ctx())
        && out.response.enabled()
        && out.response.rect.intersects(ui.clip_rect());
    if !live {
        return DateOutput::default();
    }
    if let Some(first) = out.shown.first() {
        note_row_height(ui, SALT, first.rect.height());
    }
    for row in &out.shown {
        if !row.rect.intersects(ui.clip_rect()) {
            continue;
        }
        register(ui, format!("source:date:{}", row.key), row.rect);
        if picked == Some(row.key.as_str()) {
            register(ui, format!("highlight:date:{}", row.key), row.rect);
        }
        for (column, rect) in &row.cells {
            if *column == NAME {
                register(ui, format!("label:date:{}", row.key), *rect);
            }
            if *column == COUNT && show_counts {
                register(ui, format!("count:date:{}", row.key), *rect);
            }
        }
        for (_, response) in &row.openers {
            register_response(format!("dateToggle:{}", row.key), response.rect, response);
        }
    }
    let mut output = DateOutput::default();
    for event in &out.events {
        match event {
            CollectionEvent::Open(change) if source.index.contains_key(&change.key) && change.key.len() < 10 => {
                let all = change.key.len() == 4 && ui.input(|i| i.modifiers.alt);
                set_tree_open_with(ui, date_open_id(&change.key), change.open, all);
            }
            CollectionEvent::Activate(key) if source.index.contains_key(key) => output.activate = Some(key.clone()),
            _ => {}
        }
    }
    output
}
