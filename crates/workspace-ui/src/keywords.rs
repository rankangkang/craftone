//! Keywording box: the Add keyword field with offers, the selection's keyword chips, Enter
//! Keywords drafts, Keyword Suggestions, Keyword Sets and the painter. Engine-free: catalog
//! values arrive in the model, and host callbacks perform the engine-backed operations.

use craft::ui::buttons::{Button, IconButton};
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::{Badge, Divider, Elide, Shade, Text};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::primitives::{HAlign, IconSpec};
use craft::ui::runtime::focus::FocusTarget;
use craft::ui::style::TypeRole;
use craft::ui::text::TextField as SdkTextField;
use egui::{Rect, Sense, Ui, vec2};
use lightcraft_workspace_api::keywords::{
    Action, CROSS_W, Change, Chip, Draft, Entered, FOCUS_PASSES, GAP, KeywordSets, Layout, Line, Model, Offers, Owner, RECENT, View, chip_edges,
    chip_label, clean, entered_text, lines, measured, path_lines, same, shortcut_label, suggestion_names, typing,
};

use crate::{
    form,
    labels::Labels,
    menus::{dropdown_menu_sized, menu_row},
    panel, registry, text_button,
    text_field::{self, Options},
    theme::Tokens,
};

/// The Enter Keywords field's automation and focus identity.
pub const ENTER_FIELD: &str = "field:enterKeywords";

/// Every static string painted by the Keywording box.
pub const KEYS: &[&str] = &[
    "Add keyword",
    "Keyword to paint",
    "Paint",
    "Stop",
    "Click photos in the grid to toggle the keyword; Esc stops",
    "Suggestions",
    "Enter Keywords",
    "Keywords",
    "& Containing",
    "Will Export",
    "No keywords are exported",
    "No keywords yet",
    "On {have} of {of} selected photos",
    "Remove “{name}”",
    "Remove from Selected Photos",
    "Add to All Selected Photos",
    "Show Photos with Keyword",
    "Edit Keyword Tag…",
    "Keyword",
    "Keywords of {n} selected photos",
    "+{n} more",
    "Show every keyword of the selected photos",
    "Show fewer",
    "Keyword Set",
    "Edit Set…",
    "Save Current Keywords as Set…",
    "Delete “{current}”",
    "Keywords you add appear here; {first}–{last} apply them.",
    "Keyword slot {n}, empty",
    "Keywords, separated by commas",
    "Return applies the edit to the selected photos; Esc gives it up. An asterisk marks a keyword only some of them have.",
    "A keyword name can't end with an asterisk: “{name}”",
    "new keyword",
    "Create the keyword “{name}”",
    "new, inside {parent}",
    "Return creates this keyword and gives it to the selected photos",
    "Separate several keywords with commas. Return gives them to the selected photos.",
    "Recent Keywords",
];

/// Host-owned catalog lookups and operations needed while drawing the Keywording box.
pub trait Host {
    /// The Add keyword box's offers for `typed`, excluding keywords all selected photos have.
    fn completions(&mut self, current: &[String], typed: &str) -> Offers;
    /// Keywords typed before the last comma, each where the library would put it.
    fn typed_before(&mut self, text: &str) -> Vec<String>;
    /// Every keyword in the Add keyword box's text, split at commas, where the library would put it.
    fn typed_names(&mut self, text: &str) -> Vec<String>;
    /// Give `keywords` to `ids`; true when the edit was applied and the field may clear.
    fn add_keywords(&mut self, ctx: &egui::Context, owner: &Owner, ids: &[u64], keywords: &[String]) -> bool;
    /// Parse an Enter Keywords edit against the selection's starting chips.
    fn parse_enter(&mut self, start: &[Chip], text: &str) -> Result<Entered, String>;
    /// Apply an Enter Keywords edit to the photos captured when it started; true when applied.
    fn apply_enter(&mut self, ctx: &egui::Context, owner: &Owner, ids: &[u64], entered: &Entered) -> bool;
    /// Say a parse refusal or error.
    fn error(&mut self, ctx: &egui::Context, message: &str);
}

/// Everything one pass of the Keywording box emits.
#[derive(Default)]
pub struct Output {
    pub changes: Vec<Change>,
    pub actions: Vec<Action>,
}

fn measuring(ui: &Ui) -> bool {
    form::measuring(ui)
}

fn id() -> egui::Id {
    egui::Id::unique("kw-input")
}

fn enter_id() -> egui::Id {
    egui::Id::unique("kw-enter")
}

fn cached(ctx: &egui::Context) -> InputOwner {
    ctx.data(|d| d.get_temp::<InputOwner>(id().with("owner"))).unwrap_or_default()
}

#[derive(Clone, Default)]
struct InputOwner {
    library: u64,
    photos: Vec<u64>,
    pass: Option<u64>,
    epoch: u64,
}

impl InputOwner {
    fn prepare(&mut self, library: u64, photos: &[u64], pass: u64) -> (bool, bool) {
        let mut photos = photos.to_vec();
        photos.sort_unstable();
        photos.dedup();
        let changed = self.library != library || self.photos != photos;
        let interrupted = self.pass.is_none_or(|p| p != pass && p.checked_add(1) != Some(pass));
        let restart = changed || interrupted;
        if restart {
            self.epoch = self.epoch.wrapping_add(1);
        }
        self.library = library;
        self.photos = photos;
        self.pass = Some(pass);
        (changed, restart)
    }

    fn field(&self) -> egui::Id {
        text_field::id("field:keyword").with(self.epoch)
    }
}

/// Whether the currently drawn Add keyword field owns keyboard focus.
pub fn field_focused(ctx: &egui::Context) -> bool {
    let owner = cached(ctx);
    owner.pass.is_some() && focused(ctx, owner.field())
}

fn focused(ctx: &egui::Context, field: egui::Id) -> bool {
    craft::ui::runtime::focus::focused_rec(ctx).is_some_and(|rec| rec.stop.id == field)
}

