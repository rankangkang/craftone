//! Host adapter for the migrated sidebar section shell, arrangement menu and section drag.
use craft::ui::contract::{Props as _, ShowContainer as _, Trigger};
use craft::ui::menu::Menu;
use egui::{Rect, vec2};
use lightcraft_workspace_api::sidebar::{PlacedSection as ApiPlacedSection, SectionMenuAction, SectionMenuEntry};
use lightcraft_workspace_runtime::sidebar as runtime;
use lightcraft_workspace_ui::sidebar::sections::{
    SectionHeaderSpec, SectionMenu, adopt_drags as adopt_sidebar_drags, header_button_rect, pinned_header as draw_pinned_header,
    section_drag as drag_section, section_drag_feedback as drag_feedback, section_header, sections_menu as draw_sections_menu,
    sidebar_title as draw_sidebar_title,
};

use lightcraft_workspace_runtime::sidebar::{is_kde_session_mount, still_listed};
#[cfg(test)]
pub(crate) use lightcraft_workspace_ui::sidebar::sections::visible_right_of;
pub(crate) use lightcraft_workspace_ui::sidebar::sections::{SECTION_GAP, SECTION_HEADER};

use super::albums::top_level_drop_target;
use super::rows::words;
use super::{Icon, LightcraftApp, SidebarSection, icon_button, json};

pub(crate) type PlacedSection = ApiPlacedSection<SidebarSection>;

/// Where a section dragged to `y` would go among the sections drawn.
#[cfg(test)]
pub(crate) fn section_drop_before(placed: &[PlacedSection], y: f32) -> Option<SidebarSection> {
    lightcraft_workspace_api::sidebar::section_drop_before(placed, y)
}

/// One sidebar section: the gap above it, its header, and (while it is open) the rows `body`
/// draws.
pub(super) fn section(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    section: SidebarSection,
    rows: usize,
    body: impl FnOnce(&mut LightcraftApp, &mut egui::Ui),
) -> PlacedSection {
    let entries = section_menu_entries(&app.ui.sidebar);
    let menu = SectionMenu { entries: &entries, reset_enabled: !app.ui.sidebar.is_default() };
    let spec = SectionHeaderSpec {
        id: section.id(),
        title: crate::i18n::tr(section.title()),
        rows,
        open: !app.ui.sidebar.is_collapsed(section),
        has_button: header_button(section).is_some(),
        show_counts: app.ui.show_counts && !(section == SidebarSection::Albums && app.ui.dragging_album.is_some()),
    };
    let text = words(ui.ctx());
    let out = section_header(ui, spec, menu, &text, |ui, rect, pinned| show_header_button(app, ui, section, rect, pinned));
    if out.toggled {
        app.ui.sidebar.set_collapsed(section, !out.open);
    }
    apply_section_action(app, ui, out.menu);
    if section == SidebarSection::Albums {
        top_level_drop_target(app, ui, out.header);
    }
    if out.open {
        let rows_from = ui.cursor().top();
        body(app, ui);
        if ui.cursor().top() <= rows_from {
            workspace_empty_hint(ui, section);
        }
    }
    PlacedSection { section, top: out.top, bottom: ui.cursor().top(), open: out.open, rows }
}

fn workspace_empty_hint(ui: &mut egui::Ui, section: SidebarSection) {
    lightcraft_workspace_ui::sidebar::sections::empty_hint(ui, section.id(), crate::i18n::tr(section.empty_hint()));
}

fn section_menu_entries(layout: &crate::sidebar::SidebarLayout) -> Vec<SectionMenuEntry<'static>> {
    layout
        .sections()
        .iter()
        .map(|state| SectionMenuEntry {
            id: state.id.id(),
            title: crate::i18n::tr(state.id.title()),
            hidden: state.hidden,
            available: state.id.available(),
            can_move_up: layout.can_move(state.id, true),
            can_move_down: layout.can_move(state.id, false),
        })
        .collect()
}

fn apply_section_action(app: &mut LightcraftApp, ui: &egui::Ui, action: Option<SectionMenuAction>) {
    let Some(action) = action else { return };
    let (command, params) = runtime::section_command(&action);
    if let Err(error) = app.run(command, params) {
        app.toast(ui.ctx(), error);
    }
}

