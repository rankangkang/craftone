//! Saved-location tree and menus over one runtime membership snapshot.
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use egui::{Rect, RichText, Stroke, vec2};
use lightcraft_workspace_api::map as v;

use crate::icons::{Icon, paint};
use crate::labels::Labels;
use crate::text_field::{self, Ending, TextField, TextFieldResponse};
use crate::theme::Tokens;

/// A row dragged in the list (egui's drag-and-drop payload): it moves into the folder it is
/// dropped on, or to the top level when dropped on the list's header.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Moving {
    Location(u64),
    Folder(u64),
}

/// What a row of the list, its menu or a drop asked for (acted on once the list is drawn).
enum Ask {
    Location(u64, v::LocationAction),
    Folder(u64, v::LocationAction),
    NewFolder(Option<u64>),
    Move(Moving, Option<u64>),
    ConfirmList,
}

/// Edit Radius…'s units: (unit, menu label, key) and metres per unit in [`metres_per`].
const UNITS: [(&str, &str, &str); 4] = [("m", "m", "m"), ("km", "km", "km"), ("ft", "ft", "ft"), ("mi", "mi", "mi")];

/// The saved unit, or km when it isn't one of [`UNITS`].
pub fn unit_of(saved: &str) -> &'static str {
    UNITS.iter().map(|u| u.0).find(|u| *u == saved).unwrap_or("km")
}

/// Whether a comma in `typed` could be a thousands separator as well as a decimal comma: it is followed by
/// exactly three digits ("1,500").
pub fn comma_is_ambiguous(typed: &str) -> bool {
    typed.split(',').skip(1).any(|tail| tail.len() == 3 && tail.bytes().all(|b| b.is_ascii_digit()))
}

pub fn metres_per(unit: &str) -> f64 {
    match unit {
        "m" => 1.0,
        "ft" => 0.3048,
        "mi" => 1609.344,
        _ => 1000.0,
    }
}

/// A radius in metres shown in `unit`: at most 3 decimals, no trailing zeros.
pub fn radius_text(metres: f64, unit: &str) -> String {
    let s = format!("{:.3}", metres / metres_per(unit));
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Points of indent per folder level.
const INDENT: f32 = 14.0;
/// Levels past which a row is indented no further, so that it and its count stay inside the panel.
const MAX_INDENT_LEVELS: usize = 4;
/// Width kept free at the end of a row for its count (points).
const COUNT_ROOM: f32 = 44.0;
/// The least width a row's name gets, however far in it is (points).
const MIN_NAME_WIDTH: f32 = 24.0;
/// The tallest the Move To submenu grows before it scrolls (points).
const MOVE_MENU_HEIGHT: f32 = 320.0;

/// Points of indent for a row `depth` levels down.
fn indent(depth: usize) -> f32 {
    INDENT * depth.min(MAX_INDENT_LEVELS) as f32
}

/// A row's name as a selectable label cut short with … where the row would run past the panel,
/// leaving room for its count; the whole name shows on hover when it was cut.
fn name_label(ui: &mut egui::Ui, selected: bool, text: &str) -> egui::Response {
    let room = (ui.available_width() - COUNT_ROOM).max(MIN_NAME_WIDTH);
    let font = egui::TextStyle::Button.resolve(ui.style());
    let wide = ui.painter().layout_no_wrap(text.to_owned(), font, egui::Color32::PLACEHOLDER).size().x + 2.0 * ui.spacing().button_padding.x > room;
    let r = ui
        .scope(|ui| {
            ui.set_max_width(room);
            ui.add(egui::Button::selectable(selected, text).truncate())
        })
        .inner;
    if wide { r.on_hover_text(text) } else { r }
}

/// The folders and locations directly in each folder (none: the top level).
type Children<'a> = HashMap<Option<u64>, (Vec<&'a v::LocationFolder>, Vec<&'a v::Location>)>;

/// [`Children`] of `locations` and `folders`, grouped once per frame: folders by name, then
/// locations in the order they were made.
fn group<'a>(locations: &'a [v::Location], folders: &'a [v::LocationFolder]) -> Children<'a> {
    let mut by: Children<'a> = HashMap::new();
    for f in folders {
        by.entry(f.parent).or_default().0.push(f);
    }
    for l in locations {
        by.entry(l.folder).or_default().1.push(l);
    }
    for (f, _) in by.values_mut() {
        f.sort_by_cached_key(|f| f.name.to_lowercase());
    }
    by
}

/// What the list draws from: the saved locations and folders, and the photos in view inside each.
struct Tree<'a> {
    by_parent: Children<'a>,
    t: &'a Tokens,
    /// Photos are carried from the filmstrip: a location row takes them (its centre becomes theirs).
    carrying: bool,
    /// The rows drawn, in order, for the keys; and the key the focused row took this frame.
    nav: RefCell<Vec<NavRow>>,
    key: Cell<Option<(Moving, egui::Key)>>,
}

/// The mutable list state and translated labels passed down while drawing rows.
struct Out<'a, 'b> {
    m: &'a mut v::LocationState,
    ask: &'a mut Vec<Ask>,
    labels: &'b Labels,
    options: text_field::Options<'b>,
}

/// Where the list keeps its rows' widget names and focus ids (egui temp data).
pub fn rows_focus_id() -> egui::Id {
    egui::Id::unique("map-location-rows")
}