fn painter_field(ui: &mut Ui, text: &Labels, body: &mut String, options: Options<'_>) -> bool {
    let field = text_field::id("field:keywordPainter");
    let (rect, _) = ui.allocate_exact_size(vec2(130.0, 24.0), Sense::hover());
    let (shown, record) = craft::ui::runtime::inspect::record(ui, field.with("inspect"), |ui| {
        SdkTextField::new(text.text("Keyword to paint").to_owned(), Bind::bound(body))
            .id(field)
            .placeholder(text.text("Keyword to paint").to_owned())
            .limit(None)
            .select_on_focus()
            .submits()
            .show_at(ui, rect)
    });
    text_field::register_field(ui, "field:keywordPainter", &shown.response, record.as_deref(), options.menu);
    if !measuring(ui)
        && (shown.submitted || shown.escaped)
        && let Some(stop) = craft::ui::runtime::focus::focused_rec(ui.ctx()).filter(|rec| rec.stop.id == field)
    {
        ui.memory_mut(|m| m.surrender_focus(stop.stop.root));
    }
    shown.submitted
}

/// The Add keyword box: the framework's shared field, its offers under it, and Return/arrows/Esc.
fn add_field(ui: &mut Ui, model: &Model, host: &mut dyn Host, text: &Labels, options: Options<'_>, out: &mut Output) {
    if measuring(ui) {
        let draft: String = ui.data(|d| d.get_temp(id())).unwrap_or_default();
        SdkTextField::new(text.text("Add keyword").to_owned(), Bind::given(draft))
            .placeholder(text.text("Add keyword").to_owned())
            .limit(None)
            .submits()
            .sizing(Sizing::FillWidth)
            .show(ui);
        return;
    }
    let kid = id();
    let mut body = ui.data_mut(|d| d.get_temp::<String>(kid).unwrap_or_default());
    let owner_key = kid.with("owner");
    let mut owner: InputOwner = ui.data(|d| d.get_temp(owner_key)).unwrap_or_default();
    let (changed, restart) = owner.prepare(model.owner.library, &model.owner.selected, ui.ctx().cumulative_pass_nr());
    if changed {
        // Never retarget an unfinished draft to newly selected photos or a different library.
        body.clear();
    }
    if restart {
        // Same-owner reopening keeps the typed text, but never revives an old offer or focus.
        ui.data_mut(|d| {
            d.remove::<(String, Option<String>, Rect, u64, bool)>(egui::Id::unique("kw-offers"));
            d.remove::<u64>(egui::Id::unique("kw-begin"));
        });
    }
    ui.data_mut(|d| d.insert_temp(owner_key, owner.clone()));
    let field = owner.field();
    let oid = egui::Id::unique("kw-offers");
    let pass = ui.ctx().cumulative_pass_nr();
    let (typed_then, at_then, drawn, drawn_pass, hidden): (String, Option<String>, Rect, u64, bool) =
        ui.data(|d| d.get_temp(oid)).unwrap_or((String::new(), None, Rect::NOTHING, 0, false));
    let last_frame = drawn_pass.checked_add(1) == Some(pass);
    let clicking =
        last_frame && ui.input(|i| (i.pointer.any_down() || i.pointer.any_released()) && i.pointer.interact_pos().is_some_and(|p| drawn.contains(p)));
    let typed = typing(&body).to_string();
    let offers = ((focused(ui.ctx(), field) || clicking) && !(last_frame && hidden))
        .then(|| host.completions(&model.have, &typed))
        .filter(|o| !o.keywords.is_empty() || o.create.is_some());
    let mut at = at_then.filter(|k| typed_then == typed && offers.as_ref().is_some_and(|o| o.keywords.contains(k)));
    let mut picked = None;
    if let Some(o) = offers.as_ref().filter(|o| !o.keywords.is_empty()) {
        let pressed = |ui: &mut Ui, key: egui::Key| {
            ui.input_mut(|i| {
                let plain =
                    |e: &egui::Event| matches!(e, egui::Event::Key { key: k, pressed: true, modifiers, .. } if *k == key && modifiers.is_none());
                let found = i.events.iter().any(plain);
                i.events.retain(|e| !plain(e));
                found
            })
        };
        let line = at.as_ref().and_then(|k| o.keywords.iter().position(|x| x == k));
        if pressed(ui, egui::Key::ArrowDown) {
            let next = line.map_or(0, |a| a.saturating_add(1)).min(o.keywords.len().saturating_sub(1));
            at = o.keywords.get(next).cloned();
        } else if pressed(ui, egui::Key::ArrowUp) {
            at = line.and_then(|a| a.checked_sub(1)).and_then(|a| o.keywords.get(a).cloned());
        }
        if let Some(k) = &at
            && pressed(ui, egui::Key::Enter)
        {
            picked = Some(Picked::Keyword(k.clone()));
        }
    }
    let bid = egui::Id::unique("kw-begin");
    let begin = ui.data_mut(|d| d.remove_temp::<u64>(bid)).is_some_and(|asked| asked.checked_add(1) == Some(pass));
    let asked = model.focus_keywords.is_some_and(|at| pass <= at.saturating_add(FOCUS_PASSES));
    if model.focus_keywords.is_some() {
        out.actions.push(Action::ConsumeFocus);
    }
    if begin || asked {
        craft::ui::runtime::focus::request(ui.ctx(), FocusTarget::Id(field));
    }
    let (r, record) = craft::ui::runtime::inspect::record(ui, field.with("inspect"), |ui| {
        SdkTextField::new(text.text("Add keyword").to_owned(), Bind::bound(&mut body))
            .id(field)
            .placeholder(text.text("Add keyword").to_owned())
            .limit(None)
            .submits()
            .sizing(Sizing::FillWidth)
            .show(ui)
    });
    let field_rect = text_field::register_field(ui, "field:keyword", &r.response, record.as_deref(), options.menu);
    if begin || asked {
        craft::ui::runtime::focus::request(ui.ctx(), FocusTarget::Id(field));
    }
    if asked {
        ui.scroll_to_rect(field_rect, None);
    }
    let in_sight = field_rect.is_positive() && ui.clip_rect().contains(field_rect.center());
    let mut drawn = Rect::NOTHING;
    if !in_sight {
        picked = None;
    }
    if offers.is_none() {
        r.response.clone().on_hover_text(text.text("Separate several keywords with commas. Return gives them to the selected photos."));
    }
    if let Some(o) = offers.as_ref().filter(|_| in_sight) {
        let (clicked, rect) = offers_below(ui, field_rect, o, at.as_deref(), text);
        drawn = rect;
        picked = picked.or(clicked);
    }
    ui.data_mut(|d| d.insert_temp(oid, (typed.clone(), at, drawn, pass, !in_sight)));
    let returned = r.submitted && !body.trim().is_empty();
    let adding: Option<Vec<String>> = match picked {
        Some(Picked::Keyword(k)) => {
            let mut kws = host.typed_before(&body);
            kws.push(k);
            Some(kws)
        }
        Some(Picked::Typed) => Some(host.typed_names(&body)),
        None if returned => Some(host.typed_names(&body)),
        None => None,
    };
    if let Some(kws) = adding
        && host.add_keywords(ui.ctx(), &model.owner, &model.owner.selected, &kws)
    {
        body.clear();
        if !returned {
            ui.data_mut(|d| d.insert_temp(bid, pass));
        }
    }
    if (r.submitted || r.escaped)
        && let Some(stop) = craft::ui::runtime::focus::focused_rec(ui.ctx()).filter(|rec| rec.stop.id == field)
    {
        ui.memory_mut(|m| m.surrender_focus(stop.stop.root));
    }
    ui.data_mut(|d| d.insert_temp(kid, body));
}

