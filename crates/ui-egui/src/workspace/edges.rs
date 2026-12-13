//! The disclosure controls belong to the outer frame, not the moving resize seams.
use crate::{LightcraftApp, UiState, docking, i18n, state::RightPanel, theme::Tokens, widgets};
use egui::{Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

pub(crate) const RAIL: f32 = 10.;
const HANDLE: f32 = 64.;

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

#[derive(Clone, Copy)]
enum Edge {
    Top,
    Left,
    Right,
    Bottom,
}

fn disclosure(app: &mut LightcraftApp, ui: &mut Ui, edge: Edge, hit: Rect) {
    let (id, command, name, outward, open) = match edge {
        Edge::Top => ("workspace:edge:top", "workspace.topBar", "Top bar", Vec2::UP, !top_hidden(&app.ui)),
        Edge::Bottom => ("workspace:edge:bottom", "workspace.bottomBar", "Bottom bar", Vec2::DOWN, !bottom_hidden(&app.ui)),
        Edge::Left => ("workspace:edge:left", "view.leftPanel", "My Photos Panel", Vec2::LEFT, app.ui.left_panel),
        Edge::Right => (
            "workspace:edge:right",
            "view.rightPanel",
            "Tools",
            Vec2::RIGHT,
            app.ui.right != RightPanel::None && docking::exposed(app, docking::Panel::Tools),
        ),
    };
    let r = ui.interact(hit, egui::Id::unique(id), Sense::click());
    let title = i18n::tr(name);
    widgets::announce_disclosure(&r, r.enabled(), open, title);
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_live(egui::accesskit::Live::Polite));
    widgets::register_response(id, hit, &r);
    if matches!(edge, Edge::Left) {
        widgets::register_response("icon:sidebar", hit, &r);
    }
    let t = Tokens::get(ui.ctx());
    let ink = if r.hovered() || r.has_focus() { t.accent } else { t.text_dim };
    let c = hit.center();
    let d = if open { outward } else { -outward };
    let v = d.rot90() * 4.;
    ui.painter().add(egui::Shape::convex_polygon(vec![c + d * 3., c - d * 2.5 + v, c - d * 2.5 - v], ink, Stroke::NONE));
    super::material::key_edges(ui, &t, &r, false);
    let action = i18n::tr(if open { "Minimize" } else { "Expand" });
    if r.on_hover_text(format!("{action} · {title}")).clicked() {
        super::bar::execute(app, ui, command);
        ui.ctx().request_repaint();
    }
}

pub(crate) fn top(app: &mut LightcraftApp, ui: &mut Ui, bar: Rect) {
    // Do not claim the shared border where the canvas starts.
    disclosure(app, ui, Edge::Top, Rect::from_center_size(bar.center(), vec2(HANDLE, bar.height() - 2.)));
}

pub(super) fn bottom(app: &mut LightcraftApp, ui: &mut Ui) {
    let bar = ui.max_rect();
    disclosure(app, ui, Edge::Bottom, Rect::from_center_size(bar.center(), vec2(HANDLE, bar.height())));
}

pub(crate) fn body(app: &mut LightcraftApp, ui: &mut Ui, restore_panels: bool) {
    let full = ui.max_rect();
    let t = Tokens::get(ui.ctx());
    let inner = full.shrink2(vec2(RAIL, 0.));
    let mut dock = ui.new_child(egui::UiBuilder::new().id_salt("workspace-body").max_rect(inner));
    dock.set_clip_rect(inner.intersect(ui.clip_rect()));
    docking::show(app, &mut dock);
    for (edge, x) in [(Edge::Left, full.left() + RAIL / 2.), (Edge::Right, full.right() - RAIL / 2.)] {
        let center = pos2(x, full.center().y);
        ui.painter().rect_filled(Rect::from_center_size(center, vec2(RAIL, full.height())), 0., t.inset);
        disclosure(app, ui, edge, Rect::from_center_size(center, vec2(RAIL, full.height().min(100.))));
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
    let r = ui.interact(rect, egui::Id::unique(id), Sense::click());
    let action = i18n::tr(if restore { "Restore" } else { "Minimize" });
    let label = format!("{} · {action}", i18n::tr("Panels"));
    widgets::announce(&r, &label);
    widgets::register_response(id, rect, &r);
    if r.hovered() || restore {
        ui.painter().rect_filled(rect, 4., if r.hovered() { t.hover } else { t.inset });
    }
    let stroke = Stroke::new(1.35, if r.hovered() { t.text } else { t.text_label });
    for x in [-1., 1.] {
        for y in [-1., 1.] {
            let corner = rect.center() + vec2(x, y) * if restore { 2. } else { 6. };
            let d = if restore { 4. } else { -4. };
            ui.painter().add(egui::Shape::line(vec![corner + vec2(x * d, 0.), corner, corner + vec2(0., y * d)], stroke));
        }
    }
    super::material::key_edges(ui, &t, &r, false);
    if r.on_hover_text(label).clicked() {
        super::bar::execute(app, ui, "view.allPanels");
        ui.ctx().request_repaint();
    }
}
