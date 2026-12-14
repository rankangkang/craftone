//! Reserve the controls and counts before laying out unbounded file and source names.
use crate::{LightcraftApp, i18n, state::ViewMode, theme::Tokens, widgets};
use egui::{Align, Frame, Layout, Margin, Rect, RichText, Ui, pos2, vec2};
use lightcraft_catalog::{Flag, RatingOp};
use serde_json::json;

fn filters(app: &mut LightcraftApp, ui: &mut Ui) {
    let f = &app.session.filter;
    let pick = f.flag == Some(Flag::Pick);
    let four = f.rating == 4 && f.rating_op == RatingOp::AtLeast;
    let unrated = f.rating == 0 && f.rating_op == RatingOp::Exactly;
    for (id, label, on, patch) in [
        ("picks", "Picks", pick, json!({"flag":if pick{None}else{Some("pick")},"flags":[]})),
        ("four", "★★★★+", four, json!({"rating":if four{0}else{4},"ratingOp":"atLeast"})),
        ("unrated", "Unrated", unrated, json!({"rating":0,"ratingOp":if unrated{"atLeast"}else{"exactly"}})),
    ] {
        let t = Tokens::get(ui.ctx());
        let response = ui.selectable_label(on, RichText::new(i18n::tr(label)).font(t.font(12.)).color(if on { t.accent } else { t.text_label }));
        super::material::key_edges(ui, &t, &response, on);
        widgets::register_response(format!("workspace:filter:{id}"), response.rect, &response);
        if response.clicked()
            && let Err(e) = app.run("library.filter", patch)
        {
            app.toast_error(ui.ctx(), e);
        }
    }
}

pub(crate) fn show(app: &mut LightcraftApp, ui: &mut Ui, library: bool) {
    let t = Tokens::get(ui.ctx());
    let grid = matches!(app.ui.view, ViewMode::PhotoGrid | ViewMode::SquareGrid);
    let focus = app.ui.focus_search;
    if !library && !focus && !ui.memory(|m| m.has_focus(crate::text_field::id("field:search"))) {
        return;
    }
    if grid {
        if focus && (!super::expanded(&app.ui, super::FilterPage::Text) || app.session.filters_off() || !app.ui.filter_bar) {
            super::bar::execute(app, ui, "workspace.filterText");
        }
        if app.ui.filter_bar {
            grid_header(app, ui, &t);
        }
        return;
    }
    let frame = Frame::NONE.fill(super::material::surround(ui)).inner_margin(Margin::symmetric(12, 0));
    let comparing = library && app.ui.view == ViewMode::Compare;
    egui::Panel::top("workspace-source").exact_size(if comparing { 36. } else { 30. }).frame(frame).show(ui, |ui| {
        let r = ui.max_rect();
        let editing = focus || ui.memory(|m| m.has_focus(crate::text_field::id("field:search")));
        let search = editing || (library && (!comparing || r.width() > 760.));
        let field_width = if search && r.width() > 490. { (r.width() * 0.26).clamp(120., 260.) } else { 0. };
        let mut end = r.right();
        if field_width > 0. {
            let field = Rect::from_center_size(pos2(end - field_width / 2. - 32., r.center().y), vec2(field_width, 26.));
            crate::panels::topbar::search_field(app, ui, &t, field);
            crate::panels::topbar::filter_button(app, ui, &t, field);
            end = field.left() - 8.;
        }
        let space = Rect::from_min_max(r.min, pos2(end, r.bottom()));
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(space).layout(Layout::left_to_right(Align::Center)));
        row.set_clip_rect(row.clip_rect().intersect(space));
        let width = row.available_width();
        if comparing && width >= 350. {
            super::console::comparison_tools(app, &mut row);
            return;
        }
        if let Some(p) = app.session.active().and_then(|id| app.session.catalog.photo(id)) {
            let title = &p.file_name;
            let galley = widgets::one_line(row.painter(), title, t.semibold(12.), super::material::mat_ink(ui), width * 0.7);
            let rr = row.label(galley).on_hover_text(title);
            if library {
                widgets::register_response("grid:title", rr.rect, &rr);
            }
            row.label(RichText::new(&p.format).font(t.font(11.)).color(t.text_dim));
            if let Some(reason) = &p.preview_only {
                row.colored_label(t.caution, i18n::tr("Preview only")).on_hover_text(reason);
            }
        }
    });
}

pub(super) fn filter_id(id: &str) -> egui::Id {
    egui::Id::unique(("workspace-filter", id))
}

