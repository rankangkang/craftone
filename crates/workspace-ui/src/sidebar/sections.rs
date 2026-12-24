//! Collapsible sidebar section shell, visibility menu, pinned headers and section drag placement.
use egui::{Rect, pos2, vec2};
use lightcraft_workspace_api::sidebar::{
    AlbumDrag, SectionDrag, SectionDrop, SectionMenuAction, SectionMenuEntry, SideEvent, SideRole, SideRow, SideSpec, section_drop_before,
};
pub use lightcraft_workspace_api::sidebar::{SECTION_GAP, SECTION_HEADER, TITLE_HEIGHT};

use crate::{labels::Labels, registry::register, theme::Tokens};

use super::rows::{MenuAt, entry, heading_gutter, heading_height, host_menu, measuring, rule, side_list, tree_label_lead};

pub const KEYS: &[&str] = &["Sidebar section", "Hide This Section", "Move Up", "Move Down", "Reset Sidebar Sections"];

/// Where what the panel shows of the sidebar's content ends (screen x).
pub fn visible_right(ui: &egui::Ui) -> f32 {
    visible_right_of(ui.ctx())
}

/// [`visible_right`] for callers that only have the context.
pub fn visible_right_of(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(egui::Id::unique("left-visible-right"))).unwrap_or(f32::MAX)
}

/// The menu model for the sidebar title and section headers.
#[derive(Clone, Copy)]
pub struct SectionMenu<'a> {
    pub entries: &'a [SectionMenuEntry<'a>],
    pub reset_enabled: bool,
}

/// What a section header needs to draw itself.
#[derive(Clone, Copy)]
pub struct SectionHeaderSpec<'a> {
    pub id: &'static str,
    pub title: &'a str,
    pub rows: usize,
    pub open: bool,
    pub has_button: bool,
    /// Photo counts are on and this section may show its folded row count.
    pub show_counts: bool,
}

/// What drawing a section's own header produced.
#[derive(Clone, Debug)]
pub struct SectionHeaderOutcome {
    pub open: bool,
    /// A click folded or unfolded the section.
    pub toggled: bool,
    pub top: f32,
    pub header: Rect,
    pub menu: Option<SectionMenuAction>,
}

/// What drawing the pinned header produced.
#[derive(Clone, Debug, Default)]
pub struct PinnedOutcome {
    pub header: Option<Rect>,
    pub toggled: Option<String>,
    pub menu: Option<SectionMenuAction>,
}

/// The part of `header` kept for its button: at the visible edge, also when scrolled sideways.
pub fn header_button_rect(ui: &egui::Ui, header: Rect) -> Rect {
    let right = visible_right(ui).min(header.right());
    Rect::from_min_max(pos2(right - 50.0, header.top()), pos2(right, header.bottom()))
}

/// Draw a section's gap, hairline and collapsible header. `draw_button` runs only when the
/// section declares a header button.
pub fn section_header(
    ui: &mut egui::Ui,
    spec: SectionHeaderSpec<'_>,
    menu: SectionMenu<'_>,
    labels: &Labels,
    draw_button: impl FnMut(&mut egui::Ui, Rect, bool),
) -> SectionHeaderOutcome {
    ui.add_space(SECTION_GAP);
    let (_, header) = ui.allocate_space(vec2(ui.available_width(), SECTION_HEADER));
    let t = Tokens::get(ui.ctx());
    let edge = visible_right(ui).min(header.right());
    let y = header.top() - SECTION_GAP / 2.0;
    ui.painter().hline(header.left() + 18.0..=(edge - 18.0).max(header.left() + 18.0), y, egui::Stroke::new(1.0, t.divider));
    let show = egui::Id::unique("left-show-section");
    if let Some((asked, frame)) = ui.data(|d| d.get_temp::<(String, u64)>(show))
        && asked == spec.id
    {
        ui.data_mut(|d| d.remove::<(String, u64)>(show));
        if ui.ctx().cumulative_frame_nr().saturating_sub(frame) <= 2 {
            let view_top: f32 = ui.data(|d| d.get_temp(egui::Id::unique("left-view-top"))).unwrap_or(header.top());
            let delta = vec2(0.0, view_top - header.top());
            ui.scroll_with_delta_animation(delta, egui::style::ScrollAnimation::none());
        }
    }
    let mut outcome = section_header_at(ui, spec, header, false, menu, labels, draw_button);
    outcome.top = header.top();
    outcome
}