/// A row drawn: the widget that takes the focus, what it is, the folder holding it, and whether
/// it is an open folder.
struct NavRow {
    focus: egui::Id,
    /// Where it is drawn, so the list scrolls to it when a key moves the focus there.
    rect: Rect,
    row: Moving,
    parent: Option<u64>,
    open: bool,
}

impl<'a> Tree<'a> {
    /// The folders and locations directly in `parent`: folders by name, then locations in the
    /// order they were made.
    fn children(&self, parent: Option<u64>) -> (&[&'a v::LocationFolder], &[&'a v::Location]) {
        self.by_parent.get(&parent).map_or((&[], &[]), |(f, l)| (f.as_slice(), l.as_slice()))
    }

    /// The folders and locations a row is drawn for now: those whose folders above are all open.
    fn visible(&self) -> (std::collections::HashSet<u64>, std::collections::HashSet<u64>) {
        fn walk(t: &Tree<'_>, parent: Option<u64>, depth: usize, out: &mut (std::collections::HashSet<u64>, std::collections::HashSet<u64>)) {
            if depth > v::MAX_DEPTH {
                return;
            }
            let (folders, locations) = t.children(parent);
            out.1.extend(locations.iter().map(|l| l.id));
            for f in folders {
                out.0.insert(f.id);
                if f.open {
                    walk(t, Some(f.id), depth + 1, out);
                }
            }
        }
        let mut out = (std::collections::HashSet::new(), std::collections::HashSet::new());
        walk(self, None, 0, &mut out);
        out
    }