/// What was chosen from the offers under the Add keyword box.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Picked {
    Keyword(String),
    Typed,
}

fn offers_below(ui: &Ui, below: Rect, offers: &Offers, at: Option<&str>, text: &Labels) -> (Option<Picked>, Rect) {
    use egui::Align2;
    const SEP: char = '|';
    let t = Tokens::get(ui.ctx());
    let mut picked = None;
    let width = (below.width() - 10.0).max(60.0);
    let window = ui.ctx().content_rect();
    let create = usize::from(offers.create.is_some());
    let fits = |room: f32| {
        let lines = (room - 2.0 - if create > 0 && !offers.keywords.is_empty() { 17.0 } else { 10.0 }) / 24.0;
        if lines.is_finite() && lines >= 1.0 { lines as usize } else { 0 }
    };
    let wanted = offers.keywords.len().saturating_add(create);
    let (under, above) = (fits(window.bottom() - below.bottom()), fits(below.top() - window.top()));
    let over = under < wanted && above > under;
    let room = (if over { above } else { under }).clamp(1, wanted.max(1));
    let count = room.saturating_sub(create).min(offers.keywords.len());
    let lit = at.and_then(|k| offers.keywords.iter().position(|x| x == k));
    let first = lit.map_or(0, |a| a.saturating_add(1).saturating_sub(count)).min(offers.keywords.len().saturating_sub(count));
    let listed = offers.keywords.iter().skip(first).take(count);
    let area = egui::Area::new(egui::Id::unique("keyword-offers")).order(egui::Order::Foreground).constrain(true);
    let area = if over {
        area.pivot(Align2::LEFT_BOTTOM).fixed_pos(below.left_top() - vec2(0.0, 2.0))
    } else {
        area.fixed_pos(below.left_bottom() + vec2(0.0, 2.0))
    };
    let shown = area.show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).inner_margin(4.0).show(ui, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            let line = |ui: &mut Ui, id: egui::Id, name: &str, place: &str, said: &str, lit: bool, tip: Option<String>| {
                let (r, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
                let shown_name = chip_label(name, false, width - 16.0, |s| ui.painter().layout_no_wrap(s.to_string(), t.font(13.0), t.text).size().x);
                let text_line = if place.is_empty() { shown_name } else { format!("{shown_name}   ·   {}", place.replace(SEP, " › ")) };
                let mut button =
                    Button::new(said.to_owned()).painted(text_line).id(id).variant(craft::theme::Variant::GHOST).align(HAlign::Start).selected(lit);
                if let Some(tip) = tip {
                    button = button.tooltip(tip);
                }
                let shown = button.show_at(ui, r);
                (r, shown)
            };
            for k in listed {
                let (place, name) = k.rsplit_once(SEP).unwrap_or(("", k));
                let whole = k.replace(SEP, " › ");
                let lit = at == Some(k.as_str());
                let (_, shown) = line(ui, egui::Id::unique(("keyword-offer", k.to_lowercase())), name, place, &whole, lit, None);
                if !measuring(ui) {
                    registry::register_response(format!("kwComplete:{k}"), shown.response.rect, &shown.response);
                    if lit {
                        registry::register_response(format!("kwCompleteAt:{k}"), shown.response.rect, &shown.response);
                    }
                    if shown.clicked() {
                        picked = Some(Picked::Keyword(k.clone()));
                    }
                }
            }
            if let Some(new) = &offers.create {
                if count > 0 {
                    ui.add_space(3.0);
                    Divider::horizontal().show(ui);
                    ui.add_space(3.0);
                }
                let (place, name) = new.rsplit_once(SEP).unwrap_or(("", new));
                let whole = new.replace(SEP, " › ");
                let (place, said) = if place.is_empty() {
                    (text.text("new keyword").to_string(), text.format("Create the keyword “{name}”", &[("name", whole.clone())]))
                } else {
                    let inside = place.replace(SEP, " › ");
                    (
                        text.format("new, inside {parent}", &[("parent", inside)]),
                        text.format("Create the keyword “{name}”", &[("name", whole.clone())]),
                    )
                };
                let tip = at.is_none().then(|| text.text("Return creates this keyword and gives it to the selected photos").to_owned());
                let (_, shown) = line(ui, egui::Id::unique("keyword-offer-create"), name, &place, &said, false, tip);
                if !measuring(ui) {
                    registry::register_response("kwCompleteCreate", shown.response.rect, &shown.response);
                    if shown.clicked() {
                        picked = Some(Picked::Typed);
                    }
                }
            }
        });
    });
    (picked, shown.response.rect)
}