/// Draw an open section with nothing to list's one-line note.
pub fn empty_hint(ui: &mut egui::Ui, section: &str, hint: &str) {
    let t = Tokens::get(ui.ctx());
    let (_, r) = ui.allocate_space(vec2(ui.available_width(), lightcraft_workspace_api::sidebar::ROW_HEIGHT));
    register(ui, format!("sidebarEmpty:{section}"), r);
    let galley = ui.painter().layout_no_wrap(hint.to_owned(), t.font(12.5), t.text_dim);
    ui.painter().galley(pos2(r.left() + tree_label_lead(ui.ctx()), r.center().y - galley.size().y / 2.0), galley, t.text_dim);
}

fn section_header_at(
    ui: &mut egui::Ui,
    spec: SectionHeaderSpec<'_>,
    r: Rect,
    pinned: bool,
    menu: SectionMenu<'_>,
    labels: &Labels,
    mut draw_button: impl FnMut(&mut egui::Ui, Rect, bool),
) -> SectionHeaderOutcome {
    let id = spec.id;
    let widget = if pinned { "sidebarSectionPinned" } else { "sidebarSection" };
    let edge = r.right().min(visible_right(ui));
    let room = if spec.has_button { header_button_rect(ui, r).width() } else { 0.0 };
    let height = heading_height(ui).min(r.height());
    let start = pos2(r.left() + heading_gutter(ui), r.center().y - height / 2.0);
    let list = Rect::from_min_max(start, pos2((edge - room).max(start.x + 40.0), start.y + height));
    let open = spec.open;
    let note = (!open && spec.rows > 0 && spec.show_counts).then(|| spec.rows.to_string());
    let row = SideRow::new(format!("section:{id}"), "folder", spec.title)
        .no_icon()
        .strong()
        .role(SideRole::Title)
        .note(note)
        .group(open, format!("{widget}Chevron:{id}"))
        .unregistered();
    let salt = format!("section-{widget}-{id}");
    let mut header = ui.new_child(egui::UiBuilder::new().max_rect(list));
    let out = side_list(
        &mut header,
        SideSpec::new(&salt, labels.text("Sidebar section"), false).keep_focus().section_drag(spec.id, pinned),
        vec![row],
        labels,
    );
    let live = !measuring(ui) && ui.is_enabled();
    if live {
        register(ui, format!("{widget}:{id}"), r);
        if let Some(count) = out.shown.first().and_then(|row| row.count) {
            register(ui, format!("{widget}Count:{id}"), count);
        }
    }
    let mut toggled = false;
    let mut request = None;
    for event in &out.events {
        match event {
            SideEvent::Open { .. } | SideEvent::Activate(_) => toggled = true,
            SideEvent::Menu { key, at } => request = Some((key.clone(), MenuAt::Point(pos2(at[0], at[1])))),
        }
    }
    let open = if toggled { !open } else { open };
    let mut action = None;
    host_menu(ui, &salt, spec.title, out.response.as_ref(), request, |ui, _| {
        action = sections_menu(ui, menu, Some(id), labels);
    });
    if spec.has_button {
        draw_button(ui, r, pinned);
    }
    SectionHeaderOutcome { open, toggled, top: r.top(), header: r, menu: action }
}

