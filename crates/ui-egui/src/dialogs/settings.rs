//! The Settings dialog (⌘,): General, Import, Performance (incl. where AI masks run), Display,
//! Interface, Slideshow, Map, Faces, AI Denoise, AI Defringe, AI Agents.
//!
//! Changes apply immediately (no OK/Cancel). Where they are stored:
//! - **app settings** ([`crate::state::AppSettings`]: startup view, delete confirmation, GPU,
//!   preview size, filmstrip/grid badges, last library, monitor profile, whether Import Lightroom
//!   Catalog… asks where a catalog goes) and Auto Advance live in
//!   the UI state,
//!   saved by the host in its config folder (`ui.json`);
//! - **library settings** (import defaults, XMP sidecars, thumbnail cache size, slideshow
//!   playback) go through the `library.preferences` / `library.xmpPreferences` /
//!   `slideshow.playback` commands into the library's `prefs.json`,
//!   so they travel with the library;
//! - **agent settings** (AI Agents) in `agent-settings.json` in the config folder, where
//!   `craftone-cli mcp` reads them too (`lightcraft_engine::agent_settings`).

use std::sync::Arc;

use lightcraft_workspace_api::settings::Section;
use lightcraft_workspace_runtime::settings::{self as runtime_settings, SectionIndex};
use lightcraft_workspace_ui::labels::Labels;
use lightcraft_workspace_ui::settings as view;
#[cfg(test)]
use lightcraft_workspace_ui::settings::Filter;
use serde_json::{Value, json};

use crate::LightcraftApp;
use crate::theme::Tokens;

mod agents;
mod appearance;
mod controls;
mod display;
mod general;
mod import;
mod libraries;
mod map;
mod performance;
mod slideshow;
mod widgets;

use agents::agents_tab;
pub use display::display_profile;
pub(super) use display::view_options;
use display::{display_tab, interface_tab};
use general::general_tab;
use import::import_tab;
pub(crate) use libraries::{can_switch_library, free_name};
pub use libraries::{forget_library, library_name, new_library, open_library, open_library_name, recent_libraries, remember_library};
use map::map_tab;
use performance::performance_tab;
use slideshow::slideshow_tab;
#[cfg(test)]
pub(crate) use widgets::choices;
pub(crate) use widgets::{check, heading, hint};

pub mod slide_layout;
pub mod slide_overlays;
pub mod slide_templates;
pub mod slide_titles;

pub use lightcraft_workspace_api::settings::TABS;

/// The page of `tab` (the tab bar in [`window`] switches `tab`).
pub fn body(app: &mut LightcraftApp, ui: &mut egui::Ui, tab: &str) {
    let t = Tokens::get(ui.ctx());
    match tab {
        "import" => import_tab(app, ui, &t),
        "performance" => performance_tab(app, ui, &t),
        "display" => display_tab(app, ui, &t),
        "interface" => interface_tab(app, ui, &t),
        "slideshow" => slideshow_tab(app, ui, &t, true),
        "map" => map_tab(app, ui, &t),
        "faces" => crate::panels::faces::settings_tab(app, ui, &t),
        "denoise" => crate::panels::denoise::settings_tab(app, ui, &t),
        "aidefringe" => crate::panels::aidefringe::settings_tab(app, ui, &t),
        "agents" => agents_tab(app, ui, &t),
        _ => general_tab(app, ui, &t),
    }
}

/// The Settings window's content: category rail or tab bar, filter and results, the current page
/// and (on Slideshow) the pinned preview slot. Host-owned pages stay behind [`view::Pages`].
pub fn window(app: &mut LightcraftApp, ui: &mut egui::Ui, tab: &mut String, max_height: f32) {
    let rail = app.ui.workflow.is_some() && ui.ctx().content_rect().width() >= 900.;
    let labels = labels(ui.ctx());
    let mut pages = HostPages { app, labels: Arc::clone(&labels) };
    view::window(
        ui,
        view::Shell {
            tab,
            rail,
            chrome: chrome(ui.ctx()),
            max_height,
            preview_min_height: crate::panels::slide_layout::PREVIEW_MIN_H,
            labels: &labels,
        },
        &mut pages,
    );
}

pub(super) fn chrome(ctx: &egui::Context) -> view::PageChrome {
    view::PageChrome { workspace: crate::workspace::in_workspace(ctx) }
}