fn note(ui: &mut Ui, text: String, role: TypeRole, shade: Shade) -> egui::Response {
    Text::new(text).role(role).shade(shade).show(ui)
}

fn view_switch(ui: &mut Ui, view: &mut View, text: &Labels, out: &mut Output) {
    let real = !measuring(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (target, id, label) in [
            (View::Enter, "enter", "Enter Keywords"),
            (View::Keywords, "keywords", "Keywords"),
            (View::Containing, "containing", "& Containing"),
            (View::WillExport, "willExport", "Will Export"),
        ] {
            let key = format!("keywordView:{id}");
            let shown = craft::ui::buttons::ToggleButton::new(text.text(label).to_owned(), Bind::given(*view == target))
                .id_salt(&key)
                .size(craft::theme::ControlSize::Sm)
                .show(ui);
            if !real {
                continue;
            }
            registry::register_response(key, shown.response.rect, &shown.response);
            if ui.is_enabled() && shown.events.committed().is_some() && *view != target {
                *view = target;
                out.actions.push(Action::View(target));
            }
        }
    });
}

fn names_row(ui: &mut Ui, model: &Model, view: View, text: &Labels) {
    let export = view == View::WillExport;
    if model.names.is_empty() {
        let message = if export { "No keywords are exported" } else { "No keywords yet" };
        note(ui, text.text(message).to_owned(), TypeRole::Body, Shade::Muted);
        return;
    }
    let prefix = if export { "keywordExport" } else { "keywordContaining" };
    ui.horizontal_wrapped(|ui| {
        for n in model.names.iter() {
            let tip = if n.on_all() {
                n.path.clone()
            } else {
                let count = text.format("On {have} of {of} selected photos", &[("have", n.have.to_string()), ("of", n.of.to_string())]);
                format!("{}\n{count}", n.path)
            };
            let drawn =
                chip(ui, ChipView { path: &n.path, name: &n.path, partial: !n.on_all(), cross: false, row_w: ui.max_rect().width(), tip, text });
            if !measuring(ui) {
                registry::register_response(format!("{prefix}:{}", n.path), drawn.body.rect, &drawn.body);
            }
        }
    });
}

fn chip_size(ui: &mut Ui, name: &str, partial: bool, cross: bool, row_w: f32) -> (String, f32) {
    let font = Tokens::get(ui.ctx()).font(13.0);
    let room = (row_w - chip_edges(cross)).max(24.0);
    let measure = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), egui::Color32::WHITE).size().x;
    let shown = chip_label(name, partial, room, measure);
    let w = if cross { chip_button_width(ui, name, &shown) + CROSS_W } else { measure(&shown) + chip_edges(cross) };
    (shown, w)
}

fn chip_button_width(ui: &mut Ui, name: &str, shown: &str) -> f32 {
    let child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
    Button::new(name.to_owned()).painted(shown.to_owned()).size(craft::theme::ControlSize::Sm).measure_in(&child, craft::behavior::Proposal::Ideal).x
}

struct Drawn {
    body: egui::Response,
    cross: Option<egui::Response>,
    removed: bool,
}

struct ChipView<'a> {
    path: &'a str,
    name: &'a str,
    partial: bool,
    cross: bool,
    row_w: f32,
    tip: String,
    text: &'a Labels,
}

fn chip(ui: &mut Ui, view: ChipView<'_>) -> Drawn {
    use egui::{pos2, vec2};
    let ChipView { path, name, partial, cross, row_w, tip, text } = view;
    let (shown, w) = chip_size(ui, name, partial, cross, row_w);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
    let id = egui::Id::unique(("keyword-chip", path.to_lowercase(), cross));
    let full = path.replace('|', " › ");
    if !cross {
        let body = Badge::new(shown).id(id).variant(craft::theme::Variant::SECONDARY).tooltip(tip).show_at(ui, rect);
        return Drawn { body, cross: None, removed: false };
    }
    let body = Rect::from_min_max(rect.min, pos2(rect.right() - CROSS_W, rect.bottom()));
    let end = Rect::from_min_max(pos2(rect.right() - CROSS_W, rect.top()), rect.max);
    let mut name =
        Button::new(full.clone()).painted(shown).id(id).size(craft::theme::ControlSize::Sm).align(HAlign::Start).tooltip(tip).show_at(ui, rect);
    name.response.rect = body;
    name.response.interact_rect = name.response.interact_rect.intersect(body);
    let said = text.format("Remove “{name}”", &[("name", full)]);
    let x = IconButton::new(IconSpec::svg(craft::behavior::IconId::new("close")))
        .id(id.with("remove"))
        .label(said)
        .tooltip(text.text("Remove from Selected Photos").to_owned())
        .show_at(ui, end);
    let removed = !measuring(ui) && ui.is_enabled() && x.clicked();
    Drawn { body: name.response, cross: Some(x.response), removed }
}

fn chip_tip(c: &Chip, text: &Labels) -> String {
    let full = c.path.replace('|', " › ");
    if c.on_all() {
        full
    } else {
        let n = text.format("On {have} of {of} selected photos", &[("have", c.have.to_string()), ("of", c.of.to_string())]);
        format!("{full}\n{n}")
    }
}

fn chip_menu_item(ui: &mut Ui, id: &str, label: &str) -> bool {
    let row = MenuItem::new(label.replace('&', "&&")).id_salt(id).show(ui);
    if measuring(ui) {
        return false;
    }
    registry::register_response(format!("keywordChipMenu:{id}"), row.response.rect, &row.response);
    row.ran
}

