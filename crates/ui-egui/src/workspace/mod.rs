//! Default photo workspace. The host opts into this shell at construction. Its two
//! workspaces exchange panel arrangements around the same engine session.
mod actions;
pub(crate) mod auxiliary;
mod layout;
pub(crate) mod review;
pub(crate) use actions::{command, follow_results, mark};
pub(crate) use layout::{arranging, standard_layout};
mod bar;
mod console;
pub(crate) mod contact;
mod controls;
pub(crate) mod edges;
mod export;
pub(crate) mod material;
mod navigator;
mod readout;
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum FilterPage {
    #[default]
    Text,
    Properties,
    Metadata,
    Off,
}
pub(crate) fn filter_page(ui: &UiState) -> Option<FilterPage> {
    ui.workflow.as_ref().map(|w| w.filter_groups.last().copied().unwrap_or(FilterPage::Off))
}
pub(crate) fn expanded(ui: &UiState, page: FilterPage) -> bool {
    ui.workflow.as_ref().is_some_and(|w| w.filter_groups.contains(&page))
}
mod strip;

pub(crate) use bar::title;
pub(crate) use console::{console, footer, inspector, status};
pub(crate) use controls::{in_workspace, parameter_row, set_photo};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use export::preflight;
pub(crate) use export::{ExportRows, export_pages, last_batch, naming_examples, record_export};
pub(crate) use navigator::{develop_shelf, navigator, remember_view, shelf_map_visible, source_sections, sources};
pub(crate) use strip::{escape, film_focus, overlay, pinned, toggle as toggle_strip};

use crate::state::{RightPanel, ViewMode};
use crate::{LightcraftApp, Services, UiState};
use lightcraft_engine::Session;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Library,
    Develop,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Arrangement {
    #[serde(default)]
    bars: edges::Bars,
    view: ViewMode,
    left: bool,
    right: RightPanel,
    #[serde(skip)]
    right_hidden: RightPanel,
    presets: bool,
    filmstrip: bool,
    #[serde(default)]
    tool: String,
    docking: Option<crate::docking::Docked>,
}

impl Arrangement {
    fn initial(mode: Mode) -> Self {
        let library = mode == Mode::Library;
        Self {
            bars: Default::default(),
            view: if library { ViewMode::PhotoGrid } else { ViewMode::Detail },
            left: true,
            right: if library { RightPanel::Info } else { RightPanel::Edit },
            right_hidden: RightPanel::None,
            presets: false,
            filmstrip: library,
            tool: String::new(),
            docking: None,
        }
    }

    fn exchange(&mut self, ui: &mut UiState) {
        use std::mem::swap;
        swap(&mut self.tool, &mut ui.tool);
        swap(&mut self.view, &mut ui.view);
        swap(&mut self.left, &mut ui.left_panel);
        swap(&mut self.right, &mut ui.right);
        swap(&mut self.presets, &mut ui.presets);
        swap(&mut self.filmstrip, &mut ui.filmstrip);
        swap(&mut self.docking, &mut ui.docking);
        ui.right_seen = ui.right;
        swap(&mut self.right_hidden, &mut ui.right_hidden);
        ui.hidden_panels = None;
        ui.toggle_return.clear();
        ui.tool_return = None;
        ui.right_shown_by_f8 = None;
    }
}

/// The visible layout uses the original preference fields. Only the other layout
/// is stored here. Selection, source, filters, sort and history belong to Session.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Workflow {
    mode: Mode,
    #[serde(default)]
    pub(crate) bars: edges::Bars,
    #[serde(skip)]
    arrange: bool,
    #[serde(skip)]
    pub(crate) review: review::Review,
    #[serde(skip)]
    pub(crate) auxiliary: Option<&'static str>,
    #[serde(skip)]
    pub(crate) panel_notice: Option<(String, f64)>,
    other: Arrangement,
    #[serde(skip)]
    peek: bool,
    #[serde(skip)]
    manual_strip: bool,
    #[serde(skip)]
    leave_edge: bool,
    #[serde(skip)]
    focus_strip: bool,
    #[serde(skip)]
    strip_had_focus: bool,
    #[serde(skip)]
    focus_photo: bool,
    #[serde(skip)]
    last_film_photo: Option<lightcraft_catalog::PhotoId>,
    #[serde(skip)]
    grid_return: Option<(lightcraft_engine::LibrarySource, Option<lightcraft_catalog::PhotoId>, f32)>,
    #[serde(skip)]
    compact: bool,
    #[serde(default)]
    shelf_was_open: bool,
    #[serde(default)]
    review_keys: bool,
    #[serde(default)]
    presets_folded: bool,
    #[serde(default)]
    twin_shelves: bool,
    #[serde(default)]
    library_inspector: bool,
    #[serde(default)]
    folded_info: bool,
    #[serde(skip)]
    room_for_pair: bool,
    #[serde(default = "default_groups")]
    filter_groups: Vec<FilterPage>,
    #[serde(default)]
    source_page: navigator::SourcePage,
}