/// The menu of a section's header (`on`) and of the My Photos title (`None`).
pub fn sections_menu(ui: &mut egui::Ui, menu: SectionMenu<'_>, on: Option<&str>, labels: &Labels) -> Option<SectionMenuAction> {
    let mut action = None;
    if let Some(section) = on
        && let Some(entry_model) = menu.entries.iter().find(|entry| entry.id == section)
    {
        if entry("sidebar", labels.text("Hide This Section")).widget("sidebarMenu:hide").show(ui) {
            action = Some(SectionMenuAction::Hide(section.to_owned()));
        }
        for (up, label, widget) in [(true, "Move Up", "sidebarMenu:moveUp"), (false, "Move Down", "sidebarMenu:moveDown")] {
            let enabled = if up { entry_model.can_move_up } else { entry_model.can_move_down };
            if entry("sidebar", labels.text(label)).enabled(enabled).widget(widget).show(ui) {
                action = Some(SectionMenuAction::Move { section: section.to_owned(), up });
            }
        }
        rule(ui);
    }
    for section in menu.entries.iter().filter(|section| section.available) {
        let shown = entry("sidebar-section", section.title).checked(!section.hidden).widget(format!("sidebarMenu:section:{}", section.id)).show(ui);
        if shown {
            action = Some(SectionMenuAction::Show { section: section.id.to_owned(), show: section.hidden });
        }
    }
    rule(ui);
    if entry("sidebar", labels.text("Reset Sidebar Sections")).enabled(menu.reset_enabled).widget("sidebarMenu:reset").show(ui) {
        action = Some(SectionMenuAction::Reset);
    }
    action
}