fn chip_menu(ui: &mut Ui, c: &Chip, owner: &Owner, text: &Labels, out: &mut Output) {
    if !c.on_all() && chip_menu_item(ui, "add", text.text("Add to All Selected Photos")) {
        out.changes.push(Change::Add { owner: owner.clone(), keyword: c.path.clone() });
    }
    if chip_menu_item(ui, "remove", text.text("Remove from Selected Photos")) {
        out.changes.push(Change::Remove { owner: owner.clone(), path: c.path.clone(), have: c.have });
    }
    if chip_menu_item(ui, "show", text.text("Show Photos with Keyword")) {
        out.actions.push(Action::ShowPhotos { path: c.path.clone() });
    }
    Divider::horizontal().show(ui);
    if chip_menu_item(ui, "edit", text.text("Edit Keyword Tag…")) {
        out.actions.push(Action::EditKeyword { path: c.path.clone() });
    }
}

fn chip_acts(ui: &mut Ui, model: &Model, c: &Chip, drawn: Drawn, text: &Labels, out: &mut Output) {
    if !measuring(ui) {
        registry::register_response(format!("keywordChip:{}", c.path), drawn.body.rect, &drawn.body);
        if !c.on_all() {
            registry::register_response(format!("keywordChipPartial:{}", c.path), drawn.body.rect, &drawn.body);
        }
        if let Some(x) = &drawn.cross {
            registry::register_response(format!("keywordChipRemove:{}", c.path), x.rect, x);
        }
    }
    if drawn.removed {
        out.changes.push(Change::Remove { owner: model.owner.clone(), path: c.path.clone(), have: c.have });
    }
    if measuring(ui) || (drawn.body.secondary_clicked() && registry::carrying(ui.ctx())) {
        return;
    }
    let c = c.clone();
    let owner = model.owner.clone();
    Menu::context(text.text("Keyword").to_owned(), &drawn.body).id_salt(("keyword-chip-menu", c.path.to_lowercase())).show(ui, |ui, _| {
        chip_menu(ui, &c, &owner, text, out);
    });
}

fn more_or_fewer(ui: &mut Ui, line: &Line, selection: u64, text: &Labels, out: &mut Output) {
    match line {
        Line::More(n) => {
            ui.add_space(6.0);
            let label = text.format("+{n} more", &[("n", n.to_string())]);
            let shown = Button::new(label)
                .id(egui::Id::unique(("keyword-chips-more", selection)))
                .size(craft::theme::ControlSize::Sm)
                .tooltip(text.text("Show every keyword of the selected photos").to_owned())
                .show(ui);
            if !measuring(ui) {
                registry::register_response("keywordChipsMore", shown.response.rect, &shown.response);
                if ui.is_enabled() && shown.clicked() {
                    out.actions.push(Action::ChipsAll(Some(selection)));
                }
            }
        }
        Line::Fewer => {
            ui.add_space(6.0);
            let shown = Button::new(text.text("Show fewer").to_owned())
                .id(egui::Id::unique(("keyword-chips-fewer", selection)))
                .size(craft::theme::ControlSize::Sm)
                .show(ui);
            if !measuring(ui) {
                registry::register_response("keywordChipsFewer", shown.response.rect, &shown.response);
                if ui.is_enabled() && shown.clicked() {
                    out.actions.push(Action::ChipsAll(None));
                }
            }
        }
        Line::Heading(_) | Line::Chips(..) => {}
    }
}

fn chip_paths(ui: &mut Ui, model: &Model, text: &Labels, out: &mut Output) {
    let avail = ui.available_width();
    let chips = &model.chips;
    let all = model.show_all;
    let planned = if all { chips.len() } else { chips.len().min(measured(avail)) };
    let widths: Vec<f32> = chips.iter().take(planned).map(|c| chip_size(ui, &c.path, !c.on_all(), true, avail).1).collect();
    for (i, line) in path_lines(widths, chips.len(), avail, GAP, all).into_iter().enumerate() {
        match line {
            Line::Chips(_, row) => {
                ui.add_space(if i == 0 { 0.0 } else { 4.0 });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for c in chips.get(row).into_iter().flatten() {
                        let drawn = chip(
                            ui,
                            ChipView { path: &c.path, name: &c.path, partial: !c.on_all(), cross: true, row_w: avail, tip: chip_tip(c, text), text },
                        );
                        chip_acts(ui, model, c, drawn, text, out);
                    }
                });
            }
            Line::Heading(_) => {}
            other => more_or_fewer(ui, &other, model.selection_key, text, out),
        }
    }
}

fn chip_groups(ui: &mut Ui, model: &Model, text: &Labels, out: &mut Output) {
    let avail = ui.available_width();
    let groups = &model.groups;
    let all = model.show_all;
    let limit = measured(avail);
    let mut measured_count = 0_usize;
    let sizes: Vec<(bool, Vec<f32>)> = groups
        .iter()
        .map(|g| {
            let widths = g
                .chips
                .iter()
                .map(|(name, c)| {
                    measured_count = measured_count.saturating_add(1);
                    if all || measured_count <= limit { chip_size(ui, name, !c.on_all(), true, avail).1 } else { avail }
                })
                .collect();
            (!g.parent.is_empty(), widths)
        })
        .collect();
    for (i, line) in lines(&sizes, avail, GAP, all).into_iter().enumerate() {
        match line {
            Line::Heading(g) => {
                let Some(group) = groups.get(g) else { continue };
                ui.add_space(if i == 0 { 0.0 } else { 8.0 });
                let (r, _) = ui.allocate_exact_size(vec2(avail, 18.0), Sense::hover());
                let full = group.parent.replace('|', " › ");
                Text::new(full).role(TypeRole::Caption).shade(Shade::Muted).elide(Elide::Start).show_at(ui, r);
                if !measuring(ui) {
                    registry::register(ui, format!("keywordGroup:{}", group.parent), r);
                }
            }
            Line::Chips(g, row) => {
                let Some(group) = groups.get(g) else { continue };
                ui.add_space(if i == 0 { 0.0 } else { 4.0 });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for (name, c) in group.chips.get(row).into_iter().flatten() {
                        let drawn =
                            chip(ui, ChipView { path: &c.path, name, partial: !c.on_all(), cross: true, row_w: avail, tip: chip_tip(c, text), text });
                        chip_acts(ui, model, c, drawn, text, out);
                    }
                });
            }
            other => more_or_fewer(ui, &other, model.selection_key, text, out),
        }
    }
}

