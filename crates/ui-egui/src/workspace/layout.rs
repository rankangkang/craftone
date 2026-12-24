//! The ordinary two-shelf layout doesn't need a tab and a drag bar for each single
//! panel. Custom layouts and explicit arrangement use the shared docking host.
use crate::{
    LightcraftApp, UiState,
    docking::Panel,
    i18n,
    state::{LEFT_WIDTH, RIGHT_WIDTH, RightPanel},
    theme::Tokens,
    widgets,
};
use egui::{Rect, Stroke, Ui, UiBuilder};
use lightcraft_workspace_ui::layout::{self, Width};
use serde_json::json;

fn limits() -> [Width; 2] {
    [LEFT_WIDTH, RIGHT_WIDTH].map(|w| Width { min: w.min, max: w.max, default: w.default })
}
pub(super) fn fits_browser(width: f32, auxiliary: bool, left: bool, right_width: f32) -> bool {
    layout::fits_browser(width, auxiliary, left, right_width, limits())
}
pub(crate) fn arranging(ui: &UiState) -> bool {
    ui.workflow.as_ref().is_some_and(|w| w.navigation.arrange)
}

pub(crate) fn standard_layout(app: &mut LightcraftApp, ui: &mut Ui, canvas: &mut Option<Ui>) {
    let mat = ui.max_rect();
    let left = app.ui.left_panel;
    let right = app.ui.right != RightPanel::None;
    // Keep one stable photo rect for the whole tool session. Neither the
    // selection nor the number of entries affects horizontal space.
    let aux = app.ui.workflow.as_ref().and_then(|w| w.auxiliary);
    let secondary = super::mode(&app.ui) == Some(super::Mode::Develop)
        && app.runtime().active_photo_id().is_some()
        && (aux.is_some() || matches!(app.ui.right, RightPanel::Masking | RightPanel::Profiles))
        && fits_browser(mat.width(), aux.is_some(), left, app.ui.right_width);
    let widths = [app.ui.left_width, app.ui.right_width];
    let panes = layout::columns(mat, left, right, widths, limits(), secondary, aux.is_some());
    let mut region = |app: &mut LightcraftApp, ui: &mut Ui, panel, rect: Rect| {
        let mut child = ui.new_child(UiBuilder::new().id_salt(("workspace-pane", panel)).max_rect(rect));
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        crate::docking::draw_panel(app, &mut child, panel, canvas, secondary);
    };
    if let Some(rect) = panes.left {
        region(app, ui, Panel::Library, rect);
    }
    if let Some(rect) = panes.right {
        if let Some(browser) = panes.browser {
            let mut side = ui.new_child(UiBuilder::new().id_salt(("tool-browser", app.ui.right)).max_rect(browser));
            side.set_clip_rect(browser.intersect(ui.clip_rect()));
            widgets::announce_region(
                &side,
                egui::accesskit::Role::Complementary,
                i18n::tr(if let Some(k) = aux {
                    super::auxiliary::title(k)
                } else if app.ui.right == RightPanel::Masking {
                    "Masks"
                } else {
                    "Profiles"
                }),
            );
            let t = Tokens::get(ui.ctx());
            ui.painter().rect_filled(browser, 0., t.chrome);
            ui.painter().vline(browser.left() - 1., browser.y_range(), Stroke::new(2., t.divider));
            if let Some(id) = app.runtime().active_photo_id() {
                if let Some(k) = aux {
                    widgets::register(&side, format!("panel:{k}_browser"), browser);
                    super::auxiliary::show(app, &mut side, id, k);
                } else if app.ui.right == RightPanel::Masking {
                    widgets::register(&side, "panel:mask_browser", browser);
                    crate::panels::masking::browser(app, &mut side, id);
                } else {
                    widgets::register(&side, "panel:profile_browser", browser);
                    crate::panels::profiles::browser(app, &mut side, id);
                }
            }
        }
        region(app, ui, Panel::Tools, rect);
    }
    region(app, ui, Panel::Canvas, panes.canvas);
    let style = super::sheet::palette(ui, &Tokens::get(ui.ctx()));
    for (index, left) in [true, false].into_iter().enumerate() {
        let Some(rect) = panes.seam(left) else { continue };
        let name = if left { "Library" } else { "Tools" };
        let id = if left { "leftWidth" } else { "rightWidth" };
        let label = format!("{} · {}", i18n::tr(name), i18n::tr("Resize panels"));
        let (grip, new) = layout::resize(ui, &style, rect, left, limits()[index], widths[index], &label);
        widgets::register_response(format!("workspace:{id}"), rect, &grip);
        let Some(new) = new else { continue };
        if left {
            app.ui.left_width = new;
        } else {
            app.ui.right_width = new;
        }
        if let Err(e) = crate::docking::set_widths(&mut app.ui, &json!({(id):new})) {
            app.toast_error(ui.ctx(), e);
        }
    }
}