pub(super) fn sections_menu(app: &mut LightcraftApp, ui: &mut egui::Ui, on: Option<SidebarSection>) {
    let entries = section_menu_entries(&app.ui.sidebar);
    let menu = SectionMenu { entries: &entries, reset_enabled: !app.ui.sidebar.is_default() };
    let text = words(ui.ctx());
    let action = draw_sections_menu(ui, menu, on.map(SidebarSection::id), &text);
    apply_section_action(app, ui, action);
}

pub(crate) fn pinned_header(app: &mut LightcraftApp, ui: &mut egui::Ui, placed: &[PlacedSection], view_top: f32) {
    let placed_ids: Vec<ApiPlacedSection<&'static str>> =
        placed.iter().map(|p| ApiPlacedSection { section: p.section.id(), top: p.top, bottom: p.bottom, open: p.open, rows: p.rows }).collect();
    let specs: Vec<SectionHeaderSpec<'static>> = placed
        .iter()
        .map(|p| SectionHeaderSpec {
            id: p.section.id(),
            title: crate::i18n::tr(p.section.title()),
            rows: p.rows,
            open: p.open,
            has_button: header_button(p.section).is_some(),
            show_counts: app.ui.show_counts && !(p.section == SidebarSection::Albums && app.ui.dragging_album.is_some()),
        })
        .collect();
    let entries = section_menu_entries(&app.ui.sidebar);
    let menu = SectionMenu { entries: &entries, reset_enabled: !app.ui.sidebar.is_default() };
    let text = words(ui.ctx());
    let out = draw_pinned_header(ui, &placed_ids, &specs, view_top, menu, &text, |ui, id, rect, pinned| {
        if let Some(section) = SidebarSection::from_id(id) {
            show_header_button(app, ui, section, rect, pinned);
        }
    });
    if let Some(id) = &out.toggled
        && let Some(section) = SidebarSection::from_id(id)
    {
        app.ui.sidebar.toggle_collapsed(section);
    }
    apply_section_action(app, ui, out.menu);
    if let Some(header) = out.header {
        let pinned = placed.iter().find(|p| p.open && p.top < view_top && p.bottom > view_top).map(|p| p.section);
        if pinned == Some(SidebarSection::Albums) {
            top_level_drop_target(app, ui, header);
        }
    }
}

pub(crate) fn adopt_drags(app: &mut LightcraftApp, ui: &egui::Ui) {
    let mut section = app.ui.dragging_section.map(SidebarSection::id);
    let mut album = app.ui.dragging_album;
    adopt_sidebar_drags(ui, app.drawing_offscreen, &mut section, &mut album);
    app.ui.dragging_section = section.and_then(SidebarSection::from_id);
    app.ui.dragging_album = album;
}

pub(super) fn section_drag(app: &mut LightcraftApp, ui: &mut egui::Ui, placed: &[PlacedSection]) {
    let placed_ids: Vec<ApiPlacedSection<&'static str>> =
        placed.iter().map(|p| ApiPlacedSection { section: p.section.id(), top: p.top, bottom: p.bottom, open: p.open, rows: p.rows }).collect();
    let mut dragging = app.ui.dragging_section.map(SidebarSection::id);
    let dropped = drag_section(ui, &placed_ids, &mut dragging);
    app.ui.dragging_section = dragging.and_then(SidebarSection::from_id);
    if let Some(drop) = dropped {
        let (command, params) = runtime::section_drop_command(&drop);
        if let Err(error) = app.run(command, params) {
            app.toast(ui.ctx(), error);
        }
    }
}

pub fn section_drag_feedback(app: &mut LightcraftApp, ctx: &egui::Context) {
    let mut dragging = app.ui.dragging_section.map(SidebarSection::id);
    drag_feedback(ctx, app.ui.left_panel, &mut dragging);
    app.ui.dragging_section = dragging.and_then(SidebarSection::from_id);
}

/// Side of a header's button.
const HEADER_BUTTON: f32 = 26.0;