// Move focus without applying a filter. Enter or Space activates the focused
// key, and a custom photo shortcut resumes once focus returns to the grid.
fn filter_focus(ui: &Ui, commands: &[&str]) {
    use egui::{Key, Modifiers};
    let Some(index) = ui.memory(|m| m.focused()).and_then(|focus| commands.iter().position(|id| filter_id(id) == focus)) else { return };
    let target = ui.input_mut(|input| {
        let mut pressed = |key| input.consume_key(Modifiers::NONE, key);
        if pressed(Key::ArrowLeft) {
            Some(index.saturating_sub(1))
        } else if pressed(Key::ArrowRight) {
            Some((index + 1).min(commands.len() - 1))
        } else if pressed(Key::Home) {
            Some(0)
        } else if pressed(Key::End) {
            Some(commands.len() - 1)
        } else {
            None
        }
    });
    if let Some(target) = target {
        ui.memory_mut(|m| {
            m.move_focus(egui::FocusDirection::None);
            m.request_focus(filter_id(commands[target]));
        });
    }
}

fn grid_header(app: &mut LightcraftApp, ui: &mut Ui, t: &Tokens) {
    use super::FilterPage;
    let off = app.session.filters_off() || super::filter_page(&app.ui) == Some(FilterPage::Off);
    let search = !off && super::expanded(&app.ui, FilterPage::Text);
    let frame = Frame::NONE.fill(t.chrome).inner_margin(Margin::symmetric(12, 0));
    egui::Panel::top("workspace-source").exact_size(if search { 68. } else { 34. }).frame(frame).show(ui, |ui| {
        let r = ui.max_rect();
        super::material::rail(ui, r.expand2(vec2(12., 0.)), t);
        let options = [
            ("workspace.filterText", "Text", FilterPage::Text),
            ("workspace.filterProperties", "Properties", FilterPage::Properties),
            ("workspace.filterMetadata", "Metadata", FilterPage::Metadata),
            ("workspace.filterOff", "None", FilterPage::Off),
        ];
        let widest = options
            .iter()
            .map(|(_, name, _)| ui.painter().layout_no_wrap(i18n::tr(name).to_owned(), t.semibold(12.5), t.text).size().x.ceil())
            .fold(0., f32::max);
        let width = (widest + 16.).max(68.).min((r.width() / options.len() as f32).floor().max(1.));
        let bank = Rect::from_center_size(pos2(r.center().x, r.top() + 17.), vec2(options.len() as f32 * width, 30.));
        let mut keys = ui.new_child(egui::UiBuilder::new().id_salt("filters").max_rect(bank).layout(Layout::left_to_right(Align::Center)));
        keys.spacing_mut().item_spacing.x = 0.;
        filter_focus(&keys, &options.map(|(id, _, _)| id));
        for (i, (id, label, group)) in options.into_iter().enumerate() {
            let active = if off { group == FilterPage::Off } else { super::expanded(&app.ui, group) };
            let (_, rect) = keys.allocate_space(vec2(width, 30.));
            let resp = keys.interact(rect, filter_id(id), egui::Sense::click());
            widgets::announce_selected(&resp, i18n::tr(label), active);
            widgets::register_response(format!("workspace:{id}"), resp.rect, &resp);
            super::material::mode_key(&keys, t, &resp, i18n::tr(label), active, super::material::Join::at(i, options.len()));
            let hint = if group == FilterPage::Off { "Suspend filters and keep the current criteria" } else { "Shift-click to combine filter rows" };
            resp.clone().on_hover_text(i18n::tr(hint));
            if resp.clicked()
                && let Err(e) = app.run(id, json!({"toggle":true,"extend":ui.input(|i|i.modifiers.shift)}))
            {
                app.toast_error(ui.ctx(), e);
            }
        }
        let side = bank.left() - r.left() - 10.;
        if side > 44. {
            let title = i18n::source_title(&app.session);
            let g = widgets::one_line(ui.painter(), &title, t.semibold(12.), t.text_label, side);
            let rr =
                ui.put(Rect::from_min_size(pos2(r.left(), bank.center().y - g.size().y / 2.), g.size()), egui::Label::new(g)).on_hover_text(title);
            widgets::register_response("grid:title", rr.rect, &rr);
        }
        let right = Rect::from_min_max(pos2(bank.right() + 8., r.top()), pos2(r.right(), r.top() + 34.));
        if right.width() > 50. {
            let mut tools = ui.new_child(egui::UiBuilder::new().id_salt("filter-tools").max_rect(right).layout(Layout::right_to_left(Align::Center)));
            if !off && !search && right.width() > 270. {
                filters(app, &mut tools);
            } else {
                tools.menu_button(i18n::tr("Filter"), |ui| {
                    ui.horizontal(|ui| filters(app, ui));
                });
            }
        }
        if search {
            let field = Rect::from_center_size(pos2(r.center().x - 16., r.top() + 49.), vec2((r.width() - 36.).clamp(32., 440.), 25.));
            crate::panels::topbar::search_field(app, ui, t, field);
            crate::panels::topbar::filter_button(app, ui, t, field);
        }
    });
}

pub(crate) fn filter_has_focus(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.focused()).is_some_and(|id| {
        ["workspace.filterText", "workspace.filterProperties", "workspace.filterMetadata", "workspace.filterOff"]
            .iter()
            .any(|key| id == filter_id(key))
    })
}
