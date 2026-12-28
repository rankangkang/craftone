//! Default photo workspace. The host opts into this shell at construction. Its two
//! workspaces exchange panel arrangements around the same engine session.
#[cfg(feature = "test-compat")]
mod compat;
mod host;
#[cfg(feature = "test-compat")]
pub use compat::CompatSession;
pub use host::Host;
pub use lightcraft_workspace_runtime::{HostProfile, WorkspaceRuntime};
mod actions;
pub(crate) mod auxiliary;
mod layout;
pub(crate) mod review;
mod surfaces;
pub(crate) use actions::{command, follow_results, mark, mark_result};
pub(crate) use layout::{arranging, standard_layout};
mod bar;
mod console;
mod controls;
pub(crate) mod edges;
pub(crate) mod editing;
mod export;
pub(crate) mod material;
mod navigator;
mod readout;
pub(crate) mod sheet;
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
pub(crate) use controls::{in_workspace, parameter_id, parameter_scope, set_photo};
pub(crate) use export::{ExportRows, record_export};
pub(crate) use navigator::{develop_shelf, navigator, remember_view, shelf_map_visible, source_sections, sources};
pub(crate) use strip::{escape, overlay, pinned, toggle as toggle_strip};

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
    pub(crate) navigation: lightcraft_workspace_ui::layout::Navigation,
    #[serde(skip)]
    pub(crate) review: review::Review,
    #[serde(skip)]
    pub(crate) auxiliary: Option<&'static str>,
    #[serde(skip)]
    pub(crate) panel_notice: Option<(String, f64)>,
    other: Arrangement,
    #[serde(skip)]
    grid_source: Option<lightcraft_workspace_api::Source>,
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
            navigation: Default::default(),
            review: Default::default(),
            auxiliary: None,
            panel_notice: None,
            other: Arrangement::initial(other),
            grid_source: None,
            shelf_was_open: false,
            review_keys: false,
            presets_folded: false,
            twin_shelves: true,
            library_inspector: true,
            folded_info: false,
            filter_groups: default_groups(),
            source_page: navigator::SourcePage::default(),
        }
    }
}

impl LightcraftApp {
    pub fn new_workspace(session: Session, services: Services) -> Self {
        Self::new_workspace_runtime(WorkspaceRuntime::new(session), services)
    }