fn chip_row(ui: &mut Ui, model: &Model, text: &Labels, out: &mut Output) {
    if model.chips.is_empty() {
        let r = note(ui, text.text("No keywords yet").to_owned(), TypeRole::Body, Shade::Muted);
        if !measuring(ui) {
            registry::register_response("keywordChipsEmpty", r.rect, &r);
        }
        return;
    }
    match model.layout {
        Layout::Grouped => chip_groups(ui, model, text, out),
        Layout::Paths => chip_paths(ui, model, text, out),
    }
}

fn scope(ui: &mut Ui, model: &Model, text: &Labels) {
    if model.selected_photos < 2 {
        return;
    }
    let said = text.format("Keywords of {n} selected photos", &[("n", model.selected_photos.to_string())]);
    let r = note(ui, said, TypeRole::Caption, Shade::Normal);
    if !measuring(ui) {
        registry::register_response("keywordScope", r.rect, &r);
    }
    ui.add_space(4.0);
}

/// The Enter Keywords box's field draft handling.
fn enter_keywords(ui: &mut Ui, model: &Model, host: &mut dyn Host, text: &Labels, options: Options<'_>) {
    let id = enter_id();
    let chips = model.chips.clone();
    if measuring(ui) {
        let mut body = ui.data(|d| d.get_temp::<Draft>(id)).map(|draft| draft.text).unwrap_or_else(|| entered_text(&chips));
        let _ = text_field::TextField::multiline(ENTER_FIELD, &mut body)
            .hint(text.text("Keywords, separated by commas"))
            .label(text.text("Enter Keywords"))
            .rows(2)
            .width(f32::INFINITY)
            .show(ui, options);
        return;
    }
    let fid = text_field::id(ENTER_FIELD);
    let frame = ui.ctx().cumulative_frame_nr();
    let drawn_key = id.with("drawn-frame");
    let drawn_before = ui.data(|d| d.get_temp::<u64>(drawn_key)).is_some_and(|last| frame <= last.saturating_add(1));
    ui.data_mut(|d| d.insert_temp(drawn_key, frame));
    let kept: Option<Draft> = ui.data(|d| d.get_temp(id));
    if !drawn_before && kept.is_some() {
        text_field::blur_id(ui.ctx(), fid);
    }
    let focused = drawn_before && text_field::has_focus_id(ui.ctx(), fid);
    if kept.as_ref().is_some_and(|e| !e.is_for(&model.owner)) && focused {
        text_field::blur_id(ui.ctx(), fid);
    }
    let kept = kept.filter(|e| e.is_for(&model.owner));
    let left_undrawn = !focused && kept.as_ref().is_some_and(|e| !e.refused);
    let (kept, mut body) = match kept {
        Some(mut e) => {
            let text = std::mem::take(&mut e.text);
            (Some(e), text)
        }
        None => (None, entered_text(&chips)),
    };
    let returned = focused
        && !measuring(ui)
        && ui.input_mut(|i| {
            let plain =
                |e: &egui::Event| matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. } if modifiers.is_none());
            let found = i.events.iter().any(plain);
            i.events.retain(|e| !plain(e));
            found
        });
    let r = text_field::TextField::multiline(ENTER_FIELD, &mut body)
        .hint(text.text("Keywords, separated by commas"))
        .label(text.text("Enter Keywords"))
        .rows(2)
        .width(f32::INFINITY)
        .show(ui, options);
    r.response.clone().on_hover_text(
        text.text("Return applies the edit to the selected photos; Esc gives it up. An asterisk marks a keyword only some of them have."),
    );
    if measuring(ui) {
        return;
    }
    if r.cancelled() {
        ui.data_mut(|d| d.remove::<Draft>(id));
        return;
    }
    let apply = returned || r.committed() || (left_undrawn && !r.editing);
    if !apply && !r.editing && !returned && !kept.as_ref().is_some_and(|e| e.refused) {
        ui.data_mut(|d| d.remove::<Draft>(id));
        return;
    }
    let mut edit = match kept {
        Some(mut e) => {
            e.text = body;
            e
        }
        None => Draft::new(body, chips.clone(), model.owner.clone()),
    };
    let mut done = false;
    if apply {
        let applied = apply_enter(ui.ctx(), host, text, &edit);
        edit.refused = !applied;
        done = applied;
        if applied && returned {
            text_field::blur_id(ui.ctx(), fid);
        }
    }
    if !done && (r.editing || returned || edit.refused) {
        ui.data_mut(|d| d.insert_temp(id, edit));
    } else {
        ui.data_mut(|d| d.remove::<Draft>(id));
    }
}

fn apply_enter(ctx: &egui::Context, host: &mut dyn Host, text: &Labels, draft: &Draft) -> bool {
    match host.parse_enter(&draft.start, &draft.text) {
        Ok(entered) if entered.is_empty() => true,
        Ok(entered) => host.apply_enter(ctx, &draft.owner, &draft.ids, &entered),
        Err(name) => {
            let message = text.format("A keyword name can't end with an asterisk: “{name}”", &[("name", name)]);
            host.error(ctx, &message);
            false
        }
    }
}

/// Whether a held Enter Keywords edit exists in the context.
pub fn has_enter_draft(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<Draft>(enter_id())).is_some()
}

/// Whether a held Enter Keywords edit still expects to be applied: refused text waits for the
/// person to put it right rather than being retried when the box folds.
pub fn has_pending_enter_draft(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<Draft>(enter_id()).is_some_and(|draft| !draft.refused))
}

/// Apply or give up the Enter Keywords edit when its box is folded or its view is left.
pub fn leave_enter(ctx: &egui::Context, host: &mut dyn Host, owner: &Owner, text: &Labels) -> bool {
    let id = enter_id();
    text_field::blur(ctx, ENTER_FIELD);
    let Some(mut draft) = ctx.data(|d| d.get_temp::<Draft>(id)) else { return false };
    if draft.is_for(owner) && !apply_enter(ctx, host, text, &draft) {
        draft.refused = true;
        ctx.data_mut(|d| d.insert_temp(id, draft));
    } else {
        ctx.data_mut(|d| d.remove::<Draft>(id));
    }
    true
}