    fn location(&self, id: u64) -> Option<&'a v::Location> {
        self.by_parent.values().flat_map(|(_, locations)| locations.iter()).find(|l| l.id == id).copied()
    }

    fn folder(&self, id: u64) -> Option<&'a v::LocationFolder> {
        self.by_parent.values().flat_map(|(folders, _)| folders.iter()).find(|f| f.id == id).copied()
    }

    /// The folder `row` is in now (`Some(None)`: the top level; `None`: it isn't listed).
    fn parent_of(&self, row: Moving) -> Option<Option<u64>> {
        self.by_parent.iter().find_map(|(parent, (folders, locations))| match row {
            Moving::Folder(id) => folders.iter().any(|f| f.id == id).then_some(*parent),
            Moving::Location(id) => locations.iter().any(|l| l.id == id).then_some(*parent),
        })
    }

    /// Whether dropping `row` into `to` changes anything (not a row onto the folder it is in or onto
    /// itself, which a slipped click makes).
    fn moves(&self, row: Moving, to: Option<u64>) -> bool {
        to.is_none_or(|t| row != Moving::Folder(t)) && self.parent_of(row).is_some_and(|now| now != to)
    }

    /// How many levels folder `id` takes: itself and the folders inside it, at most [`v::MAX_DEPTH`].
    fn levels(&self, id: u64, from: usize) -> usize {
        if from >= v::MAX_DEPTH {
            return 1;
        }
        1 + self.children(Some(id)).0.iter().map(|f| self.levels(f.id, from + 1)).max().unwrap_or(0)
    }

    /// Draw the rows of `parent` (and, when open, of the folders in it) at `depth`.
    fn level(&self, ui: &mut egui::Ui, out: &mut Out<'_, '_>, parent: Option<u64>, depth: usize) {
        // (the model never nests deeper; a guard against a loop all the same)
        if depth > v::MAX_DEPTH {
            return;
        }
        let (folders, locations) = self.children(parent);
        for f in folders {
            self.folder_row(ui, out, f, depth);
            if f.open {
                self.level(ui, out, Some(f.id), depth + 1);
            }
        }
        for l in locations {
            self.location_row(ui, out, l, depth);
        }
    }

    /// Keep `resp` (a row's name) for the keys; when it has the focus, the arrows and F2 are its
    /// (not egui's move to the next widget) and the one pressed is acted on once the list is drawn.
    fn nav_row(&self, ui: &egui::Ui, resp: &egui::Response, row: Moving, parent: Option<u64>, open: bool) {
        self.nav.borrow_mut().push(NavRow { focus: resp.id, rect: resp.rect, row, parent, open });
        // an editor on this row just closed: the keyboard comes back to the row
        if ui.data(|d| d.get_temp::<Moving>(refocus_key())) == Some(row) {
            ui.data_mut(|d| d.remove::<Moving>(refocus_key()));
            resp.request_focus();
        }
        if !resp.has_focus() {
            return;
        }
        if resp.gained_focus() {
            resp.scroll_to_me(None);
        }
        ui.painter().rect_stroke(resp.rect, 3.0, Stroke::new(1.5, self.t.accent), egui::StrokeKind::Inside);
        // the app's shortcuts leave this row its keys ([`row_has_focus`])
        ui.data_mut(|d| d.insert_temp(row_focus_key(), resp.id));
        // its menu is open (Shift+F10): the arrows are the menu's
        if egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(resp)) {
            return;
        }
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: false })
        });
        use egui::Key;
        let key = ui.input_mut(|i| {
            [Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight, Key::F2].into_iter().find(|k| i.consume_key(egui::Modifiers::NONE, *k))
        });
        if let Some(k) = key {
            // egui may have picked a neighbour to focus from the same key: cancel that
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            self.key.set(Some((row, k)));
        }
    }

    /// The key the focused row took: Up / Down move between rows, Right opens a folder (open: to its
    /// first row), Left closes it (else to the folder holding the row), F2 renames.
    fn keys(&self, ui: &egui::Ui, m: &mut v::LocationState, ask: &mut Vec<Ask>) {
        use egui::Key;
        let rows = self.nav.borrow();
        // each row's widget name and focus id, so a row can be given the focus by its name (tests)
        let named: Vec<(String, egui::Id)> = rows
            .iter()
            .map(|r| match r.row {
                Moving::Location(id) => (format!("map:location:{id}"), r.focus),
                Moving::Folder(id) => (format!("map:folder:{id}"), r.focus),
            })
            .collect();
        ui.data_mut(|d| d.insert_temp(rows_focus_id(), named));
        // a row that is hidden (inside a closed folder) or gone can't take the focus back;
        // a row being renamed is still visible even though it is not in `rows` while the field is open
        if let Some(p) = ui.data(|d| d.get_temp::<Moving>(refocus_key())) {
            let (folders, locations) = self.visible();
            let visible = match p {
                Moving::Location(id) => locations.contains(&id),
                Moving::Folder(id) => folders.contains(&id),
            };
            if !visible {
                ui.data_mut(|d| d.remove::<Moving>(refocus_key()));
            }
        }
        let Some((row, key)) = self.key.take() else { return };
        let Some((i, this)) = rows.iter().enumerate().find(|(_, r)| r.row == row) else { return };
        let focus = |j: Option<usize>| {
            if let Some(r) = j.and_then(|j| rows.get(j)) {
                ui.memory_mut(|m| m.request_focus(r.focus));
                // (the row was drawn already, so it is scrolled to now: the next pass wouldn't see it gain the focus)
                ui.scroll_to_rect(r.rect, None);
            }
        };
        match (key, row) {
            (Key::ArrowDown, _) => focus(Some(i + 1)),
            (Key::ArrowUp, _) => focus(i.checked_sub(1)),
            (Key::ArrowRight, Moving::Folder(id)) if !this.open => ask.push(Ask::Folder(id, v::LocationAction::FolderOpen(true))),
            (Key::ArrowRight, Moving::Folder(id)) => focus(Some(i + 1).filter(|j| rows.get(*j).is_some_and(|n| n.parent == Some(id)))),
            (Key::ArrowLeft, Moving::Folder(id)) if this.open => ask.push(Ask::Folder(id, v::LocationAction::FolderOpen(false))),
            (Key::ArrowLeft, _) => focus(this.parent.and_then(|p| rows.iter().position(|r| r.row == Moving::Folder(p)))),
            (Key::F2, Moving::Location(id)) => {
                if let Some(l) = self.location(id) {
                    m.renaming = Some((id, l.name.clone()));
                    m.renaming_folder = None;
                    m.said = None;
                }
            }
            (Key::F2, Moving::Folder(id)) => {
                if let Some(f) = self.folder(id) {
                    m.renaming_folder = Some((id, f.name.clone()));
                    m.renaming = None;
                    m.said = None;
                }
            }
            _ => {}
        }
    }

    /// The checkbox selecting `inside` (ticked when all of it is selected), named after the row's
    /// `name` for screen readers: `Some(ticked)` when clicked.
    fn checkbox(&self, ui: &mut egui::Ui, widget: String, name: &str, enabled: bool, mut all: bool, labels: &Labels) -> Option<bool> {
        let cb = ui.add_enabled(enabled, egui::Checkbox::without_text(&mut all));
        let text = labels.format("Select the photos in “{name}”", &[("name", name.to_owned())]);
        cb.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, cb.enabled(), all, text.clone()));
        crate::registry::register(ui, widget, cb.rect);
        cb.changed().then_some(all)
    }

    fn count(&self, ui: &mut egui::Ui, n: usize) {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(8.0);
            ui.label(RichText::new(n.to_string()).small().color(self.t.text_dim));
        });
    }

    fn folder_row(&self, ui: &mut egui::Ui, out: &mut Out<'_, '_>, f: &v::LocationFolder, depth: usize) {
        let m = &mut *out.m;
        let ask = &mut *out.ask;
        let labels = out.labels;
        let options = out.options;
        let count = f.count;
        let all = f.all_selected;
        let row = ui.horizontal(|ui| {
            ui.add_space(6.0 + indent(depth));
            // (named whole: a folder called "Trips (2019)" has no key hint in its brackets)
            let toggle_name = if f.open {
                labels.format("Collapse {name}", &[("name", f.name.clone())])
            } else {
                labels.format("Expand {name}", &[("name", f.name.clone())])
            };
            let toggle = crate::icon_button::show_with_name(
                ui,
                &format!("map:folder:toggle:{}", f.id),
                if f.open { Icon::ChevronDown } else { Icon::ChevronRight },
                vec2(16.0, 16.0),
                false,
                true,
                &toggle_name,
            );
            if toggle.clicked() {
                ask.push(Ask::Folder(f.id, v::LocationAction::FolderOpen(!f.open)));
            }
            if let Some(all) = self.checkbox(ui, format!("map:folder:check:{}", f.id), &f.name, count > 0, all, labels) {
                ask.push(Ask::Folder(f.id, v::LocationAction::FolderSelect(all)));
            }
            // (the icon only decorates: the row's name says it is a folder)
            let (_, icon) = ui.allocate_space(vec2(16.0, 16.0));
            paint(ui.painter(), icon, Icon::Folder, self.t.icon);
            if let Some((_, text)) = m.renaming_folder.as_mut().filter(|(id, _)| *id == f.id) {
                let label = labels.format("Rename folder “{name}”", &[("name", f.name.clone())]);
                if let Some(done) = rename_field(ui, "field:folderName", &label, text, Moving::Folder(f.id), options) {
                    m.renaming_folder = None;
                    if let Some(name) = done {
                        ask.push(Ask::Folder(f.id, v::LocationAction::FolderRename(name)));
                    }
                }
                return;
            }
            let picked = m.active_folder == Some(f.id);
            let resp = name_label(ui, picked, &f.name).interact(egui::Sense::click_and_drag());
            // a folder and a location of one name are told apart
            let spoken = labels.format("{name} (folder)", &[("name", f.name.clone())]);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, resp.enabled(), picked, spoken.clone()));
            crate::registry::register_response(format!("map:folder:{}", f.id), resp.rect, &resp);
            resp.dnd_set_drag_payload(Moving::Folder(f.id));
            self.nav_row(ui, &resp, Moving::Folder(f.id), f.parent, f.open);
            if resp.clicked() {
                m.active_folder = (m.active_folder != Some(f.id)).then_some(f.id);
                m.said = None;
            }
            row_menu(ui, &resp, |ui| {
                for (key, label) in [("newFolder", "New Folder Inside"), ("rename", "Rename…"), ("delete", "Delete…")] {
                    // (a folder at the deepest level can't hold another)
                    let fits = key != "newFolder" || depth + 1 < v::MAX_DEPTH;
                    let b = ui.add_enabled(fits, egui::Button::new(labels.text(label)));
                    crate::registry::register(ui, format!("map:folder:menu:{key}"), b.rect);
                    if b.clicked() {
                        match key {
                            "newFolder" => ask.push(Ask::NewFolder(Some(f.id))),
                            "rename" => {
                                m.renaming_folder = Some((f.id, f.name.clone()));
                                m.renaming = None;
                                m.said = None;
                            }
                            "delete" => {
                                m.confirm_delete_folder = Some(f.id);
                                m.confirm_delete = None;
                            }
                            _ => {}
                        }
                        ui.close();
                    }
                }
                if let Some(to) = self.move_menu(ui, Moving::Folder(f.id), f.parent, labels) {
                    ask.push(Ask::Move(Moving::Folder(f.id), to));
                    ui.close();
                }
            });
            self.count(ui, count);
        });
        // a row dropped on a folder goes into it (not onto itself or the folder it is in: nothing to do;
        // a folder onto one it holds: the model refuses)
        if let Some(p) = row.response.dnd_release_payload::<Moving>() {
            if self.moves(*p, Some(f.id)) {
                ask.push(Ask::Move(*p, Some(f.id)));
            }
        } else if row.response.dnd_hover_payload::<Moving>().is_some() {
            ui.painter().rect_stroke(row.response.rect, 3.0, Stroke::new(1.5, self.t.pick), egui::StrokeKind::Inside);
        }
        // Delete… asks first
        if m.confirm_delete_folder == Some(f.id) {
            // (wrapped: the question and its buttons stay inside the panel)
            ui.horizontal_wrapped(|ui| {
                ui.add_space(24.0 + indent(depth));
                let q = labels.format("Delete “{name}”? What it holds moves up.", &[("name", f.name.clone())]);
                ui.label(RichText::new(q).small().color(self.t.text));
                let d = ui.small_button(labels.text("Delete"));
                crate::registry::register(ui, "map:folder:confirmDelete", d.rect);
                if d.clicked() {
                    ask.push(Ask::Folder(f.id, v::LocationAction::FolderRemove));
                }
                if ui.small_button(labels.text("Cancel")).clicked() {
                    m.confirm_delete_folder = None;
                }
            });
        }
    }

    fn location_row(&self, ui: &mut egui::Ui, out: &mut Out<'_, '_>, l: &v::Location, depth: usize) {
        let m = &mut *out.m;
        let ask = &mut *out.ask;
        let labels = out.labels;
        let options = out.options;
        ui.horizontal(|ui| {
            // (past a folder's disclosure button, so the checkboxes of a level line up)
            ui.add_space(6.0 + indent(depth) + 16.0 + ui.spacing().item_spacing.x);
            if let Some(all) = self.checkbox(ui, format!("map:location:check:{}", l.id), &l.name, l.count > 0, l.selected, labels) {
                ask.push(Ask::Location(l.id, v::LocationAction::Select(all)));
            }
            if let Some((_, text)) = m.renaming.as_mut().filter(|(id, _)| *id == l.id) {
                let label = labels.format("Rename location “{name}”", &[("name", l.name.clone())]);
                if let Some(done) = rename_field(ui, "field:locationName", &label, text, Moving::Location(l.id), options) {
                    m.renaming = None;
                    if let Some(name) = done {
                        ask.push(Ask::Location(l.id, v::LocationAction::Rename(name)));
                    }
                }
                return;
            }
            let label = if l.private { format!("🔒 {}", l.name) } else { l.name.clone() };
            let resp = name_label(ui, m.active == Some(l.id), &label).interact(egui::Sense::click_and_drag());
            crate::registry::register_response(format!("map:location:{}", l.id), resp.rect, &resp);
            resp.dnd_set_drag_payload(Moving::Location(l.id));
            self.nav_row(ui, &resp, Moving::Location(l.id), l.folder, false);
            if resp.clicked() {
                ask.push(Ask::Location(l.id, v::LocationAction::GoTo));
            }
            // only where the row can be seen: one scrolled out of the list keeps its rect, under the
            // mini-map or the Albums section
            if self.carrying && ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| resp.rect.contains(p) && ui.clip_rect().contains(p)) {
                ui.painter().rect_stroke(resp.rect.expand(1.0), 3.0, Stroke::new(1.5, self.t.accent), egui::StrokeKind::Outside);
                drag_hint(ui.ctx(), labels.format("Place at “{name}”", &[("name", l.name.clone())]));
                if ui.input(|i| i.pointer.primary_released()) {
                    ask.push(Ask::Location(l.id, v::LocationAction::DropPhotos));
                }
            }
            row_menu(ui, &resp, |ui| {
                for (key, label) in [
                    ("goto", "Go To"),
                    ("select", "Select Photos"),
                    ("rename", "Rename…"),
                    ("radius", "Edit Radius…"),
                    ("private", "Private"),
                    ("delete", "Delete…"),
                ] {
                    let b = if key == "private" {
                        let mut on = l.private;
                        let r = ui.checkbox(&mut on, labels.text(label));
                        if r.clicked() {
                            ask.push(Ask::Location(l.id, v::LocationAction::Private(on)));
                            ui.close();
                        }
                        r
                    } else {
                        let r = ui.button(labels.text(label));
                        if r.clicked() {
                            match key {
                                "goto" => ask.push(Ask::Location(l.id, v::LocationAction::GoTo)),
                                "select" => ask.push(Ask::Location(l.id, v::LocationAction::Select(true))),
                                "rename" => {
                                    m.renaming = Some((l.id, l.name.clone()));
                                    m.renaming_folder = None;
                                    m.said = None;
                                }
                                "radius" => {
                                    m.editing_radius = Some((l.id, radius_text(l.radius, unit_of(&m.radius_unit))));
                                    m.radius_typed = false;
                                    m.said = None;
                                    ui.ctx().data_mut(|d| d.insert_temp(radius_begin_key(), true));
                                }
                                "delete" => {
                                    m.confirm_delete = Some(l.id);
                                    m.confirm_delete_folder = None;
                                }
                                _ => {}
                            }
                            ui.close();
                        }
                        r
                    };
                    crate::registry::register(ui, format!("map:location:menu:{key}"), b.rect);
                }
                if let Some(to) = self.move_menu(ui, Moving::Location(l.id), l.folder, labels) {
                    ask.push(Ask::Move(Moving::Location(l.id), to));
                    ui.close();
                }
            });
            self.count(ui, l.count);
        });
        // Delete… asks first
        if m.confirm_delete == Some(l.id) {
            ui.horizontal(|ui| {
                ui.add_space(24.0 + indent(depth));
                ui.label(RichText::new(labels.format("Delete “{name}”?", &[("name", l.name.clone())])).small().color(self.t.text));
                let d = ui.small_button(labels.text("Delete"));
                crate::registry::register(ui, "map:location:confirmDelete", d.rect);
                if d.clicked() {
                    ask.push(Ask::Location(l.id, v::LocationAction::Remove));
                }
                if ui.small_button(labels.text("Cancel")).clicked() {
                    m.confirm_delete = None;
                }
            });
        }
        // Edit Radius…: a number in the unit picked, applied on Return or Apply
        if let Some((id, mut text)) = m.editing_radius.clone()
            && id == l.id
        {
            let unit = unit_of(&m.radius_unit);
            let mut done = None;
            // untouched, the draft follows the radius (the map's handle or a command may change it meanwhile)
            if !m.radius_typed {
                text = radius_text(l.radius, unit);
            }
            ui.horizontal(|ui| {
                ui.add_space(24.0 + INDENT * depth as f32);
                let before = text.clone();
                let begin = ui.data_mut(|d| d.remove_temp::<bool>(radius_begin_key())).unwrap_or(false);
                let r = TextField::singleline("field:locationRadius", &mut text)
                    .begin_edit(begin)
                    .label(labels.text("Radius"))
                    .width(64.0)
                    .select_on_focus(true)
                    .show(ui, options);
                // (the text compared: the framework field doesn't mark its response changed)
                m.radius_typed |= text != before;
                if r.ending == Some(Ending::Return) {
                    done = Some(true);
                } else if escaped(ui.ctx(), &r, "field:locationRadius") {
                    done = Some(false);
                }
                if let Some(u) = crate::value_menu::value_menu(ui, "map:radiusUnit", labels.text("Unit"), "", &UNITS, unit, None) {
                    // unedited, the field shows the radius in the new unit; a number typed is kept as typed,
                    // read in the unit picked ("2", then mi: 2 miles)
                    if !m.radius_typed {
                        text = radius_text(l.radius, u);
                    }
                    m.radius_unit = u.to_string();
                }
                let apply = ui.small_button(labels.text("Apply"));
                crate::registry::register(ui, "map:location:radiusApply", apply.rect);
                if apply.clicked() {
                    done = Some(true);
                }
                if ui.small_button(labels.text("Cancel")).clicked() {
                    done = Some(false);
                }
            });
            match done {
                // kept as the draft: a refused value stays in the editor to correct (a success closes it)
                Some(true) => {
                    m.editing_radius = Some((id, text.clone()));
                    ask.push(Ask::Location(l.id, v::LocationAction::SetRadius(text)));
                }
                Some(false) => {
                    m.editing_radius = None;
                    refocus(ui.ctx(), Moving::Location(l.id));
                }
                None => m.editing_radius = Some((id, text)),
            }
        }
    }

    /// A row's Move To submenu: the top level, then every folder by depth (a folder itself and
    /// those inside it left out; where the row is now, and folders too deep to hold it, greyed).
    /// Returns where to (none: the top level).
    fn move_menu(&self, ui: &mut egui::Ui, row: Moving, now: Option<u64>, labels: &Labels) -> Option<Option<u64>> {
        let mut to = None;
        let levels = match row {
            Moving::Folder(id) => self.levels(id, 0),
            Moving::Location(_) => 0,
        };
        let menu = ui.menu_button(labels.text("Move To"), |ui| {
            // (a library may hold 1,000 folders: the list scrolls)
            egui::ScrollArea::vertical().max_height(MOVE_MENU_HEIGHT).id_salt("map-move-targets").show(ui, |ui| {
                let top = ui.add_enabled(now.is_some(), egui::Button::new(labels.text("Top Level")));
                crate::registry::register(ui, "map:move:top", top.rect);
                if top.clicked() {
                    to = Some(None);
                }
                let at = Targets { row, now, levels };
                self.move_targets(ui, &at, (None, 0), "", &mut to, labels);
            });
        });
        crate::registry::register(ui, "map:menu:moveTo", menu.response.rect);
        to
    }

    /// The folders inside `place` (`(parent, depth)`, whose names run `path`) as Move To entries.
    fn move_targets(&self, ui: &mut egui::Ui, at: &Targets, place: (Option<u64>, usize), path: &str, to: &mut Option<Option<u64>>, labels: &Labels) {
        let (parent, depth) = place;
        if depth >= v::MAX_DEPTH {
            return;
        }
        for f in self.children(parent).0 {
            if at.row == Moving::Folder(f.id) {
                continue;
            }
            // the folder is level depth + 1: the row and the folders it holds go under it, and the model refuses a nesting past MAX_DEPTH
            let fits = depth + 1 + at.levels <= v::MAX_DEPTH;
            let b = ui.add_enabled(at.now != Some(f.id) && fits, egui::Button::new(format!("{}{}", "    ".repeat(depth), f.name)));
            // (its place is in its name: the indent says it only to the eye)
            let spoken = if path.is_empty() {
                f.name.clone()
            } else {
                labels.format("{name}, in {path}", &[("name", f.name.clone()), ("path", path.to_owned())])
            };
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, b.enabled(), spoken.clone()));
            crate::registry::register(ui, format!("map:move:{}", f.id), b.rect);
            if b.clicked() {
                *to = Some(Some(f.id));
            }
            let inside = if path.is_empty() { f.name.clone() } else { format!("{path} / {}", f.name) };
            self.move_targets(ui, at, (Some(f.id), depth + 1), &inside, to, labels);
        }
    }
}

