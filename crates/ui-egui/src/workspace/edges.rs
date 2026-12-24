//! The disclosure controls belong to the outer frame, not the moving resize seams.
use crate::{LightcraftApp, UiState, docking, i18n, state::RightPanel, theme::Tokens, widgets};
use egui::{Rect, Ui, vec2};
use serde::{Deserialize, Serialize};

pub(crate) use lightcraft_workspace_ui::edges::RAIL;
use lightcraft_workspace_ui::edges::{self, Edge};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Bars {
    pub(crate) top_hidden: bool,
    pub(crate) bottom_hidden: bool,
}

impl Bars {
    pub(crate) const HIDDEN: Self = Self { top_hidden: true, bottom_hidden: true };
}

pub(crate) fn top_hidden(state: &UiState) -> bool {
    state.workflow.as_ref().is_some_and(|w| w.bars.top_hidden)
}

pub(crate) fn bottom_hidden(state: &UiState) -> bool {
    state.workflow.as_ref().is_some_and(|w| w.bars.bottom_hidden)
}

pub(super) fn body_width(ctx: &egui::Context) -> f32 {
    ctx.content_rect().width() - RAIL * 2.
}

fn disclosure(app: &mut LightcraftApp, ui: &mut Ui, edge: Edge, bar: Rect) {
    let (command, name, open) = match edge {
        Edge::Top => ("workspace.topBar", "Top bar", !top_hidden(&app.ui)),
        Edge::Bottom => ("workspace.bottomBar", "Bottom bar", !bottom_hidden(&app.ui)),
        Edge::Left => ("view.leftPanel", "My Photos Panel", app.ui.left_panel),
        Edge::Right => ("view.rightPanel", "Tools", app.ui.right != RightPanel::None && docking::exposed(app, docking::Panel::Tools)),
    };
    let t = super::sheet::palette(ui, &Tokens::get(ui.ctx()));
    let r = edge.show(ui, &t, bar, open, i18n::tr(name), i18n::tr(if open { "Minimize" } else { "Expand" }));
    widgets::register_response(edge.id(), r.rect, &r);
    if matches!(edge, Edge::Left) {
        widgets::register_response("icon:sidebar", r.rect, &r);
    }
    if r.clicked() {
        super::bar::execute(app, ui, command);
        ui.ctx().request_repaint();
    }
}

pub(crate) fn top(app: &mut LightcraftApp, ui: &mut Ui, bar: Rect) {
    disclosure(app, ui, Edge::Top, bar);
}
pub(super) fn bottom(app: &mut LightcraftApp, ui: &mut Ui) {
    disclosure(app, ui, Edge::Bottom, ui.max_rect());
}
pub(crate) fn body(app: &mut LightcraftApp, ui: &mut Ui, restore_panels: bool) {
    let full = ui.max_rect();
    let inner = full.shrink2(vec2(RAIL, 0.));
    let mut dock = ui.new_child(egui::UiBuilder::new().id_salt("workspace-body").max_rect(inner));
    dock.set_clip_rect(inner.intersect(ui.clip_rect()));
    docking::show(app, &mut dock);
    for edge in [Edge::Left, Edge::Right] {
        disclosure(app, ui, edge, full);
    }
    if restore_panels {
        let r = Rect::from_min_size(inner.right_top() + vec2(-38., 8.), vec2(30., 28.));
        focus(app, ui, r, true);
    }
}

/// Four corner marks point inwards when restoring the previous layout.
pub(super) fn focus(app: &mut LightcraftApp, ui: &mut Ui, rect: Rect, restore: bool) {
    let id = "workspace:allPanels";
    let t = Tokens::get(ui.ctx());
    let action = i18n::tr(if restore { "Restore" } else { "Minimize" });
    let label = format!("{} · {action}", i18n::tr("Panels"));
    let r = edges::focus(ui, &super::sheet::palette(ui, &t), rect, restore, &label);
    widgets::register_response(id, rect, &r);
    if r.clicked() {
        super::bar::execute(app, ui, "view.allPanels");
        ui.ctx().request_repaint();
    }
}