fn default_groups() -> Vec<FilterPage> {
    vec![FilterPage::Properties]
}
impl Workflow {
    fn new(mode: Mode) -> Self {
        let other = if mode == Mode::Library { Mode::Develop } else { Mode::Library };
        Self {
            mode,
            bars: Default::default(),
            arrange: false,
            review: Default::default(),
            auxiliary: None,
            panel_notice: None,
            other: Arrangement::initial(other),
            peek: false,
            manual_strip: false,
            leave_edge: false,
            focus_strip: false,
            strip_had_focus: false,
            focus_photo: false,
            last_film_photo: None,
            grid_return: None,
            compact: false,
            shelf_was_open: false,
            review_keys: false,
            presets_folded: false,
            twin_shelves: true,
            library_inspector: true,
            folded_info: false,
            room_for_pair: false,
            filter_groups: default_groups(),
            source_page: navigator::SourcePage::default(),
        }
    }
}

impl LightcraftApp {
    pub fn new_workspace(session: Session, services: Services) -> Self {
        let mut app = Self::new(session, services);
        Arrangement::initial(Mode::Library).exchange(&mut app.ui);
        app.ui.filter_bar = true;
        app.ui.right_width = 340.0;
        app.ui.left_width = 256.0;
        app.ui.open_sections = vec!["wb".into(), "light".into(), "color".into(), "effects".into()];
        app.ui.workflow = Some(Workflow::new(Mode::Library));
        review_shortcuts(&mut app.ui);
        app
    }

    /// Keep v0.22's visible arrangement and shortcuts on first upgrade.
    pub fn restore_workspace(&mut self, mut saved: UiState) {
        let prior = if saved.view == ViewMode::Detail && saved.right.is_edit_tool() { Mode::Develop } else { Mode::Library };
        let layout = saved.workflow.get_or_insert_with(|| Workflow::new(prior));
        // The previous default omitted the Develop shelf. Keep custom docks intact.
        if !layout.twin_shelves {
            layout.twin_shelves = true;
            if saved.open_sections.iter().any(|x| x == "color") && !saved.open_sections.iter().any(|x| x == "wb") {
                saved.open_sections.push("wb".into());
            }
            if layout.mode == Mode::Library && layout.other.docking.is_none() {
                layout.other.left = true;
            } else if layout.mode == Mode::Develop && saved.docking.is_none() {
                saved.left_panel = true;
            }
        }
        if !layout.library_inspector {
            layout.library_inspector = true;
            if layout.mode == Mode::Library && saved.docking.is_none() && saved.right == RightPanel::None {
                saved.right = RightPanel::Info;
            }
            if layout.mode == Mode::Develop && layout.other.docking.is_none() && layout.other.right == RightPanel::None {
                layout.other.right = RightPanel::Info;
            }
        }
        review_shortcuts(&mut saved);
        self.ui = saved;
    }
}