/// The row an editor (rename, Edit Radius…) just closed on: it takes the keyboard back when it is drawn.
fn refocus_key() -> egui::Id {
    egui::Id::unique("map-location-refocus")
}

/// `row` takes the keyboard back when it is next drawn.
fn refocus(ctx: &egui::Context, row: Moving) {
    ctx.data_mut(|d| d.insert_temp(refocus_key(), row));
}

/// Returns the keyboard to a saved-location row (`folder`: a folder row, else a location) after
/// the host closed an editor it handled (Edit Radius… applied).
pub fn give_back_focus(ctx: &egui::Context, id: u64, folder: bool) {
    refocus(ctx, if folder { Moving::Folder(id) } else { Moving::Location(id) });
}

/// Esc in the field `widget`: also when its text was left as it was, which the field reports as no ending
/// (the runtime holds the Esc for the focused stop, as for the search field).
fn escaped(ctx: &egui::Context, r: &TextFieldResponse, widget: &str) -> bool {
    r.cancelled() || {
        use craft::ui::runtime::keys::{Intent, intents_of, settle};
        if craft::ui::runtime::measure::active(ctx) {
            return false;
        }
        let field = text_field::id(widget);
        let Some(rec) = craft::ui::runtime::focus::focused_rec(ctx).filter(|rec| rec.stop.id == field || rec.stop.root == field) else {
            return false;
        };
        let mut intents = intents_of(ctx, Some(rec.stop.id), false);
        let took = intents.take(Intent::Cancel);
        if took {
            settle(ctx, Some(rec.stop.id), &intents);
        }
        took
    }
}