struct HeaderButton {
    id: &'static str,
    icon: Icon,
    tooltip: &'static str,
    action: HeaderAction,
}

enum HeaderAction {
    Run(fn(&mut LightcraftApp, &egui::Context)),
    Menu(fn(&mut LightcraftApp, &mut egui::Ui)),
}

fn header_button(section: SidebarSection) -> Option<HeaderButton> {
    match section {
        SidebarSection::Albums => {
            Some(HeaderButton { id: "albumNew", icon: Icon::Plus, tooltip: "Create Album", action: HeaderAction::Menu(new_album_menu) })
        }
        SidebarSection::Keywords => {
            Some(HeaderButton { id: "keywordNew", icon: Icon::Plus, tooltip: "Create Keyword Tag", action: HeaderAction::Run(new_keyword) })
        }
        SidebarSection::Local | SidebarSection::ByDate | SidebarSection::Folders => None,
    }
}

fn show_header_button(app: &mut LightcraftApp, ui: &mut egui::Ui, section: SidebarSection, header: Rect, pinned: bool) {
    let Some(button) = header_button(section) else { return };
    let mut hdr =
        ui.new_child(egui::UiBuilder::new().max_rect(header_button_rect(ui, header)).layout(egui::Layout::right_to_left(egui::Align::Center)));
    let resp = icon_button(&mut hdr, button.id, button.icon, vec2(HEADER_BUTTON, HEADER_BUTTON), false, true, button.tooltip);
    match button.action {
        HeaderAction::Run(run) => {
            if resp.clicked() {
                run(app, ui.ctx());
            }
        }
        HeaderAction::Menu(items) => {
            Menu::new(crate::i18n::tr(button.tooltip).to_owned())
                .id_salt(("left-header-menu", button.id, pinned))
                .opened_by(&resp.response, Trigger::Click)
                .show(&mut hdr, |ui, _| items(app, ui));
        }
    }
}

fn new_keyword(app: &mut LightcraftApp, _ctx: &egui::Context) {
    let mut dialog = crate::panels::keyword_list::create_dialog_inside(app, None);
    if let crate::state::Dialog::KeywordTag { reveal, .. } = &mut dialog {
        *reveal = true;
    }
    app.ui.dialog = Some(dialog);
}

fn new_album_menu(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    use lightcraft_workspace_ui::sidebar::rows::{entry, rule};
    if entry("new-album", crate::i18n::tr("Create Album…")).show(ui) {
        app.ui.dialog = Some(crate::state::Dialog::NewAlbum { name: String::new(), folder: false, parent: None, include_selected: true, ids: None });
    }
    if entry("new-album", crate::i18n::tr("Create Smart Album…")).show(ui) {
        app.ui.dialog = Some(crate::state::Dialog::smart_rules(
            None,
            String::new(),
            lightcraft_catalog::RuleSet { rules: vec![crate::panels::rules_editor::new_rule()], ..Default::default() },
            None,
        ));
    }
    if entry("new-album", crate::i18n::tr("Create Smart Album from Filter…")).show(ui) {
        app.ui.dialog = Some(crate::state::Dialog::NewSmartAlbum { name: String::new(), parent: None });
    }
    if entry("new-album", crate::i18n::tr("Create Folder…")).show(ui) {
        app.ui.dialog = Some(crate::state::Dialog::NewAlbum { name: String::new(), folder: true, parent: None, include_selected: false, ids: None });
    }
    if app.runtime().session().catalog.album_children_are_ordered(None) {
        rule(ui);
        if entry("new-album", crate::i18n::tr("Sort Albums A–Z")).tip(crate::i18n::tr("Go back to listing them by name")).show(ui) {
            let _ = app.run("album.sort", json!({}));
        }
    }
}

pub(super) fn sidebar_title(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let library = crate::panels::settings::open_library_name(app);
    let tooltip = library.as_ref().and(app.runtime().session().library.as_ref()).map(|library| library.dir.display().to_string());
    let entries = section_menu_entries(&app.ui.sidebar);
    let menu = SectionMenu { entries: &entries, reset_enabled: !app.ui.sidebar.is_default() };
    let text = words(ui.ctx());
    let action = draw_sidebar_title(ui, crate::i18n::tr("My Photos"), library.as_deref(), tooltip.as_deref(), menu, &text);
    apply_section_action(app, ui, action);
}

