//! Host adapter for the classic bottom bar.
//!
//! Pure snapshots, responsive layout and typed actions live in the workspace crates. This module
//! maps host view state to the runtime snapshot and dispatches typed actions to registered commands.

use egui::Rect;
use serde_json::Value;

use lightcraft_workspace_api::bottombar::{Action, Snapshot, ViewMode as ApiViewMode, Zoom as ApiZoom};
use lightcraft_workspace_runtime::bottombar as bottombar_runtime;
use lightcraft_workspace_ui::bottombar as bottombar_view;

#[cfg(test)]
use egui::{pos2, vec2};
#[cfg(test)]
use serde_json::json;

use super::workspace_text::HostText;
use crate::LightcraftApp;
use crate::state::{ViewMode, Zoom};

fn api_view(view: ViewMode) -> ApiViewMode {
    match view {
        ViewMode::PhotoGrid => ApiViewMode::PhotoGrid,
        ViewMode::SquareGrid => ApiViewMode::SquareGrid,
        ViewMode::Detail => ApiViewMode::Detail,
        ViewMode::Compare => ApiViewMode::Compare,
        ViewMode::Survey => ApiViewMode::Survey,
        ViewMode::Reference => ApiViewMode::Reference,
        ViewMode::People => ApiViewMode::People,
        ViewMode::Map => ApiViewMode::Map,
    }
}

fn api_zoom(zoom: Zoom) -> ApiZoom {
    match zoom {
        Zoom::Fit => ApiZoom::Fit,
        Zoom::Fill => ApiZoom::Fill,
        Zoom::Percent(percent) => ApiZoom::Percent(percent),
    }
}

fn active_target(app: &LightcraftApp) -> bool {
    crate::panels::compare::culling(app) || (app.ui.presentation().workspace_controls && !crate::workspace::review::grid_batch(app))
}

fn runtime_state(app: &LightcraftApp) -> bottombar_runtime::State {
    bottombar_runtime::State {
        view: api_view(app.ui.view),
        zoom: api_zoom(app.ui.zoom),
        click_zoom: app.ui.click_zoom,
        thumb_size: app.ui.thumb_size,
        auto_advance: app.ui.auto_advance,
        filmstrip: app.ui.filmstrip,
        before_after: app.ui.before_after.is_layout(),
        face_boxes: app.ui.face_boxes,
        active_target: active_target(app),
    }
}

fn snapshot(app: &LightcraftApp) -> Snapshot {
    bottombar_runtime::snapshot(app.runtime().session(), runtime_state(app))
}

fn apply_actions(app: &mut LightcraftApp, ctx: &egui::Context, snapshot: &Snapshot, actions: Vec<Action>) {
    for action in actions {
        match bottombar_runtime::effect(app.runtime().session(), snapshot, &action) {
            Ok(bottombar_runtime::Effect::Command((id, params))) => {
                if matches!(action, Action::Transfer) {
                    let has_clip = snapshot.has_clipboard;
                    let result = app.run(id, params);
                    let unmeasured = result
                        .as_ref()
                        .ok()
                        .and_then(|value| value.get("notMeasured"))
                        .and_then(Value::as_array)
                        .is_some_and(|measured| !measured.is_empty());
                    if !unmeasured {
                        let msg = if has_clip { "Settings pasted" } else { "Edit settings copied" };
                        app.toast(ctx, crate::i18n::tr(msg));
                    }
                } else {
                    let _ = app.run(id, params);
                }
            }
            Ok(bottombar_runtime::Effect::ThumbSize(size)) => app.ui.thumb_size = size,
            Err(_) => {}
        }
    }
}

pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let snapshot = snapshot(app);
    let actions = bottombar_view::show(ui, &snapshot, &HostText);
    apply_actions(app, ui.ctx(), &snapshot, actions);
}

/// The right-hand group (zoom, view toggles or thumbnail size); returns its left edge.
pub(crate) fn right_side(app: &mut LightcraftApp, ui: &mut egui::Ui, full: Rect, compact_zoom: bool) -> f32 {
    let snapshot = snapshot(app);
    let (left, actions) = bottombar_view::right_side(ui, full, compact_zoom, &snapshot, &HostText);
    apply_actions(app, ui.ctx(), &snapshot, actions);
    left
}

/// Compatibility seam for the pill's visual regression, routing through the standalone renderer.
#[cfg(test)]
fn centre(app: &mut LightcraftApp, ui: &mut egui::Ui, full: Rect, from: f32, to: f32) {
    let snapshot = snapshot(app);
    let actions = bottombar_view::centre(ui, full, from, to, &snapshot, &HostText);
    apply_actions(app, ui.ctx(), &snapshot, actions);
}

#[cfg(test)]
mod visual_regressions {
    use super::*;