fn row_focus_key() -> egui::Id {
    egui::Id::unique("map-location-row-focused")
}

/// Whether a saved-location or folder row holds the keyboard focus: it keeps the arrows, Return,
/// Space, F2 and its menu keys (Menu, Shift+F10) from the app's shortcuts (F2: Rename Photos…).
pub fn row_has_focus(ctx: &egui::Context) -> bool {
    let focused = ctx.memory(|m| m.focused());
    focused.is_some() && focused == ctx.data(|d| d.get_temp::<egui::Id>(row_focus_key()))
}

/// Set when Edit Radius… opens: its field takes the keyboard the first time it shows.
fn radius_begin_key() -> egui::Id {
    egui::Id::unique("map-location-radius-begin")
}

/// What a Move To submenu moves: the row, where it is now, and how many levels it takes (0 for a
/// location, else the folder and the folders inside it).
struct Targets {
    row: Moving,
    now: Option<u64>,
    levels: usize,
}

fn context_menu_close(response: &egui::Response, default: egui::PopupCloseBehavior) -> egui::PopupCloseBehavior {
    if response.secondary_clicked() { egui::PopupCloseBehavior::IgnoreClicks } else { default }
}

/// A row's right-click menu, which the Menu key or Shift+F10 also opens while the row has the
/// focus: then under the row (a context menu opens at the pointer, and a key press has none), its
/// first entry has the keyboard (the arrows move in the menu, not in the tree), and the row has it
/// back when the menu closes.
fn row_menu(ui: &egui::Ui, resp: &egui::Response, add: impl FnOnce(&mut egui::Ui)) {
    // no menu while photos are being carried
    if resp.secondary_clicked() && crate::registry::carrying(ui.ctx()) {
        return;
    }
    let popup_id = egui::Popup::default_response_id(resp);
    let (by_key, entered, was_open) = (popup_id.with("by-key"), popup_id.with("entered"), popup_id.with("was-open"));
    let pressed = resp.has_focus()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Menu) || i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10));
    if pressed {
        ui.data_mut(|d| {
            d.insert_temp(by_key, true);
            d.remove::<bool>(entered);
        });
    } else if resp.secondary_clicked() {
        ui.data_mut(|d| d.remove::<bool>(by_key));
    }
    // a right-click on a row whose menu is open moves it, instead of flashing it shut
    let keyed = ui.data(|d| d.get_temp::<bool>(by_key)).unwrap_or(false);
    let mut popup = egui::Popup::context_menu(resp).close_behavior(context_menu_close(resp, egui::PopupCloseBehavior::CloseOnClick));
    if keyed {
        popup = popup.at_position(resp.rect.left_bottom());
    }
    if pressed {
        popup = popup.open_memory(Some(egui::SetOpenCommand::Bool(true)));
    }
    popup.show(|ui| {
        let first = ui.next_auto_id();
        add(ui);
        if keyed && !ui.data(|d| d.get_temp::<bool>(entered)).unwrap_or(false) {
            ui.data_mut(|d| d.insert_temp(entered, true));
            ui.memory_mut(|m| m.request_focus(first));
        }
    });
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let was = ui.data(|d| d.get_temp::<bool>(was_open)).unwrap_or(false);
    // closed after a key opened it (an entry chosen, Esc): the row has the keyboard back, unless a click went elsewhere
    if was && !open && keyed && !ui.input(|i| i.pointer.any_pressed()) {
        resp.request_focus();
    }
    ui.data_mut(|d| d.insert_temp(was_open, open));
}