// Install the review keys once. A user-bound key or an explicitly unbound command
// wins on upgrade. The menu, native accelerators and automation all read this map.
fn review_shortcuts(ui: &mut UiState) {
    let Some(w) = ui.workflow.as_mut() else { return };
    if w.review_keys {
        return;
    }
    w.review_keys = true;
    let keymap = &mut ui.settings.keymap;
    let original = keymap.clone();
    for (cmd, key) in [("workspace.editActive", "D"), ("workspace.loupe", "E"), ("view.compare", "C"), ("panel.crop", "R")] {
        if !original.contains_key(cmd) && !original.values().any(|custom| custom.eq_ignore_ascii_case(key)) {
            let _ = crate::shortcuts::assign(keymap, cmd, Some(key));
        }
    }
}
pub(crate) fn switch(app: &mut LightcraftApp, mode: Mode) -> Result<Value, String> {
    if mode == Mode::Develop && app.session.active().is_none() {
        return Err(crate::i18n::tr("No photo selected").into());
    }
    if app.ui.workflow.as_ref().is_some_and(|w| w.mode != mode) && app.session.interaction.is_some() {
        app.run("develop.endInteraction", json!({}))?;
        app.ui.dragging_control = None;
    }
    if mode == Mode::Library && self::mode(&app.ui) == Some(Mode::Develop) {
        auxiliary::close(app);
    }
    if self::mode(&app.ui).is_some_and(|current| current != mode) && app.ui.all_panels_hidden() {
        app.run("view.allPanels", json!({"hide":false}))?;
    }
    let mut workflow = app.ui.workflow.take().unwrap_or_else(|| Workflow::new(Mode::Library));
    if workflow.mode != mode {
        if mode == Mode::Develop && matches!(app.ui.view, ViewMode::PhotoGrid | ViewMode::SquareGrid) {
            workflow.grid_return = app.grid_scroll.map(|y| (app.session.source, app.session.active(), y));
        }
        app.ui.left_panel |= std::mem::take(&mut workflow.shelf_was_open);
        if std::mem::take(&mut workflow.folded_info) && app.ui.right == RightPanel::None {
            app.ui.right = RightPanel::Info;
        }
        workflow.room_for_pair = false;
        std::mem::swap(&mut workflow.bars, &mut workflow.other.bars);
        workflow.other.exchange(&mut app.ui);
        workflow.mode = mode;
        workflow.panel_notice = None;
        workflow.arrange = false;
        workflow.focus_photo = true;
        workflow.peek = false;
        workflow.manual_strip = false;
        workflow.focus_strip = false;
        workflow.compact = false;
        if mode == Mode::Library
            && app.ui.view == ViewMode::Compare
            && let Some(active) = app.session.active()
        {
            // The candidate can change in Develop. Returning must not reselect the old pair.
            if let Some((left, right)) = &mut app.ui.compare
                && active.0 != *left
            {
                *right = active.0;
            }
        }
    }
    app.ui.workflow = Some(workflow);
    if mode == Mode::Library && app.ui.view == ViewMode::Compare && app.session.filter != Default::default() {
        follow_results(app)?;
    }
    Ok(json!({"mode":mode}))
}

pub(crate) fn inline_presets(app: &LightcraftApp) -> bool {
    app.ui.workflow.is_some() && !app.ui.presets && app.ui.docking.as_ref().is_none_or(|d| crate::docking::standard_columns(app, d))
}
pub(crate) fn showing_presets(app: &LightcraftApp) -> bool {
    app.ui.presets
        || (inline_presets(app) && app.ui.left_panel && app.ui.workflow.as_ref().is_some_and(|w| w.mode == Mode::Develop && !w.presets_folded))
}
pub(crate) fn toggle_presets(app: &mut LightcraftApp) -> Result<Value, String> {
    let was_open = showing_presets(app);
    if mode(&app.ui) != Some(Mode::Develop) {
        switch(app, Mode::Develop)?;
    }
    app.ui.left_panel = true;
    if let Some(w) = app.ui.workflow.as_mut() {
        w.presets_folded = was_open;
    }
    Ok(Value::Null)
}

