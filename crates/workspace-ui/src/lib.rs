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
}

/// Draw just the line. The surrounding panel, edge handle and the shared
/// activity popover remain host-owned during the migration.
pub fn status_line(ui: &mut Ui, status: Status, style: &Style, labels: Labels<'_>, tasks: impl FnOnce(&mut Ui)) -> StatusResponse {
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
        let (activity, notice) = ui
            .with_layout(Layout::right_to_left(Align::Center), |ui| {
                let activity = if status.has_tasks {
                    tasks(ui);
                    None
                } else if ui.available_width() > 160. {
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
                (activity, notice)
            })
            .inner;
        StatusResponse { selection, notice, activity }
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

pub mod preview;