/// The header of the open section whose own header has scrolled out of sight stays at the top.
pub fn pinned_header(
    ui: &mut egui::Ui,
    placed: &[lightcraft_workspace_api::sidebar::PlacedSection<&'static str>],
    specs: &[SectionHeaderSpec<'_>],
    view_top: f32,
    menu: SectionMenu<'_>,
    labels: &Labels,
    mut draw_button: impl FnMut(&mut egui::Ui, &str, Rect, bool),
) -> PinnedOutcome {
    let pinned = placed.iter().find(|p| p.open && p.top < view_top && p.bottom > view_top);
    let rect = pinned.map(|p| {
        let top = view_top.min(p.bottom - SECTION_HEADER);
        Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=top + SECTION_HEADER)
    });
    ui.data_mut(|d| d.insert_temp(egui::Id::unique("left-pinned-rect"), rect));
    let (Some(p), Some(r)) = (pinned, rect) else {
        return PinnedOutcome::default();
    };
    let Some(spec) = specs.iter().find(|spec| spec.id == p.section) else {
        return PinnedOutcome::default();
    };
    let t = Tokens::get(ui.ctx());
    let view = ui.clip_rect();
    ui.painter().rect_filled(Rect::from_x_y_ranges(view.x_range(), r.y_range()), 0.0, t.chrome);
    ui.painter().hline(view.x_range(), r.bottom(), egui::Stroke::new(1.0, t.divider));
    let mut styled = *spec;
    styled.open = p.open;
    let id = spec.id;
    let out = section_header_at(ui, styled, r, true, menu, labels, |ui, rect, pinned| draw_button(ui, id, rect, pinned));
    let toggled = if out.toggled {
        let frame = ui.ctx().cumulative_frame_nr();
        ui.data_mut(|d| d.insert_temp(egui::Id::unique("left-show-section"), (id.to_owned(), frame)));
        ui.ctx().request_repaint();
        Some(id.to_owned())
    } else {
        None
    };
    PinnedOutcome { header: Some(r), toggled, menu: out.menu }
}

/// The My Photos title and, under it, the name of the open library.
pub fn sidebar_title(
    ui: &mut egui::Ui,
    title: &str,
    library_name: Option<&str>,
    tooltip: Option<&str>,
    menu: SectionMenu<'_>,
    labels: &Labels,
) -> Option<SectionMenuAction> {
    let (_, hr) = ui.allocate_space(vec2(ui.available_width(), TITLE_HEIGHT));
    let mut row =
        SideRow::new("sidebarTitle", "folder", title).no_icon().strong().role(SideRole::Title).unregistered().detail(library_name.map(str::to_owned));
    if let Some(tip) = tooltip {
        row = row.tip(tip);
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(hr).layout(egui::Layout::top_down(egui::Align::Min)));
    let out = side_list(&mut child, SideSpec::new("sidebar-title", title, false).flat().keep_focus(), vec![row], labels);
    if !measuring(ui) && ui.is_enabled() {
        register(ui, "sidebarTitle", hr);
        if library_name.is_some() {
            register(ui, "label:libraryName", hr);
        }
    }
    let request = out.events.iter().find_map(|event| match event {
        SideEvent::Menu { key, at } => Some((key.clone(), MenuAt::Point(pos2(at[0], at[1])))),
        _ => None,
    });
    let mut action = None;
    host_menu(ui, "sidebar-title", title, out.response.as_ref(), request, |ui, _| {
        action = sections_menu(ui, menu, None, labels);
    });
    action
}

/// Adopt the framework's active section and album drags into the host's drag state.
pub fn adopt_drags(ui: &egui::Ui, offscreen: bool, dragging_section: &mut Option<&'static str>, dragging_album: &mut Option<u64>) {
    if offscreen {
        return;
    }
    let ctx = ui.ctx();
    let down = ui.input(|i| i.pointer.primary_down());
    let (section, album) = (craft::ui::runtime::drag::active::<SectionDrag>(ctx), craft::ui::runtime::drag::active::<AlbumDrag>(ctx));
    let (section_flag, album_flag) = (egui::Id::unique("left-section-from-session"), egui::Id::unique("left-album-from-session"));
    let adopted = |flag: egui::Id| ui.data(|d| d.get_temp::<bool>(flag)).unwrap_or(false);
    match (section, *dragging_section) {
        (Some(p), None) if down => {
            *dragging_section = Some(p.section);
            ui.data_mut(|d| {
                d.insert_temp(egui::Id::unique("left-section-drag-from-pinned"), p.pinned);
                d.insert_temp(section_flag, true);
            });
        }
        (None, Some(_)) if adopted(section_flag) => {
            *dragging_section = None;
            ui.data_mut(|d| d.insert_temp(section_flag, false));
        }
        (None, None) => ui.data_mut(|d| {
            d.insert_temp(section_flag, false);
        }),
        _ => {}
    }
    match (album, *dragging_album) {
        (Some(p), None) if down => {
            *dragging_album = Some(p.0);
            ui.data_mut(|d| d.insert_temp(album_flag, true));
        }
        (None, Some(_)) if adopted(album_flag) => {
            *dragging_album = None;
            ui.data_mut(|d| d.insert_temp(album_flag, false));
        }
        (None, None) => ui.data_mut(|d| {
            d.insert_temp(album_flag, false);
        }),
        _ => {}
    }
}

/// While a section is dragged by its header, draw the placement line and return where it landed.
pub fn section_drag(
    ui: &mut egui::Ui,
    placed: &[lightcraft_workspace_api::sidebar::PlacedSection<&'static str>],
    dragging: &mut Option<&'static str>,
) -> Option<SectionDrop> {
    let dragged = (*dragging)?;
    let (released, pos) = ui.input(|i| (i.pointer.primary_released(), i.pointer.latest_pos()));
    let view = ui.clip_rect();
    let Some(pos) = pos.filter(|p| view.contains(*p)) else {
        if released {
            *dragging = None;
        }
        return None;
    };
    let before = section_drop_before(placed, pos.y);
    if released {
        *dragging = None;
        return Some(SectionDrop { section: dragged.to_owned(), before: before.map(str::to_owned) });
    }
    let y = match before {
        Some(before) => placed.iter().find(|p| p.section == before).map(|p| p.top - SECTION_GAP / 2.0),
        None => placed.last().map(|p| p.bottom + SECTION_GAP / 2.0),
    };
    if let Some(y) = y {
        let t = Tokens::get(ui.ctx());
        let line = Rect::from_min_max(pos2(view.left() + 8.0, y - 1.0), pos2(visible_right(ui).min(view.right()) - 8.0, y + 1.0));
        ui.painter().rect_filled(line, 1.0, t.accent);
        register(ui, "sidebarSectionDrop", line);
    }
    None
}

/// End a section drag that left the sidebar or lost its button.
pub fn section_drag_feedback(ctx: &egui::Context, left_panel: bool, dragging: &mut Option<&'static str>) {
    if dragging.is_none() {
        return;
    }
    if !ctx.input(|i| i.pointer.primary_down()) || !left_panel {
        *dragging = None;
        return;
    }
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
}