/// An inline rename field `widget` (a location's and a folder's have their own ids, as both can be on
/// screen), named `label` for screen readers: `Some(Some(name))` when committed, `Some(None)` when
/// cancelled or left.
fn rename_field(
    ui: &mut egui::Ui,
    widget: &str,
    label: &str,
    text: &mut String,
    row: Moving,
    options: text_field::Options<'_>,
) -> Option<Option<String>> {
    let r = TextField::singleline(widget, text).label(label).width(120.0).show(ui, options);
    if !r.editing {
        text_field::focus(ui.ctx(), widget);
        // a row just made may be below the part of the list shown: bring it in view to type into
        if r.ending.is_none() {
            r.response.scroll_to_me(Some(egui::Align::Center));
        }
    }
    let escaped = escaped(ui.ctx(), &r, widget);
    // Return or Esc: the row gets the keyboard back (Tab or a click elsewhere took it on)
    if escaped || r.ending == Some(Ending::Return) {
        ui.data_mut(|d| d.insert_temp(refocus_key(), row));
    }
    if r.committed() {
        Some(Some(text.clone()))
    } else if escaped || !r.editing && !r.response.has_focus() && r.ending.is_some() {
        Some(None)
    } else {
        None
    }
}

/// Announce a live-region text (what a move did, or a refused value).
fn announce_live(resp: &egui::Response) {
    resp.ctx.accesskit_node_builder(resp.id, |node| node.set_live(egui::accesskit::Live::Polite));
}

