//! Engine-independent egui surfaces of the Craftone photo workspace.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use egui::{Align, Color32, FontId, Label, Layout, Response, RichText, Ui, vec2};
use lightcraft_workspace_api::{FilterKey, Status};

/// Typography and ink come from the selected theme, including its text scale.
pub struct Style {
    pub normal: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub label: FontId,
    pub small: FontId,
    pub key: FontId,
}

/// The host resolves translations before the first layout pass.
pub struct Labels<'a> {
    pub selection: &'a str,
    pub activity: &'a str,
    pub notice: Option<&'a str>,
}

pub struct StatusResponse {
    pub selection: Response,
    pub notice: Option<Response>,
    pub activity: Option<Response>,
    pub running: Option<Response>,
}

/// Draw just the line. The surrounding panel, edge handle and the shared
/// activity popover remain host-owned during the migration.
pub fn status_line(ui: &mut Ui, status: Status, style: &Style, labels: Labels<'_>, running: Option<(&str, &str)>) -> StatusResponse {
    let line = ui.max_rect();
    ui.spacing_mut().interact_size.y = 21.;
    ui.horizontal_centered(|ui| {
        let color = if status.syncing { style.accent } else { style.normal };
        let limit = (line.width() / 2. - 40.).max(1.);
        let width = ui.painter().layout_no_wrap(labels.selection.to_owned(), style.label.clone(), color).size().x + 2.;
        let selection = ui
            .add_sized(vec2(limit.min(width), 21.), Label::new(RichText::new(labels.selection).font(style.label.clone()).color(color)).truncate())
            .on_hover_text(labels.selection);
        ui.ctx().accesskit_node_builder(selection.id, |node| node.set_live(egui::accesskit::Live::Polite));
        if line.width() > 800.
            && selection.rect.right() + 135. < line.center().x
            && let Some([w, h]) = status.dimensions
        {
            ui.label(RichText::new(format!("{w} × {h}")).font(style.small.clone()).color(style.dim));
        }
        let (activity, running, notice) = ui
            .with_layout(Layout::right_to_left(Align::Center), |ui| {
                let busy = if status.has_tasks {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                    running.map(|(label, short)| {
                        let text = if ui.available_width() > 155. { label } else { short };
                        ui.button(RichText::new(text).color(style.accent))
                    })
                } else {
                    None
                };
                let activity = if !status.has_tasks && ui.available_width() > 160. {
                    Some(ui.add(egui::Button::new(RichText::new(labels.activity).font(style.label.clone()).color(style.normal)).frame(false)))
                } else {
                    None
                };
                let max = (ui.available_rect_before_wrap().right() - line.center().x - 38.).min(ui.available_width());
                let notice = labels.notice.filter(|_| max >= 45.).map(|text| {
                    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), style.label.clone(), style.normal);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(max);
                    let response = ui.label(ui.painter().layout_job(job)).on_hover_text(text);
                    ui.ctx().accesskit_node_builder(response.id, |node| node.set_live(egui::accesskit::Live::Polite));
                    response
                });
                (activity, busy, notice)
            })
            .inner;
        StatusResponse { selection, notice, activity, running }
    })
    .inner
}

/// Each column can be operated by keyboard or pointer. The adapter uses
/// the responses for automation ids and custom focus/selection decoration.
pub fn quick_filters<'a>(
    ui: &mut Ui,
    style: &Style,
    keys: impl IntoIterator<Item = (FilterKey, &'a str)>,
    mut decorate: impl FnMut(&Ui, FilterKey, &Response),
) -> Option<FilterKey> {
    let mut action = None;
    for (key, label) in keys {
        let color = if key.selected { style.accent } else { style.normal };
        let response = ui.selectable_label(key.selected, RichText::new(label).font(style.key.clone()).color(color));
        decorate(ui, key, &response);
        if response.clicked() && !ui.is_sizing_pass() {
            action = Some(key);
        }
    }
    action
}

pub mod bar;
pub mod bottombar;
pub mod chips;
pub mod compare;
pub mod decisions;
pub mod develop;
pub mod docking;
pub mod edges;
pub mod empty_library;
pub mod files;
pub mod film;
pub mod filterbar;
pub mod grading;
pub mod grid;
pub mod layout;
pub mod library_problem;
pub mod mask_hit;
pub mod masking;
pub mod material;
pub mod menubar;
pub mod notices;
pub mod preview;
pub mod settings;
pub mod sheet;
pub mod shortcuts;
pub mod strip;
pub mod survey;
pub mod text;
pub mod topbar;

mod geometry;