    fn scaled_input(size: egui::Vec2, scale: f32) -> egui::RawInput {
        let mut input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)), ..Default::default() };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
        input
    }

    #[test]
    fn capture_bottom_bar_visual_fixtures() {
        let Some(directory) = std::env::var_os("CRAFT_UI_VISUAL_FIXTURES").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&directory).unwrap();
        for width in [280.0, 400.0, 600.0, 1000.0] {
            for view in [
                ViewMode::PhotoGrid,
                ViewMode::SquareGrid,
                ViewMode::Detail,
                ViewMode::Compare,
                ViewMode::Survey,
                ViewMode::Reference,
                ViewMode::People,
            ] {
                for scale in [1.0, 1.5, 2.0] {
                    let mut app = LightcraftApp::new(lightcraft_engine::Session::new(), Default::default());
                    app.ui.view = view;
                    let mut ready = false;
                    let mut harness =
                        egui_kittest::Harness::builder().with_size(vec2(width, 100.0)).with_pixels_per_point(scale).wgpu().build_ui_state(
                            move |ui, app: &mut LightcraftApp| {
                                if !ready {
                                    crate::theme::install_fonts(ui.ctx());
                                    crate::theme::apply(ui.ctx());
                                    ready = true;
                                    return;
                                }
                                crate::widgets::take_registry(ui.ctx());
                                show(app, ui);
                            },
                            app,
                        );
                    harness.input_mut().max_texture_side = Some(8192);
                    harness.run_steps(4);
                    let stem = format!("lightcraft-bottom-{view:?}-{width}-{scale}x");
                    harness.render().unwrap().save(directory.join(format!("{stem}.png"))).unwrap();
                    let panel_id = harness.ctx.viewport_id().root_ui_id().with("bottom_bar");
                    let panel = egui::containers::panel::PanelState::load(&harness.ctx, panel_id).unwrap().outer_rect;
                    let controls: serde_json::Map<String, serde_json::Value> = crate::widgets::take_registry(&harness.ctx)
                        .into_iter()
                        .map(|(id, r)| (id, json!([r.left(), r.top(), r.width(), r.height()])))
                        .collect();
                    std::fs::write(
                        directory.join(format!("{stem}.json")),
                        serde_json::to_vec_pretty(&json!({
                            "screen": [width, 100.0], "scale": scale,
                            "regions": {"bottom-bar": [panel.left(), panel.top(), panel.width(), panel.height()]},
                            "controls": controls
                        }))
                        .unwrap(),
                    )
                    .unwrap();
                }
            }
        }
    }

    #[test]
    fn bottom_bar_controls_do_not_overlap_in_narrow_canvas() {
        for width in [280.0, 400.0, 600.0, 1000.0] {
            for view in [
                ViewMode::PhotoGrid,
                ViewMode::SquareGrid,
                ViewMode::Detail,
                ViewMode::Compare,
                ViewMode::Survey,
                ViewMode::Reference,
                ViewMode::People,
            ] {
                for scale in [1.0, 1.5, 2.0] {
                    let ctx = egui::Context::default();
                    crate::theme::install_fonts(&ctx);
                    crate::theme::apply(&ctx);
                    let mut app = LightcraftApp::new(lightcraft_engine::Session::new(), Default::default());
                    app.ui.view = view;
                    let mut output = ctx.run_ui(scaled_input(vec2(width, 100.0), scale), |ui| show(&mut app, ui));
                    output.textures_delta.clear();
                    assert_eq!(ctx.content_rect().size(), vec2(width, 100.0));
                    assert_eq!(ctx.pixels_per_point(), scale);
                    let controls = crate::widgets::take_registry(&ctx);
                    assert!(!controls.is_empty());
                    for (index, (id, rect)) in controls.iter().enumerate() {
                        assert!(rect.left() >= 0.0 && rect.right() <= width, "{view:?} at {width}: {id} outside viewport: {rect:?}");
                        for (other_id, other) in controls.iter().skip(index + 1) {
                            assert!(!rect.intersect(*other).is_positive(), "{view:?} at {width}: {id} overlaps {other_id}: {rect:?} / {other:?}");
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn compact_view_menu_opens_and_changes_view_by_keyboard() {
        use egui_kittest::kittest::Queryable;

        for scale in [1.0, 1.5, 2.0] {
            let app = LightcraftApp::new(lightcraft_engine::Session::new(), Default::default());
            let mut ready = false;
            let mut harness = egui_kittest::Harness::builder().with_size(vec2(280.0, 640.0)).with_pixels_per_point(scale).build_ui_state(
                move |ui, app: &mut LightcraftApp| {
                    if !ready {
                        crate::theme::install_fonts(ui.ctx());
                        crate::theme::apply(ui.ctx());
                        // the framework menus need the runtime installed, as the app does at startup
                        app.install_framework(ui.ctx());
                        ready = true;
                        return;
                    }
                    crate::shortcuts::handle(app, ui.ctx());
                    crate::widgets::take_registry(ui.ctx());
                    show(app, ui);
                },
                app,
            );
            harness.run_steps(4);
            assert_eq!(harness.ctx.content_rect().size(), vec2(280.0, 640.0));
            assert_eq!(harness.ctx.pixels_per_point(), scale);
            let mut focused = false;
            for _ in 0..12 {
                harness.key_press(egui::Key::Tab);
                harness.run_steps(3);
                focused = harness.get_by_label("View").is_focused();
                if focused {
                    break;
                }
            }
            assert!(focused, "Tab reaches the compact View control at {scale}x");
            harness.key_press(egui::Key::Space);
            harness.run_steps(3);
            let mut people_focused = false;
            // the menu's rows are one roving group: the arrow keys move through them
            for _ in 0..20 {
                harness.key_press(egui::Key::ArrowDown);
                harness.run_steps(3);
                people_focused = harness.get_by_label("People").is_focused();
                if people_focused {
                    break;
                }
            }
            assert!(people_focused, "ArrowDown reaches People at {scale}x");
            harness.key_press(egui::Key::Space);
            harness.run_steps(3);
            assert_eq!(harness.state().ui.view, ViewMode::People, "keyboard activation dispatches the view command");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Services;
    use crate::headless::HeadlessView;

    #[test]
    fn zoom_menu_reaches_the_zoom_ceiling() {
        use lightcraft_workspace_api::bottombar::{ZOOM_MENU, Zoom as ApiZoom};
        let percents: Vec<f32> = ZOOM_MENU.iter().filter_map(|option| if let ApiZoom::Percent(p) = option.zoom { Some(p) } else { None }).collect();
        assert!(percents.windows(2).all(|w| w[0] < w[1]), "the entries climb: {percents:?}");
        assert!(percents.iter().all(|&p| p <= crate::state::MAX_ZOOM), "no entry past the zoom ceiling: {percents:?}");
        assert_eq!(percents.last().copied(), Some(crate::state::MAX_ZOOM), "the dropdown tops out at the zoom ceiling");
        for option in ZOOM_MENU {
            if let ApiZoom::Percent(p) = option.zoom {
                assert_eq!(option.label, format!("{p:.0}%"), "the entry's label matches the bar's zoom readout");
            }
        }
    }

    #[test]
    fn rating_and_flag_buttons_keep_padding_inside_the_pill() {
        for scale in [1.0, 2.0] {
            for room in [240.0, 500.0] {
                let mut app = LightcraftApp::new(lightcraft_engine::Session::new(), Services::default());
                let mut view = HeadlessView::new();
                for frame in 0..3 {
                    let raw = HeadlessView::raw_input(vec2(700.0, 40.0), scale, frame as f64 / 60.0, vec![]);
                    view.run(raw, |ui| {
                        let full = ui.max_rect();
                        centre(&mut app, ui, full, 20.0, 20.0 + room);
                    });
                    let widgets = crate::widgets::take_registry(&view.ctx);
                    let star = widgets.iter().find(|(id, _)| id == "star:bottom:1").unwrap().1;
                    let pill = view
                        .shapes
                        .iter()
                        .find_map(|shape| match &shape.shape {
                            egui::Shape::Rect(rect) if rect.rect.contains(star.center()) && rect.rect.height() == 30.0 => Some(rect.rect),
                            _ => None,
                        })
                        .unwrap();
                    let inner = pill.shrink2(vec2(10.0, 4.0));
                    for (id, rect) in &widgets {
                        if id.starts_with("star:bottom:") || id.starts_with("flag:") {
                            assert!(inner.contains_rect(*rect), "{id} {rect:?} exceeds the pill's padded bounds {inner:?} at scale {scale}");
                        }
                    }
                    assert!(pill.left() >= 20.0 && pill.right() <= 20.0 + room);
                    if let Some((_, copy)) = widgets.iter().find(|(id, _)| id == "button:copySettings") {
                        assert!(copy.left() >= pill.right() + 10.0);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "bottombar/sort_popup_external_20261119.rs"]
mod sort_popup_external_20261119;

#[cfg(test)]
#[path = "bottombar/pick_flow_tests.rs"]
mod pick_flow_tests;

#[cfg(test)]
#[path = "bottombar/copy_paste_flow_tests.rs"]
mod copy_paste_flow_tests;

pub(crate) fn workspace_sort_menu(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let snapshot = snapshot(app);
    let actions = bottombar_view::workspace_sort_menu(ui, &snapshot, &HostText);
    apply_actions(app, ui.ctx(), &snapshot, actions);
}