/// How many library photos have no file.
pub(super) fn missing_count(app: &mut LightcraftApp, ui: &mut egui::Ui) -> (usize, bool) {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::AcqRel, Ordering::Relaxed};
    #[derive(Clone, Default)]
    struct Job {
        n: std::sync::Arc<AtomicUsize>,
        kde_mount: std::sync::Arc<AtomicBool>,
        found: std::sync::Arc<std::sync::Mutex<Option<(u64, Vec<String>)>>>,
        running: std::sync::Arc<AtomicBool>,
        at: f64,
        rev: u64,
        owed: bool,
    }
    let id = egui::Id::unique("missing-count");
    let now = ui.input(|i| i.time);
    let rev = app.runtime().session().catalog.revision;
    let mut job: Job = ui.data(|d| d.get_temp(id)).unwrap_or(Job { rev: u64::MAX, at: f64::MIN, ..Default::default() });
    if let Some((listed_at, gone)) = job.found.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() {
        let counted: Vec<&str> = if listed_at == rev {
            gone.iter().map(String::as_str).collect()
        } else {
            still_listed(&gone, &lightcraft_engine::cmd::missing::candidates(&app.runtime().session().catalog))
        };
        job.kde_mount.store(counted.iter().any(|p| is_kde_session_mount(p)), Relaxed);
        job.n.store(counted.len(), Relaxed);
    }
    let running = job.running.load(Relaxed);
    if running && job.rev != rev && !job.owed {
        super::local::fs_running_counter(ui.ctx()).fetch_add(1, AcqRel);
        job.owed = true;
        ui.data_mut(|d| d.insert_temp(id, job.clone()));
    }
    let fresh = now - job.at < 5.0 && job.rev == rev;
    if !fresh && !running {
        let paths = lightcraft_engine::cmd::missing::candidates(&app.runtime().session().catalog);
        let pending = (job.rev != rev).then(|| super::local::fs_running_counter(ui.ctx()));
        if let Some(p) = &pending
            && !job.owed
        {
            p.fetch_add(1, AcqRel);
        }
        job.owed = false;
        job.running.store(true, Relaxed);
        job.at = now;
        job.rev = rev;
        #[cfg(test)]
        let test_delay = app.missing_count_test_delay;
        let (found, running, ctx, done) = (job.found.clone(), job.running.clone(), ui.ctx().clone(), pending.clone());
        let work = move || {
            #[cfg(test)]
            if let Some(d) = test_delay {
                std::thread::sleep(d);
            }
            let gone: Vec<String> =
                if cfg!(target_arch = "wasm32") { Vec::new() } else { paths.into_iter().filter(|p| !std::path::Path::new(p).exists()).collect() };
            *found.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((rev, gone));
            running.store(false, Relaxed);
            if let Some(d) = done {
                d.fetch_sub(1, AcqRel);
            }
            ctx.request_repaint();
        };
        #[cfg(not(target_arch = "wasm32"))]
        if std::thread::Builder::new().name("lc-missing-count".into()).spawn(work).is_err() {
            job.running.store(false, Relaxed);
            if let Some(p) = &pending {
                p.fetch_sub(1, AcqRel);
            }
        }
        #[cfg(target_arch = "wasm32")]
        work();
        ui.data_mut(|d| d.insert_temp(id, job.clone()));
    }
    (job.n.load(Relaxed), job.kde_mount.load(Relaxed))
}

#[test]
fn kde_session_mount_matches_only_the_runtime_mount_component() {
    assert!(is_kde_session_mount("/run/user/1000/kio-fuse-ABC123/smb/nas/photo.jpg"));
    for ordinary in ["/mnt/nas/kio-fuse-ABC123/photo.jpg", "/run/user/1000/gvfs/photo.jpg", "/run/user/test/kio-fuse-ABC123/photo.jpg"] {
        assert!(!is_kde_session_mount(ordinary));
    }
}