/// Give up an Enter Keywords edit once the selection or library differs from the one it started on.
pub fn forget_stale_enter_keywords(ctx: &egui::Context, owner: &Owner) {
    let Some(draft) = ctx.data(|d| d.get_temp::<Draft>(enter_id())) else { return };
    if !draft.is_for(owner) {
        text_field::blur(ctx, ENTER_FIELD);
        ctx.data_mut(|d| d.remove::<Draft>(enter_id()));
    }
}

fn keyword_set(ui: &mut Ui, model: &Model, text: &Labels, out: &mut Output) {
    let t = Tokens::get(ui.ctx());
    let sets: &KeywordSets = &model.sets;
    let current = sets.current.as_str();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(egui::RichText::new(text.text("Keyword Set")).size(12.5).color(t.text_dim));
        let face = if current == RECENT { text.text(RECENT) } else { current };
        let room = ui.available_width();
        dropdown_menu_sized(ui, "keywordSetCombo", text.text("Keyword Set"), face, Some(room), craft::theme::ControlSize::Sm, |ui| {
            for name in &sets.names {
                let label = if name == RECENT { text.text(name) } else { name.as_str() };
                if menu_row(ui, ("keywordSet", name.as_str()), None, label, None, name == current, true) {
                    out.changes.push(Change::UseSet { name: name.clone() });
                }
            }
            Divider::horizontal().show(ui);
            if menu_row(ui, "keywordSetMenu:edit", Some("keywordSetMenu:edit"), text.text("Edit Set…"), None, false, true) {
                let mut slots = sets.slots.clone();
                slots.resize(9, String::new());
                let named = !sets.recent;
                out.actions.push(Action::EditSet {
                    replaces: named.then(|| sets.current.clone()),
                    name: if named { sets.current.clone() } else { String::new() },
                    slots,
                });
            }
            if menu_row(ui, "keywordSetMenu:save", None, text.text("Save Current Keywords as Set…"), None, false, true) {
                out.actions.push(Action::SaveSet);
            }
            if !sets.recent {
                let label = text.format("Delete “{current}”", &[("current", sets.current.clone())]);
                if menu_row(ui, "keywordSetMenu:delete", None, &label, None, false, true) {
                    out.changes.push(Change::DeleteSet { name: sets.current.clone() });
                }
            }
        });
    });
    let kws = &sets.slots;
    if kws.is_empty() {
        let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
        let (first, last) = (shortcut_label(1, mac), shortcut_label(9, mac));
        let hint = text.format("Keywords you add appear here; {first}–{last} apply them.", &[("first", first), ("last", last)]);
        ui.label(egui::RichText::new(hint).color(t.text_dim));
        return;
    }
    let real = !measuring(ui);
    let bw = ((ui.available_width() - 8.0) / 3.0).floor().max(40.0);
    egui::Grid::new("kw-set-grid").num_columns(3).spacing([4.0, 4.0]).show(ui, |ui| {
        for (i, k) in kws.iter().enumerate() {
            if k.is_empty() {
                let (rect, _) = ui.allocate_exact_size(vec2(bw, 22.0), Sense::hover());
                let label = text.format("Keyword slot {n}, empty", &[("n", (i + 1).to_string())]);
                let shown = Button::new(label)
                    .painted(String::new())
                    .id_salt(("kw-set-slot", i))
                    .size(craft::theme::ControlSize::Sm)
                    .enabled(false)
                    .show_at(ui, rect);
                if real {
                    registry::register_response(format!("kwSetEmpty:{}", i + 1), rect, &shown.response);
                }
                if i % 3 == 2 {
                    ui.end_row();
                }
                continue;
            }
            let chip = model.chips.iter().find(|c| same(&c.path, &clean(k)));
            let on = chip.is_some_and(|c| c.on_all());
            let some = chip.is_some() && !on;
            let short = format!("{}{}", k.rsplit('|').next().unwrap_or(k), if some { " *" } else { "" });
            let (rect, _) = ui.allocate_exact_size(vec2(bw, 22.0), Sense::hover());
            let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
            let name = format!("{} — {}", k.replace('|', " › "), shortcut_label(i + 1, mac));
            let shown = Button::new(name.clone())
                .painted(short)
                .id_salt(("kw-set-slot", i))
                .size(craft::theme::ControlSize::Sm)
                .variant(craft::theme::Variant::GHOST)
                .selected(on)
                .tooltip(name)
                .show_at(ui, rect);
            if real {
                let r = &shown.response;
                registry::register_response(format!("kwSet:{}", i + 1), rect, r);
                if on {
                    registry::register_response(format!("kwSetOn:{}", i + 1), rect, r);
                } else if some {
                    registry::register_response(format!("kwSetSome:{}", i + 1), rect, r);
                }
                if shown.clicked() && ui.is_enabled() {
                    out.changes.push(Change::ToggleSet { owner: model.owner.clone(), index: i + 1 });
                }
            }
            if i % 3 == 2 {
                ui.end_row();
            }
        }
    });
}

fn painter(ui: &mut Ui, model: &Model, text: &Labels, options: Options<'_>, out: &mut Output) {
    ui.horizontal(|ui| {
        let painting = model.painting.clone();
        let mut k = model.painter_text.clone();
        let field = ui.add_enabled_ui(painting.is_none(), |ui| painter_field(ui, text, &mut k, options)).inner;
        if !measuring(ui) {
            out.actions.push(Action::PainterText(k.clone()));
        }
        let label = if painting.is_some() { text.text("Stop") } else { text.text("Paint") };
        let returned = field && painting.is_none() && !k.trim().is_empty();
        let clicked = text_button::show(ui, "keywordPaint", label, painting.is_some())
            .on_hover_text(text.text("Click photos in the grid to toggle the keyword; Esc stops"))
            .clicked();
        if (clicked || returned) && !measuring(ui) && ui.is_enabled() {
            let keyword = if painting.is_some() { None } else { Some(k) };
            out.changes.push(Change::Paint { keyword });
        }
    });
}