    pub fn new_workspace_runtime(runtime: WorkspaceRuntime, services: Services) -> Self {
        let mut app = Self::from_runtime(runtime, services);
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
    use lightcraft_workspace_ui::layout::{Mode as Target, Switch};
    let convert = |m| if m == Mode::Develop { Target::Develop } else { Target::Library };
    let active = app.runtime().active_photo_ref();
    let grid = matches!(app.ui.view, ViewMode::PhotoGrid | ViewMode::SquareGrid);
    let plan = Switch::plan(
        convert(self::mode(&app.ui).unwrap_or(Mode::Library)),
        convert(mode),
        active.is_some(),
        grid,
        app.runtime().session().interaction.is_some(),
        app.ui.all_panels_hidden(),
    )
    .ok_or_else(|| crate::i18n::tr("No photo selected").to_string())?;
    if plan.finish_edit {
        app.run("develop.endInteraction", json!({}))?;
        app.ui.dragging_control = None;
        app.caches.parameter_drag = None;
    }
    if plan.close_auxiliary {
        auxiliary::close(app);
    }
    if plan.restore_panels {
        app.run("view.allPanels", json!({"hide":false}))?;
    }
    let mut workflow = app.ui.workflow.take().unwrap_or_else(|| Workflow::new(Mode::Library));
    workflow.navigation.switch(plan, active, app.grid_scroll);
    if plan.exchange {
        if plan.remember_grid {
            workflow.grid_source = Some(lightcraft_workspace_runtime::photos::source(app.runtime().session()));
        }
        app.ui.left_panel |= std::mem::take(&mut workflow.shelf_was_open);
        if std::mem::take(&mut workflow.folded_info) && app.ui.right == RightPanel::None {
            app.ui.right = RightPanel::Info;
        }
        std::mem::swap(&mut workflow.bars, &mut workflow.other.bars);
        workflow.other.exchange(&mut app.ui);
        workflow.mode = mode;
        workflow.panel_notice = None;
        if mode == Mode::Library
            && app.ui.view == ViewMode::Compare
            && let Some(active) = app.runtime().active_photo_id()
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
    if mode == Mode::Library && app.ui.view == ViewMode::Compare && app.runtime().session().filter != Default::default() {
        follow_results(app)?;
    }
    Ok(json!({"mode":mode}))
}

pub(crate) fn inline_presets(app: &LightcraftApp) -> bool {
    app.ui.presentation().workspace_controls && !app.ui.presets && app.ui.docking.as_ref().is_none_or(|d| crate::docking::standard_columns(app, d))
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
    let standard = app.ui.docking.as_ref().is_none_or(|d| crate::docking::standard_columns(app, d));
    let extra = auxiliary::prepare(app, ctx);
    let fit_browser = (extra || matches!(app.ui.right, RightPanel::Masking | RightPanel::Profiles))
        && mode(&app.ui) == Some(Mode::Develop)
        && app.runtime().active_photo_id().is_some()
        && !arranging(&app.ui)
        && app.ui.docking.as_ref().is_none_or(|d| crate::docking::standard_columns(app, d))
        && edges::body_width(ctx) < app.ui.right_width + app.ui.left_width + if extra { 880. } else { 790. };
    let hidden = app.ui.all_panels_hidden();
    let filtered = app.runtime().session().filter != Default::default();
    let active = app.runtime().active_photo_ref();
    let active_id = app.runtime().active_photo_id();
    let empty = crate::panels::empty_library::shown(app.runtime().session());
    if let Some(w) = app.ui.workflow.as_mut() {
        if w.filter_groups.is_empty() && filtered {
            w.filter_groups.push(FilterPage::Text);
        }
        w.navigation.strip.follow(ctx, active);
        use lightcraft_workspace_ui::layout::{Fit, Folding, Inspector, Surface, restore_focus};
        let mut folding = Folding {
            compact: w.navigation.compact,
            shelf_was_open: w.shelf_was_open,
            folded_info: w.folded_info,
            room_for_pair: w.navigation.room_for_pair,
        };
        let fit = Fit {
            width: ctx.content_rect().width(),
            browser: fit_browser,
            library: w.mode == Mode::Library,
            arranging: w.navigation.arrange,
            wide_view: matches!(app.ui.view, ViewMode::Compare | ViewMode::Survey | ViewMode::People | ViewMode::Reference),
            empty,
            hidden,
            standard,
        };
        let right = match app.ui.right {
            RightPanel::Info => Inspector::Info,
            RightPanel::None => Inspector::Hidden,
            _ => Inspector::Other,
        };
        let (left, right) = folding.adapt(fit, app.ui.left_panel, right);
        app.ui.left_panel = left;
        app.ui.right = match right {
            Inspector::Info => RightPanel::Info,
            Inspector::Hidden => RightPanel::None,
            Inspector::Other => app.ui.right,
        };
        w.navigation.compact = folding.compact;
        w.shelf_was_open = folding.shelf_was_open;
        w.folded_info = folding.folded_info;
        w.navigation.room_for_pair = folding.room_for_pair;
        if std::mem::take(&mut w.navigation.focus_photo)
            && let Some(id) = active_id
        {
            let surface = match app.ui.view {
                ViewMode::PhotoGrid | ViewMode::SquareGrid => Surface::Grid,
                ViewMode::Detail => Surface::Loupe,
                ViewMode::Compare => Surface::Compare(app.ui.compare.map(|p| p.0)),
                _ => Surface::Other,
            };
            restore_focus(ctx, surface, id.0);
        }
    }
    set_photo(app, ctx);
}

pub(crate) fn restore_grid_offset(app: &mut LightcraftApp) -> Option<f32> {
    let active = app.runtime().active_photo_ref();
    let source = lightcraft_workspace_runtime::photos::source(app.runtime().session());
    let w = app.ui.workflow.as_mut()?;
    if w.mode != Mode::Library {
        return None;
    }
    w.navigation.restore(active, w.grid_source.take() == Some(source))
}

pub(crate) fn reset_library(app: &mut LightcraftApp) {
    // A person, region, slide or drawn pin can have the same numeric key
    // and catalog revision in the next library.
    app.ui.clear_sidebar_selection();
    if app.ui.slideshow.is_some() {
        crate::panels::slideshow::end(app);
    }
    app.map_points = Default::default();
    app.map_drawn = Default::default();
    app.ui.person_page = None;
    app.ui.last_person = None;
    app.ui.person_from = None;
    app.ui.dismissed_faces.clear();
    app.ui.unnamed_selected.clear();
    app.ui.unnamed_anchor = None;
    app.ui.unnamed_name.clear();
    app.ui.unnamed_focus = false;
    app.caches.person_page = None;
    app.caches.people = Default::default();
    app.ui.name_edit = None;
    app.caches.person_names = None;
    app.caches.face_hints = None;
    app.caches.unnamed = None;
    app.caches.faces_next_pump = 0.;
    app.caches.faces_pending = 0;
    app.caches.faces_indexed = 0;
    app.caches.faces_peak = 0;
    app.caches.faces_active = false;
    app.ui.stack_review = None;
    app.caches.parameter_drag = None;
    app.caches.photos = Default::default();
    app.caches.photo_info = Default::default();
    app.grid_scroll = None;
    app.film_scroll = None;
    if let Some(w) = app.ui.workflow.as_mut() {
        w.review = Default::default();
        w.grid_source = None;
        w.navigation.strip = Default::default();
        w.navigation.focus_photo = false;
    }
}

impl UiState {
    pub(crate) fn presentation(&self) -> lightcraft_workspace_ui::layout::Presentation {
        lightcraft_workspace_ui::layout::Presentation::new(self.workflow.is_some(), arranging(self))
    }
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
    if !app.ui.presentation().workspace_controls {
        return false;
    }
    let Some(focus) = ctx.memory(|m| m.focused()) else { return false };
    focus == egui::Id::unique("loupe")
        || ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::unique("workspace-tile-focus"))) == Some(focus)
        || app.runtime().active_photo_id().is_some_and(|id| focus == egui::Id::unique(("cell", id.0)) || focus == egui::Id::unique(("film", id.0)))
}

pub(crate) use readout::filter_has_focus;
