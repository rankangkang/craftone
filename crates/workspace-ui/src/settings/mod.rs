//! Standalone Settings surfaces: shell, shared controls and the core tabs.
//!
//! The shell owns the tab strip/category rail, filter field and result list, scrolling page slot
//! and pinned Slideshow preview slot. Content pages remain callbacks so tabs still owned by the
//! host keep working during the migration.

use egui::Context;

pub use lightcraft_workspace_api::settings::TABS;

pub mod agents;
pub mod appearance;
pub mod controls;
pub mod display;
pub mod general;
pub mod import;
pub mod libraries;
pub mod map;
pub mod performance;
pub mod shell;
pub mod slide_layout;
pub mod slide_overlays;
pub mod slide_templates;
pub mod slide_titles;
pub mod slideshow;

pub use shell::{Filter, FilterPages, PAGE_MIN_HEIGHT, PAGE_SIZE, Pages, Shell, read_pages, results, window};

/// Where the section to scroll to is kept between choosing a result and its page drawing.
pub(crate) const GOTO: &str = "settings-goto";

/// Host chrome flags that affect Settings controls without becoming user preferences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageChrome {
    pub workspace: bool,
}

/// Every translated UI string the Settings views ask the host for.
pub fn keys() -> impl Iterator<Item = &'static str> {
    shell::KEYS
        .iter()
        .chain(controls::KEYS)
        .chain(general::KEYS)
        .chain(appearance::KEYS)
        .chain(display::KEYS)
        .chain(libraries::KEYS)
        .chain(agents::KEYS)
        .chain(import::KEYS)
        .chain(map::KEYS)
        .chain(performance::KEYS)
        .chain(slideshow::KEYS)
        .chain(slide_layout::KEYS)
        .chain(slide_overlays::KEYS)
        .chain(slide_templates::KEYS)
        .chain(slide_titles::KEYS)
        .copied()
}

/// Whether `ctx` is the scratch context the filter reads pages in.
pub fn reading_for_filter(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(egui::Id::unique(shell::READING_FOR_FILTER))).unwrap_or(false)
}