pub(super) fn labels(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("settings-labels");
    if let Some((_, labels)) = ctx.data(|data| data.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return labels;
    }
    let mut entries: Vec<(&'static str, String)> = view::keys().map(|key| (key, crate::i18n::tr(key).to_owned())).collect();
    entries.extend([
        ("{title}: {line}", crate::i18n::tr_format!("{title}: {line}", title = "{title}", line = "{line}")),
        ("Agents can connect on 127.0.0.1:{port}.", crate::i18n::tr_format!("Agents can connect on 127.0.0.1:{port}.", port = "{port}")),
        ("When {app} is closed", crate::i18n::tr_format!("When {app} is closed", app = "{app}")),
        ("Open {app}", crate::i18n::tr_format!("Open {app}", app = "{app}")),
        ("Ask to open {app}", crate::i18n::tr_format!("Ask to open {app}", app = "{app}")),
        ("Automatic ({} MB)", crate::i18n::tr_format!("Automatic ({} MB)", "{}")),
        ("{pid} (missing)", crate::i18n::tr_format!("{pid} (missing)", pid = "{pid}")),
        ("Can't read this folder: {}", crate::i18n::tr_format!("Can't read this folder: {}", "{}")),
        ("{size} MB, {n} tiles", crate::i18n::tr_format!("{size} MB, {n} tiles", size = "{size}", n = "{n}")),
        ("Delete “{name}”?", crate::i18n::tr_format!("Delete “{name}”?", name = "{name}")),
        ("Skipped {problem}", crate::i18n::tr_format!("Skipped {problem}", problem = "{problem}")),
        ("…and {more} more", crate::i18n::tr_format!("…and {more} more", more = "{more}")),
    ]);
    let mut labels = Labels::new(entries);
    for preset in lightcraft_engine::presets::builtin() {
        for name in [preset.name, preset.group] {
            let value = crate::i18n::builtin_label(&name, true).to_owned();
            labels.set(name, value);
        }
    }
    let labels = Arc::new(labels);
    ctx.data_mut(|data| data.insert_temp(id, (language, Arc::clone(&labels))));
    labels
}

struct HostPages<'a> {
    app: &'a mut LightcraftApp,
    labels: Arc<Labels>,
}

impl view::Pages for HostPages<'_> {
    fn popup_open(&mut self, ctx: &egui::Context) -> bool {
        crate::dialogs::popup_open(ctx)
    }

    fn page(&mut self, ui: &mut egui::Ui, tab: &str, preview_pinned: bool) {
        let t = Tokens::get(ui.ctx());
        if preview_pinned {
            slideshow_tab(self.app, ui, &t, false);
        } else {
            body(self.app, ui, tab);
        }
    }

    fn preview(&mut self, ui: &mut egui::Ui, height: f32) {
        crate::panels::slide_layout::preview(self.app, ui, &Tokens::get(ui.ctx()), height);
    }

    fn sections(&mut self, ctx: &egui::Context, now: f64) -> Arc<Vec<Section>> {
        let read_for = format!(
            "{}|{}|{:?}",
            self.app.ui.language.code(),
            self.app.session.library.as_ref().map(|l| l.dir.display().to_string()).unwrap_or_default(),
            self.app.renderer.display_id()
        );
        let cache_id = egui::Id::unique("settings-sections-index");
        let mut index = ctx.data(|data| data.get_temp::<SectionIndex>(cache_id)).unwrap_or_default();
        let labels = Arc::clone(&self.labels);
        let app = &mut *self.app;
        let sections = index.refresh(&read_for, || {
            let mut pages = HostFilterPages { app };
            match view::read_pages(now, &labels, &mut pages) {
                Ok(pages) => runtime_settings::index_pages(&pages),
                Err(error) => {
                    log::warn!("Settings filter: {error}");
                    Vec::new()
                }
            }
        });
        ctx.data_mut(|data| data.insert_temp(cache_id, index));
        sections
    }

    fn clear_sections(&mut self, ctx: &egui::Context) {
        ctx.data_mut(|data| data.remove::<SectionIndex>(egui::Id::unique("settings-sections-index")));
    }
}

struct HostFilterPages<'a> {
    app: &'a mut LightcraftApp,
}

impl view::FilterPages for HostFilterPages<'_> {
    fn prepare(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.app.try_install_framework(ctx)?;
        crate::theme::install_fonts(ctx);
        Ok(())
    }

    fn draw(&mut self, ui: &mut egui::Ui, tab: &'static str) {
        body(self.app, ui, tab);
    }
}

pub(crate) fn reading_for_filter(ctx: &egui::Context) -> bool {
    view::reading_for_filter(ctx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Services;

    /// One pass of the Settings window with the filter holding `text` and Escape pressed, in a ui
    /// that is disabled (`dialogs::show` does that while a prompt or the library window owns input)
    /// or not; what the filter holds afterwards.
    fn text_after_escape(enabled: bool) -> String {
        let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services { png: None, ..Default::default() });
        let ctx = egui::Context::default();
        crate::app::install_runtime(&ctx).expect("fresh filter test runtime");
        crate::theme::install_fonts(&ctx);
        let mut tab = "general".to_string();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0));
        let mut pass = |app: &mut LightcraftApp, events: Vec<egui::Event>, enabled: bool| {
            let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| {
                if !enabled {
                    ui.disable();
                }
                window(app, ui, &mut tab, 800.0);
            });
            output.textures_delta.clear();
        };
        let filter_id = egui::Id::unique("settings-filter");
        // (a pass draws the window, which keeps its filter for the pass after it)
        pass(&mut app, Vec::new(), true);
        ctx.data_mut(|d| {
            let mut kept: Filter = d.get_temp(filter_id).expect("the window keeps its filter");
            kept.text = "sidecar".into();
            d.insert_temp(filter_id, kept);
        });
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: Some(egui::Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        pass(&mut app, vec![escape], enabled);
        let kept: Filter = ctx.data(|d| d.get_temp(filter_id)).expect("the filter is kept");
        kept.text
    }

    #[test]
    fn escape_empties_the_filter_only_while_the_dialog_owns_the_keys() {
        assert_eq!(text_after_escape(true), "", "Escape empties what was typed");
        assert_eq!(text_after_escape(false), "sidecar", "behind a prompt or the library window it is not the dialog's");
    }
}