fn suggestion_button(ui: &mut Ui, owner: egui::Id, keyword: &str, name: &str, whole: &str, grouped: bool) -> bool {
    let real = !measuring(ui);
    let enabled = ui.is_enabled();
    let shown = Button::new(format!("+ {name}")).id(owner).size(craft::theme::ControlSize::Sm).enabled(real && enabled).show(ui);
    if real {
        registry::register_response(format!("kwSuggest:{keyword}"), shown.response.rect, &shown.response);
    }
    let eligible = real && enabled && ui.is_visible() && ui.clip_rect().intersects(shown.response.rect);
    let clicked = eligible && shown.clicked();
    if grouped {
        let _ = shown.response.on_hover_text(whole);
    }
    clicked
}

fn suggestions(ui: &mut Ui, model: &Model, text: &Labels, out: &mut Output) {
    if model.suggestions.is_empty() {
        return;
    }
    let t = Tokens::get(ui.ctx());
    ui.label(egui::RichText::new(text.text("Suggestions")).color(t.text_dim));
    let grouped = model.layout == Layout::Grouped;
    let names = if grouped { suggestion_names(&model.suggestions) } else { Vec::new() };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(if grouped { 6.0 } else { 4.0 }, 4.0);
        for (i, k) in model.suggestions.iter().enumerate() {
            let whole = k.replace('|', " › ");
            let name = names.get(i).unwrap_or(&whole);
            let owner = egui::Id::unique(("lc-keyword-suggestion", model.owner.library, model.owner.active, &model.owner.selected, k));
            if suggestion_button(ui, owner, k, name, &whole, grouped) {
                out.changes.push(Change::Add { owner: model.owner.clone(), keyword: k.clone() });
            }
        }
    });
}

/// Draw the Keywording box for `model` and return typed changes and host-state actions.
pub fn panel(ui: &mut Ui, model: &Model, host: &mut dyn Host, text: &Labels, options: Options<'_>) -> Output {
    let mut out = Output::default();
    let mut view = model.view;
    panel::padded(ui, model.workspace, |ui| {
        add_field(ui, model, host, text, options, &mut out);
        ui.add_space(8.0);
        view_switch(ui, &mut view, text, &mut out);
        if model.view == View::Enter && view != View::Enter {
            leave_enter(ui.ctx(), host, &model.owner, text);
        }
        ui.add_space(4.0);
        scope(ui, model, text);
        match view {
            View::Enter => enter_keywords(ui, model, host, text, options),
            View::Keywords => chip_row(ui, model, text, &mut out),
            View::Containing | View::WillExport => names_row(ui, model, view, text),
        }
        ui.add_space(10.0);
        keyword_set(ui, model, text, &mut out);
        ui.add_space(8.0);
        painter(ui, model, text, options, &mut out);
        ui.add_space(10.0);
        suggestions(ui, model, text, &mut out);
    });
    out
}

#[cfg(test)]
mod tests {
    use super::{ChipView, InputOwner, chip};

    /// The Add keyword field keeps its draft for reordered duplicates and restarts focus/popups
    /// for another photo set, library, or pass gap.
    #[test]
    fn owner_survives_reordered_selection_but_changes_for_another_photo_library_or_gap() {
        let mut owner = InputOwner::default();
        assert_eq!(owner.prepare(7, &[1, 2], 10), (true, true));
        let first = owner.field();
        assert_eq!(owner.prepare(7, &[2, 1, 2], 11), (false, false));
        assert_eq!(owner.field(), first);
        assert_eq!(owner.prepare(7, &[1, 2], 11), (false, false), "a second draw in the same pass is not stale");
        assert_eq!(owner.field(), first);
        assert_eq!(owner.prepare(7, &[3], 12), (true, true));
        assert_ne!(owner.field(), first);
        let second = owner.field();
        assert_eq!(owner.prepare(8, &[3], 13), (true, true));
        assert_ne!(owner.field(), second);
        let third = owner.field();
        assert_eq!(owner.prepare(8, &[3], 15), (false, true), "same owner keeps text but restarts SDK focus/popup state");
        assert_ne!(owner.field(), third);
    }

    /// Screen readers hear a chip by its whole keyword (even when cut short on screen) and its ×
    /// as removing that keyword.
    #[test]
    fn chips_describe_themselves() {
        let ctx = egui::Context::default();
        assert!(crate::install(&ctx, craft::host::target::ShellInfo::default(), false).is_ok());
        let mut fonts = egui::FontDefinitions::default();
        let family = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts.families.insert(egui::FontFamily::Name(crate::theme::FONT_SEMIBOLD.into()), family);
        ctx.set_fonts(fonts);
        crate::theme::apply_kind(&ctx, crate::theme::ThemeKind::default(), 0.0);
        ctx.enable_accesskit();
        let mut found = Vec::new();
        for _ in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_max_width(120.0);
                let path = "Places|Portugal|Lisbon|Belém tower";
                let _ = chip(
                    ui,
                    ChipView {
                        path,
                        name: "Belém tower",
                        partial: true,
                        cross: true,
                        row_w: 120.0,
                        tip: path.to_owned(),
                        text: &crate::labels::Labels::default(),
                    },
                );
            });
            out.textures_delta.clear();
            if let Some(update) = out.platform_output.accesskit_update.take() {
                found = update.nodes.iter().map(|(_, n)| (format!("{:?}", n.role()), n.label().unwrap_or_default().to_string())).collect();
            }
        }
        let has = |role: &str, label: &str| found.iter().any(|(r, l)| r == role && l == label);
        assert!(has("Button", "Places › Portugal › Lisbon › Belém tower"), "{found:?}");
        assert!(has("Button", "Remove “Places › Portugal › Lisbon › Belém tower”"), "{found:?}");
    }
}