/// Existing view commands and startup preferences can open a library grid directly.
pub(crate) fn prepare_frame(app: &mut LightcraftApp, ctx: &egui::Context) {
    if app.ui.workflow.as_ref().is_some_and(|w| w.mode == Mode::Develop) && !matches!(app.ui.view, ViewMode::Detail | ViewMode::Reference) {
        let wanted = app.ui.view;
        app.ui.view = ViewMode::Detail;
        let _ = switch(app, Mode::Library);
        app.ui.view = wanted;
    }
    let can_fold = app.ui.right == RightPanel::Info
        && app.ui.workflow.as_ref().is_some_and(|w| !w.room_for_pair)
        && app.ui.docking.as_ref().is_none_or(|d| crate::docking::standard_columns(app, d));
    let extra = auxiliary::prepare(app, ctx);
    let fit_browser = (extra || matches!(app.ui.right, RightPanel::Masking | RightPanel::Profiles))
        && mode(&app.ui) == Some(Mode::Develop)
        && app.session.active().is_some()
        && !arranging(&app.ui)
        && app.ui.docking.as_ref().is_none_or(|d| crate::docking::standard_columns(app, d))
        && edges::body_width(ctx) < app.ui.right_width + app.ui.left_width + if extra { 880. } else { 790. };
    let hidden = app.ui.all_panels_hidden();
    if let Some(w) = app.ui.workflow.as_mut() {
        if w.filter_groups.is_empty() && app.session.filter != Default::default() {
            w.filter_groups.push(FilterPage::Text);
        }
        let active = app.session.active();
        if w.last_film_photo != active
            && let Some(last) = w.last_film_photo
            && ctx.memory(|m| m.has_focus(egui::Id::unique(("film", last.0))))
        {
            w.focus_strip = true;
        }
        w.last_film_photo = active;
        let narrow = ctx.content_rect().width() <= 1000.0 || fit_browser;
        let wide_view = matches!(app.ui.view, ViewMode::Compare | ViewMode::Survey | ViewMode::People | ViewMode::Reference);
        let fold_info = w.mode == Mode::Library
            && !w.arrange
            && (wide_view || ctx.content_rect().width() < 1100. || crate::panels::empty_library::shown(&app.session));
        if !hidden && (fold_info != w.room_for_pair || (!fold_info && w.folded_info)) {
            w.room_for_pair = fold_info;
            if fold_info && can_fold {
                w.folded_info = true;
                app.ui.right = RightPanel::None;
            } else if !fold_info && std::mem::take(&mut w.folded_info) && app.ui.right == RightPanel::None {
                app.ui.right = RightPanel::Info;
            }
        }
        // Defer automatic shelf changes until the saved layout is visible again.
        if !hidden {
            if narrow && !w.compact {
                w.shelf_was_open |= app.ui.left_panel;
                app.ui.left_panel = false;
            } else if !narrow && std::mem::take(&mut w.shelf_was_open) {
                app.ui.left_panel = true;
            } else if narrow && app.ui.left_panel {
                // Opening the sidebar explicitly at this width returns it to the user's control.
                w.shelf_was_open = false;
            }
            w.compact = narrow;
        }
        if std::mem::take(&mut w.focus_photo)
            && let Some(id) = app.session.active()
        {
            let target = match app.ui.view {
                ViewMode::PhotoGrid | ViewMode::SquareGrid => Some(egui::Id::unique(("cell", id.0))),
                ViewMode::Detail => Some(egui::Id::unique("loupe")),
                ViewMode::Compare => app.ui.compare.map(|(left, _)| egui::Id::unique(("cull-tile", u8::from(id.0 != left), id.0))),
                _ => None,
            };
            if let Some(target) = target {
                ctx.memory_mut(|m| m.request_focus(target));
            }
        }
    }
    set_photo(app, ctx);
}

pub(crate) fn restore_grid_offset(app: &mut LightcraftApp) -> Option<f32> {
    let w = app.ui.workflow.as_mut()?;
    if w.mode != Mode::Library {
        return None;
    }
    let (source, active, offset) = w.grid_return.take()?;
    (app.session.active() == active && app.session.source == source).then_some(offset)
}

pub(crate) fn mode(ui: &UiState) -> Option<Mode> {
    ui.workflow.as_ref().map(|w| w.mode)
}

/// Ignore a future or damaged secondary layout without losing the main set of preferences.
pub(crate) fn read_workflow<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Workflow>, D::Error> {
    let data = Value::deserialize(d)?;
    let workflow =
        serde_json::from_value::<Workflow>(data).ok().filter(|w| w.other.docking.as_ref().is_none_or(|dock| crate::docking::validate(dock).is_ok()));
    Ok(workflow)
}

#[cfg(test)]
mod tests;

/// Photo navigation and rating shortcuts continue working after a real keyboard focus move.
pub(crate) fn photo_has_focus(app: &LightcraftApp, ctx: &egui::Context) -> bool {
    if app.ui.workflow.is_none() {
        return false;
    }
    let Some(focus) = ctx.memory(|m| m.focused()) else { return false };
    focus == egui::Id::unique("loupe")
        || ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::unique("workspace-tile-focus"))) == Some(focus)
        || app.session.active().is_some_and(|id| focus == egui::Id::unique(("cell", id.0)) || focus == egui::Id::unique(("film", id.0)))
}

pub(crate) use readout::filter_has_focus;