/// The grid's drag hint under the pointer (`drag-photos-hint`, read by the host's drag feedback).
fn drag_hint(ctx: &egui::Context, text: String) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("drag-photos-hint"), (frame, text)));
}

fn request(model: &v::Locations, ask: Ask) -> v::LocationRequest {
    let (id, action) = match ask {
        Ask::Location(id, action) => (id, action),
        Ask::Folder(id, action) => (id, action),
        Ask::NewFolder(parent) => (0, v::LocationAction::NewFolder(parent)),
        Ask::Move(Moving::Location(id), to) => (id, v::LocationAction::MoveLocation(to)),
        Ask::Move(Moving::Folder(id), to) => (id, v::LocationAction::MoveFolder(to)),
        Ask::ConfirmList => (0, v::LocationAction::ConfirmList),
    };
    v::LocationRequest { library: model.library, revision: model.revision, id, action }
}

/// The navigator panel's saved locations: header (`+` and new folder), incomplete-list notice,
/// then the folder/location tree with photos-in-view counts, checkboxes, inline renames, delete
/// confirmations, Edit Radius and Move To menus. Returns the actions the host/runtime performs.
pub fn list(
    ui: &mut egui::Ui,
    m: &mut v::LocationState,
    model: &v::Locations,
    labels: &Labels,
    options: text_field::Options<'_>,
) -> Vec<v::LocationRequest> {
    let t = Tokens::get(ui.ctx());
    let mut ask: Vec<Ask> = Vec::new();
    let mut dropped_on_header: Option<Moving> = None;
    let header = ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(RichText::new(labels.text("Saved Locations")).strong().color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(8.0);
            let b = ui
                .add(egui::Button::new("+").frame_when_inactive(false))
                .on_hover_text(labels.text("New saved location: around the selected photos, or at the map's centre"));
            crate::registry::register(ui, "map:location:new", b.rect);
            if b.clicked() {
                ask.push(Ask::Location(0, v::LocationAction::New));
            }
            if crate::icon_button::show(ui, "map:folder:new", Icon::Folder, vec2(22.0, 22.0), false, true, labels.text("New location folder"))
                .clicked()
            {
                ask.push(Ask::NewFolder(m.active_folder));
            }
        });
    });
    crate::registry::register(ui, "map:locations:header", header.response.rect);
    // a row dropped on the header goes to the top level
    if let Some(p) = header.response.dnd_release_payload::<Moving>() {
        // (tree is made below: the drop is checked there)
        dropped_on_header = Some(*p);
    } else if header.response.dnd_hover_payload::<Moving>().is_some() {
        ui.painter().rect_stroke(header.response.rect, 3.0, Stroke::new(1.5, t.pick), egui::StrokeKind::Inside);
    }
    ui.add_space(6.0);
    // entries of locations.json were left out: exports protect every located photo until the list is kept
    if model.incomplete {
        ui.horizontal_wrapped(|ui| {
            ui.add_space(8.0);
            // a file blocked at open (unreadable, or its copy couldn't be kept) can't be kept as it is
            // (map.locations.confirm refuses): it is read again on reopening
            if !model.writable {
                let note = labels.text(
                    "Saved locations couldn't be read or kept safe, so exports leave out the location of every photo that has one. Make locations.json readable and its folder writable, then reopen the library.",
                );
                ui.label(RichText::new(note).small().color(t.text));
                return;
            }
            let note = labels.text("Some saved locations couldn't be read, so exports leave out the location of every photo that has one.");
            ui.label(RichText::new(note).small().color(t.text));
            let b = ui.small_button(labels.text("Keep This List"));
            crate::registry::register(ui, "map:locations:confirm", b.rect);
            if b.clicked() {
                ask.push(Ask::ConfirmList);
            }
        });
        ui.add_space(4.0);
    }
    let tree =
        Tree { by_parent: group(&model.rows, &model.folders), t: &t, carrying: m.carrying, nav: RefCell::new(Vec::new()), key: Cell::new(None) };
    if let Some(p) = dropped_on_header
        && tree.moves(p, None)
    {
        ask.push(Ask::Move(p, None));
    }
    // a question or a rename field for a row that is hidden (its folder closed) or gone is dropped
    let (shown_folders, shown_locations) = tree.visible();
    if m.confirm_delete_folder.is_some_and(|f| !shown_folders.contains(&f)) {
        m.confirm_delete_folder = None;
    }
    if m.renaming_folder.as_ref().is_some_and(|(f, _)| !shown_folders.contains(f)) {
        m.renaming_folder = None;
    }
    if m.confirm_delete.is_some_and(|l| !shown_locations.contains(&l)) {
        m.confirm_delete = None;
    }
    if m.renaming.as_ref().is_some_and(|(l, _)| !shown_locations.contains(l)) {
        m.renaming = None;
    }
    if let Some(said) = &m.said {
        // (what a move did, said to screen readers as it happens)
        let r = ui.horizontal_wrapped(|ui| {
            ui.add_space(8.0);
            ui.label(RichText::new(said).small().color(t.text_dim))
        });
        announce_live(&r.inner);
    }
    egui::ScrollArea::vertical().id_salt("map-locations").show(ui, |ui| {
        if model.rows.is_empty() && model.folders.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(RichText::new(labels.text("No saved locations. Click + to save.")).small().italics().color(t.text_dim));
            });
        }
        let mut out = Out { m, ask: &mut ask, labels, options };
        tree.level(ui, &mut out, None, 0);
        tree.keys(ui, out.m, out.ask);
    });
    if !ask.is_empty() {
        m.said = None;
    }
    ask.into_iter().map(|a| request(model, a)).collect()
}

pub const KEYS: &[&str] = &[
    "Saved Locations",
    "New saved location: around the selected photos, or at the map's centre",
    "New location folder",
    "Saved locations couldn't be read or kept safe, so exports leave out the location of every photo that has one. Make locations.json readable and its folder writable, then reopen the library.",
    "Some saved locations couldn't be read, so exports leave out the location of every photo that has one.",
    "Keep This List",
    "No saved locations. Click + to save.",
    "New Folder Inside",
    "Rename…",
    "Delete…",
    "Move To",
    "Top Level",
    "Go To",
    "Select Photos",
    "Edit Radius…",
    "Private",
    "Delete",
    "Cancel",
    "Radius",
    "Unit",
    "Apply",
    "Cut",
    "Copy",
    "Paste",
    "Select All",
];