#[derive(Clone, Debug)]
pub struct Palette {
    pub cell: egui::Color32,
    pub cell_selected: egui::Color32,
    pub ring_active: egui::Color32,
    pub hover: egui::Color32,
    pub canvas: egui::Color32,
    pub divider: egui::Color32,
    pub inset: egui::Color32,
    pub text_dim: egui::Color32,
    pub skeleton: egui::Color32,
    pub text: egui::Color32,
    pub text_label: egui::Color32,
    pub text_disabled: egui::Color32,
    pub button: egui::Color32,
    pub chrome: egui::Color32,
    pub tool_active: egui::Color32,
    pub accent: egui::Color32,
    pub caution: egui::Color32,
    pub star: egui::Color32,
    pub icon: egui::Color32,
    pub pick: egui::Color32,
    pub reject: egui::Color32,
    pub field: egui::Color32,
    pub ink: egui::Color32,
    pub bold: egui::FontFamily,
}
impl Palette {
    pub fn font(&self, size: f32) -> FontId {
        FontId::proportional(size)
    }
    pub fn semibold(&self, size: f32) -> FontId {
        FontId::new(size, self.bold.clone())
    }
}
pub fn one_line(painter: &egui::Painter, text: &str, font: egui::FontId, color: Color32, max: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max.max(1.0));
    painter.layout_job(job)
}
pub mod bursts;
pub mod checkbox;
pub mod crop;
pub mod detail;
pub mod info;
pub mod keyword_list;
pub mod keywords;
pub mod negative;
pub mod parameter;
pub mod red_eye;
pub mod remove;
pub mod saved;
pub mod slider;
pub mod tool_overlay;
pub mod tools;

/// Delay brief tasks to avoid flashing the menu. A waiting task alone does
/// not own the status line. Unknown totals show the number of tasks.
pub fn activity_summary(tasks: &[lightcraft_workspace_api::activity::Task], delay: u64) -> Option<(&str, String)> {
    let task = tasks.iter().find(|t| !t.waiting && t.age_ms >= delay)?;
    let value = task.done.saturating_mul(100).checked_div(task.total).map_or_else(|| tasks.len().to_string(), |pct| format!("{pct}%"));
    Some((&task.label, value))
}
pub fn cancellation(task: &lightcraft_workspace_api::activity::Task, library: u64) -> Option<lightcraft_workspace_api::activity::Cancel> {
    (task.cancellable && !task.cancelling).then_some(lightcraft_workspace_api::activity::Cancel { library, id: task.id })
}

pub mod input;
pub mod lifecycle;
pub mod people;
pub mod places;
pub mod presets;
pub mod printing;
pub mod slides;

pub mod registry;
pub mod text_field;

pub mod form;
pub mod target;

pub mod icons;

/// Install the shared control runtime before the first pass. Window handles
/// remain with the executable that owns them.
pub fn install(ctx: &egui::Context, mut shell: craft::host::target::ShellInfo, native_menu: bool) -> Result<(), String> {
    if !native_menu {
        shell.caps.remove(craft::host::target::Caps::NATIVE_MENU_BAR);
    }
    let mut spec = craft::ui::InstallSpec::new(shell, std::sync::Arc::new(craft::window::system::NoWindows));
    ctx.options(|options| {
        spec.wheel.zoom = options.input_options.zoom_modifier;
        spec.wheel.sideways = options.input_options.horizontal_scroll_modifier;
    });
    match craft::ui::install(ctx, spec) {
        Ok(()) | Err(craft::ui::InstallError::AlreadyInstalled) => Ok(()),
        Err(error) => Err(format!("Cannot install the Craftone UI runtime: {error}")),
    }
}

pub mod album_picker;
pub mod import;
pub mod labels;
pub mod menu_field;
pub mod menus;
pub mod template;
pub mod template_browser;
pub mod text_button;
pub mod theme;

pub mod hit_area;
pub mod locations;
pub mod map;
pub mod print_view;
pub mod tracks;
pub mod value_menu;

pub mod tiles;

pub mod map_view;

pub mod panel;

pub mod profiles;

pub mod timeline;

pub mod number;

pub mod basic;

pub mod icon_button;

pub mod sections;
pub mod sidebar;

pub mod aidefringe;
pub mod channel_mixer;
pub mod color;
pub mod curve;
pub mod denoise;
pub mod editor;
pub mod header;
pub mod histogram;
pub mod lens_blur;
pub mod light;
pub mod mask_effects;
pub mod mixer;
pub mod motion;
pub mod optics;
pub mod pixel_values;
pub mod progress;
pub mod scopes;
pub mod white_balance;
pub mod zones;

pub mod dialogs;
