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
use egui::{Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use serde_json::json;

// Leave the same space for the photo when deciding whether to split and
// when actually sizing both inspectors. The ordinary docking minimum is
// for a single column and makes the photo too small beside two of them.
const PHOTO_WITH_BROWSER: f32 = 480.;
const BROWSER_MIN: f32 = 200.;
const BROWSER_WIDTH: f32 = 234.;
const AUXILIARY_WIDTH: f32 = 334.;

pub(super) fn fits_browser(width: f32, auxiliary: bool, left: bool, right_width: f32) -> bool {
    let browser = if auxiliary {
        AUXILIARY_WIDTH
    } else if left {
        BROWSER_WIDTH
    } else {
        BROWSER_MIN
    };
    let panels = if left { LEFT_WIDTH.min + RIGHT_WIDTH.clamp(right_width) + 9. } else { RIGHT_WIDTH.min + 6. };
    width >= PHOTO_WITH_BROWSER + browser + panels
}

pub(crate) fn arranging(ui: &UiState) -> bool {
    ui.workflow.as_ref().is_some_and(|w| w.arrange)
}

pub(crate) fn standard_layout(app: &mut LightcraftApp, ui: &mut Ui, mut draw: impl FnMut(&mut LightcraftApp, &mut Ui, Panel, bool)) {
    let mut mat = ui.max_rect();
    let left = app.ui.left_panel;
    let right = app.ui.right != RightPanel::None;
    // Keep one stable photo rect for the whole tool session. Neither the
    // selection nor the number of entries affects horizontal space.
    let aux = app.ui.workflow.as_ref().and_then(|w| w.auxiliary);
    let secondary = super::mode(&app.ui) == Some(super::Mode::Develop)
        && app.session.active().is_some()
        && (aux.is_some() || matches!(app.ui.right, RightPanel::Masking | RightPanel::Profiles))
        && fits_browser(mat.width(), aux.is_some(), left, app.ui.right_width);
    let extra = if secondary && aux.is_some() {
        AUXILIARY_WIDTH
    } else if secondary {
        (mat.width() - PHOTO_WITH_BROWSER - RIGHT_WIDTH.clamp(app.ui.right_width) - 6.).clamp(BROWSER_MIN, BROWSER_WIDTH)
    } else {
        0.
    };
    let available = (mat.width() - 160.).max(0.);
    let rw = if secondary {
        RIGHT_WIDTH.clamp(app.ui.right_width).min((mat.width() - extra - PHOTO_WITH_BROWSER - 6.).max(RIGHT_WIDTH.min))
    } else if right {
        RIGHT_WIDTH.clamp(app.ui.right_width).min((available - if left { LEFT_WIDTH.min } else { 0. }).max(RIGHT_WIDTH.min)).min(mat.width() * 0.72)
    } else {
        0.
    };
    let lw = if secondary && left {
        let room = mat.width() - rw - extra - PHOTO_WITH_BROWSER - 9.;
        LEFT_WIDTH.clamp(app.ui.left_width).min(room.max(LEFT_WIDTH.min))
    } else if left {
        LEFT_WIDTH.clamp(app.ui.left_width).min((available - rw).max(0.))
    } else {
        0.
    };
    let mut region = |app: &mut LightcraftApp, ui: &mut Ui, panel, rect: Rect| {
        let mut child = ui.new_child(UiBuilder::new().id_salt(("workspace-pane", panel)).max_rect(rect));
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        draw(app, &mut child, panel, secondary);
    };
    if lw > 0. {
        let mut rect = mat;
        rect.max.x = rect.left() + lw;
        region(app, ui, Panel::Library, rect);
        mat.min.x = rect.right() + 3.;
    }
    if rw > 0. {
        let mut rect = mat;
        rect.min.x = rect.right() - rw;
        mat.max.x = rect.left() - 3.;
        if secondary {
            let mut browser = mat;
            browser.min.x = browser.right() - extra;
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
            if let Some(id) = app.session.active() {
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
            mat.max.x = browser.left() - 2.;
        }
        region(app, ui, Panel::Tools, rect);
    }
    region(app, ui, Panel::Canvas, mat);
    if lw > 0. {
        seam(app, ui, mat, true);
    }
    if rw > 0. {
        seam(app, ui, mat.translate(vec2(if secondary { extra + 2. } else { 0. }, 0.)), false);
    }
}

fn seam(app: &mut LightcraftApp, ui: &mut Ui, mat: Rect, left: bool) {
    let x = if left { mat.left() - 1.5 } else { mat.right() + 1.5 };
    let r = Rect::from_center_size(pos2(x, mat.center().y), vec2(7., mat.height()));
    let id = if left { "leftWidth" } else { "rightWidth" };
    let t = Tokens::get(ui.ctx());
    let grip = ui.interact(r, ui.make_persistent_id(id), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    let (limits, width, name) = if left { (LEFT_WIDTH, app.ui.left_width, "Library") } else { (RIGHT_WIDTH, app.ui.right_width, "Tools") };
    let label = format!("{} · {}", i18n::tr(name), i18n::tr("Resize panels"));
    grip.widget_info(|| egui::WidgetInfo::slider(true, width.into(), label.clone()));
    widgets::register_response(format!("workspace:{id}"), r, &grip);
    let active = grip.hovered() || grip.dragged() || grip.has_focus();
    ui.painter().vline(x, mat.y_range(), Stroke::new(2., if active { t.accent } else { t.divider }));
    let direction = if left { 1. } else { -1. };
    ui.painter().vline(x - direction, mat.y_range(), Stroke::new(1., t.button));
    let (inc, dec) = widgets::accessibility_nudge(ui, &grip);
    let keys = if grip.has_focus() {
        ui.input_mut(|i| {
            let axis = |i: &mut egui::InputState, key| if i.consume_key(egui::Modifiers::NONE, key) { 10. } else { 0. };
            axis(i, egui::Key::ArrowRight) - axis(i, egui::Key::ArrowLeft)
        })
    } else {
        0.
    };
    let delta = if inc {
        10.
    } else if dec {
        -10.
    } else {
        (grip.drag_delta().x + keys) * direction
    };
    if delta != 0. || grip.double_clicked() {
        let new = if grip.double_clicked() { limits.default } else { limits.clamp(width + delta) };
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
