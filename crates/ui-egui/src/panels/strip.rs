//! Host adapter for the vertical tool strip at the far right (Presets, Edit, Crop, Remove, Masking, Red Eye …).
//!
//! Pure snapshots, layout thresholds and typed actions live in the workspace crates. This module
//! maps host panel/docking state to the runtime snapshot and dispatches typed actions to commands.

use lightcraft_workspace_api::strip::{Action, RightPanel as ApiRightPanel, Snapshot};
use lightcraft_workspace_runtime::strip as strip_runtime;
use lightcraft_workspace_ui::strip as strip_view;

#[cfg(test)]
use egui::vec2;
#[cfg(test)]
use lightcraft_workspace_api::strip::{GAP, TOP_H};

use super::workspace_text::HostText;
use crate::LightcraftApp;
use crate::state::RightPanel;
#[cfg(test)]
use crate::theme::Tokens;

/// The room the existing fixed-width, centered-content Panel actually leaves unavailable to
/// its neighbor. Its frame response can extend past the host; shell reservation must not
/// confuse this consumed extent with the Panel's requested presentation width.
pub(crate) fn shell_extent(ctx: &egui::Context) -> f32 {
    strip_view::shell_extent(ctx)
}

/// Draw exactly once in the original presentation footprint, independently of the consumed
/// extent.
pub(crate) fn show_in_shell(app: &mut LightcraftApp, ui: &mut egui::Ui, rtl: bool) {
    let snapshot = snapshot(app);
    let actions = strip_view::show_in_shell(ui, rtl, &snapshot, &HostText);
    apply_actions(app, ui.ctx(), &snapshot, actions);
}

pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let snapshot = snapshot(app);
    let actions = strip_view::show(ui, &snapshot, &HostText);
    apply_actions(app, ui.ctx(), &snapshot, actions);
}

fn api_right_panel(panel: RightPanel) -> ApiRightPanel {
    match panel {
        RightPanel::None => ApiRightPanel::None,
        RightPanel::Edit => ApiRightPanel::Edit,
        RightPanel::Crop => ApiRightPanel::Crop,
        RightPanel::Remove => ApiRightPanel::Remove,
        RightPanel::Masking => ApiRightPanel::Masking,
        RightPanel::RedEye => ApiRightPanel::RedEye,
        RightPanel::Versions => ApiRightPanel::Versions,
        RightPanel::Activity => ApiRightPanel::Activity,
        RightPanel::Keywords => ApiRightPanel::Keywords,
        RightPanel::Info => ApiRightPanel::Info,
        RightPanel::Profiles => ApiRightPanel::Profiles,
        RightPanel::Bursts => ApiRightPanel::Bursts,
        RightPanel::Negative => ApiRightPanel::Negative,
    }
}

fn snapshot(app: &LightcraftApp) -> Snapshot {
    let state = strip_runtime::State {
        right: api_right_panel(app.ui.right),
        presets: app.ui.presets,
        locked: app.ui.docking.as_ref().is_some_and(|workspace| workspace.locked),
    };
    strip_runtime::snapshot(app.runtime().session(), state)
}

fn apply_actions(app: &mut LightcraftApp, ctx: &egui::Context, snapshot: &Snapshot, actions: Vec<Action>) {
    for action in actions {
        let toast = matches!(action, Action::Open(_) | Action::Dock(_));
        match strip_runtime::command(app.runtime().session(), snapshot, &action) {
            Ok((id, params)) => {
                if let Err(error) = app.run(id, params)
                    && toast
                {
                    app.toast_error(ctx, error);
                }
            }
            Err(error) if toast => app.toast_error(ctx, error),
            Err(_) => {}
        }
    }
}

/// Panel's documented separator is outside the frame, in its inner-facing outer margin.
#[cfg(test)]
fn frame_with_separator(frame: egui::Frame, style: &egui::Style) -> egui::Frame {
    strip_view::frame_with_separator(frame, style)
}

#[cfg(test)]
fn centered_reservation(outer_width: f32, child_width: f32, frame: egui::Frame) -> f32 {
    strip_view::centered_reservation(outer_width, child_width, frame)
}

#[cfg(test)]
fn presentation_rect(slot: egui::Rect, width: f32, rtl: bool) -> egui::Rect {
    strip_view::presentation_rect(slot, width, rtl)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Services;
    use crate::headless::HeadlessView;

    #[test]
    fn info_ends_as_far_above_the_bottom_as_presets_starts_below_the_top() {
        let mut app = LightcraftApp::new(lightcraft_engine::Session::new(), Services::default());
        let mut view = HeadlessView::new();
        let mut widgets = vec![];
        for frame in 0..3 {
            let raw = HeadlessView::raw_input(vec2(300.0, 700.0), 1.0, frame as f64 / 60.0, vec![]);
            view.run(raw, |ui| show(&mut app, ui));
            widgets = crate::widgets::take_registry(&view.ctx);
        }
        let rect = |id: &str| widgets.iter().find(|(w, _)| w == id).unwrap_or_else(|| panic!("{id} not registered")).1;
        let (presets, keywords, info) = (rect("icon:presets"), rect("icon:keywords"), rect("icon:info"));
        let (top, bottom) = (presets.top(), 700.0 - info.bottom());
        assert!((top - bottom).abs() < 0.5, "Presets starts {top} below the top, Info ends {bottom} above the bottom");
        assert_eq!(info.top() - keywords.bottom(), GAP, "the bottom buttons are spaced like the top ones");
    }

    const BUTTONS: [&str; 11] = [
        "icon:presets",
        "icon:edit",
        "icon:crop",
        "icon:remove",
        "icon:masking",
        "icon:redeye",
        "icon:versions",
        "icon:activity",
        "icon:more",
        "icon:keywords",
        "icon:info",
    ];

    /// Each strip button's rect and whether all of it shows (and takes clicks) in the window.
    fn buttons(h: &crate::headless::Headless) -> Vec<(&'static str, egui::Rect, bool)> {
        BUTTONS
            .iter()
            .map(|id| {
                let rect = crate::control::widget_rect(&h.app, id).unwrap_or_else(|| panic!("{id} not registered"));
                let hit = crate::control::widget_hit(&h.app, id).unwrap_or_else(|| panic!("{id} has no widget"));
                let shown = hit.interact_rect.intersect(h.view.ctx.content_rect());
                (*id, rect, shown.is_positive() && shown.height() >= rect.height() - 0.5)
            })
            .collect()
    }

    fn assert_no_overlap(buttons: &[(&str, egui::Rect, bool)], case: &str) {
        for pair in buttons.windows(2) {
            let ((a, ra, _), (b, rb, _)) = (pair[0], pair[1]);
            assert!(rb.top() >= ra.bottom(), "{case}: {b} {rb:?} overlaps {a} {ra:?}");
        }
    }

    /// Steps the app until the strip's buttons stop moving (its scroll is animated).
    fn settle(h: &mut crate::headless::Headless) {
        let (mut last, mut still) = (Vec::new(), 0);
        for _ in 0..60 {
            h.step();
            let now: Vec<_> = BUTTONS.iter().map(|id| crate::control::widget_rect(&h.app, id)).collect();
            still = if now == last { still + 1 } else { 0 };
            if still == 3 {
                return;
            }
            last = now;
        }
    }

    /// Turns the wheel over the strip, all the way up (`dy` > 0) or down.
    fn wheel(h: &mut crate::headless::Headless, dy: f32) {
        let over = egui::pos2(buttons(h)[0].1.center().x, h.view.ctx.content_rect().center().y);
        h.app.synthetic.push(egui::Event::PointerMoved(over));
        h.app.synthetic.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, dy),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        });
        settle(h);
        // (the pointer stays over the strip; a key press comes after the wheel's gesture has wound down)
        for _ in 0..120 {
            h.step();
        }
        settle(h);
    }

    /// The strip button with the keyboard focus, and whether all of it shows.
    fn focused_button(h: &crate::headless::Headless) -> Option<(&'static str, bool)> {
        let focused = craft::ui::runtime::focus::focused_rec(&h.view.ctx)?.stop.id;
        buttons(h)
            .into_iter()
            .find(|(id, ..)| crate::control::widget_hit(&h.app, id).is_some_and(|hit| hit.id == focused))
            .map(|(id, _, shown)| (id, shown))
    }

    /// Presses Tab (or Shift+Tab) until the focus is on `until` (`None`: until it leaves the strip), checking
    /// that each strip button the focus lands on shows in full.
    fn walk(h: &mut crate::headless::Headless, shift: bool, until: Option<&str>, case: &str) {
        let modifiers = if shift { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE };
        // (more presses than the app has focus stops before the strip)
        for _ in 0..40 {
            for pressed in [true, false] {
                h.app.synthetic.push(egui::Event::Key { key: egui::Key::Tab, physical_key: None, pressed, repeat: false, modifiers });
                h.step();
            }
            settle(h);
            let focused = focused_button(h);
            if let Some((id, shown)) = focused {
                assert!(shown, "{case}: {id} has the keyboard focus but is out of view");
            }
            if focused.map(|f| f.0) == until {
                return;
            }
        }
        panic!("{case}: the focus never reached {until:?}");
    }

    /// Issue #4711: in a window too short for both groups (the app's minimum size, or a large interface
    /// zoom), the buttons overlapped and More was drawn under Keywords. Now no button covers another, from the
    /// first frame, and each one shows, at the top or once the strip is scrolled down.
    #[test]
    fn in_a_short_strip_no_button_covers_another_and_each_can_be_reached() {
        for (size, zoom) in [([900.0, 560.0], 1.0), ([1280.0, 800.0], 1.5), ([1600.0, 1000.0], 2.0), ([1600.0, 1000.0], 1.0)] {
            let case = format!("{}x{} at zoom {zoom}", size[0], size[1]);
            let mut app = LightcraftApp::new(lightcraft_engine::Session::new(), Services::default());
            app.ui.settings.gpu = false;
            let mut h = crate::headless::Headless::new(app, size, 1.0);
            h.view.ctx.set_zoom_factor(zoom);
            for frame in 0..4 {
                h.step();
                if crate::control::widget_rect(&h.app, "icon:info").is_some() {
                    assert_no_overlap(&buttons(&h), &format!("{case}, frame {frame}"));
                }
            }
            let before = buttons(&h);
            assert!(before[0].2, "{case}: Presets shows");
            let (presets, more) = (before[0].1, before[8].1);
            assert!((more.bottom() - presets.top() - TOP_H).abs() < 0.5, "{case}: Presets to More is {TOP_H} high");
            wheel(&mut h, -2000.0);
            let after = buttons(&h);
            for ((id, _, shown_before), (_, _, shown_after)) in before.iter().zip(&after) {
                assert!(*shown_before || *shown_after, "{case}: {id} never shows");
            }
            if size == [1600.0, 1000.0] && zoom == 1.0 {
                // with room for both groups the layout is as before: nothing scrolls, and Info ends as far above
                // the strip's bottom as Presets starts below its top
                assert!(before.iter().all(|b| b.2), "{case}: every button shows");
                assert_eq!(before.iter().map(|b| b.1).collect::<Vec<_>>(), after.iter().map(|b| b.1).collect::<Vec<_>>(), "{case}: nothing scrolls");
                let strip = h.view.ctx.content_rect(); // (the strip runs from under the top bar to the window's bottom)
                let (top, bottom) = (presets.top() - Tokens::get(&h.view.ctx).top_bar_h, strip.bottom() - before[10].1.bottom());
                assert!((top - bottom).abs() < 0.5, "{case}: Presets starts {top} below the strip's top, Info ends {bottom} above its bottom");
            }
        }
    }

    /// In a strip that scrolls, a press near a button's right edge goes to the button: no scroll bar is drawn over it.
    #[test]
    fn in_a_short_strip_the_right_edge_of_a_button_takes_its_click() {
        let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services { png: None, ..Default::default() });
        app.ui.settings.gpu = false;
        let mut h = crate::headless::Headless::new(app, [900.0, 560.0], 1.0);
        settle(&mut h);
        let crop = buttons(&h)[2].1;
        let at = egui::pos2(crop.right() - 4.0, crop.center().y);
        h.app.synthetic.push(egui::Event::PointerMoved(at));
        settle(&mut h);
        for pressed in [true, false] {
            h.app.synthetic.push(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
        }
        settle(&mut h);
        assert_eq!(h.app.ui.right, RightPanel::Crop, "the press at {at:?} opens Crop");
    }

    /// A strip scrolled down, then made tall enough for both groups, then short again, starts again at the top,
    /// with Presets in view.
    #[test]
    fn a_strip_that_scrolls_again_starts_at_the_top() {
        let mut app = LightcraftApp::new(lightcraft_engine::Session::new(), Services::default());
        app.ui.settings.gpu = false;
        let mut h = crate::headless::Headless::new(app, [900.0, 560.0], 1.0);
        settle(&mut h);
        wheel(&mut h, -2000.0);
        assert!(!buttons(&h)[0].2, "scrolled down, Presets is out of view");
        h.size = vec2(900.0, 1000.0);
        settle(&mut h);
        assert!(buttons(&h).iter().all(|b| b.2), "tall enough, every button shows");
        h.size = vec2(900.0, 560.0);
        settle(&mut h);
        assert!(buttons(&h)[0].2, "short again, the strip starts at the top");
    }

    /// In a strip too short for both groups, the keyboard focus is never on a button out of sight: not on a walk
    /// down the strip, not on Shift+Tab into Info from the region after the strip while it shows its top, and not on
    /// Tab into Presets while the strip is scrolled down.
    #[test]
    fn in_a_short_strip_the_focused_button_is_brought_into_view() {
        // (with a photo open, so every button takes the focus)
        let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services { png: None, ..Default::default() });
        assert!(app.session.active().is_some(), "the demo opens a photo");
        app.ui.settings.gpu = false;
        let mut h = crate::headless::Headless::new(app, [900.0, 560.0], 1.0);
        settle(&mut h);
        assert!(!buttons(&h)[10].2, "Info starts out of view");
        walk(&mut h, false, Some("icon:info"), "Tab down the strip");
        walk(&mut h, false, None, "Tab out of the strip");
        wheel(&mut h, 2000.0);
        assert!(!buttons(&h)[10].2, "Info is out of view again");
        walk(&mut h, true, Some("icon:info"), "Shift+Tab into Info from after the strip");
        walk(&mut h, true, None, "Shift+Tab up and out of the strip");
        wheel(&mut h, -2000.0);
        assert!(!buttons(&h)[0].2, "Presets is out of view");
        walk(&mut h, false, Some("icon:presets"), "Tab into Presets from before the strip");
    }
}

#[cfg(test)]
mod intrinsic_reservation_tests {
    use super::*;
    use crate::headless::HeadlessView;

    #[test]
    fn intrinsic_extent_matches_actual_panel_with_and_without_overflow() {
        for width in [1025.0, 1400.0] {
            for scale in [1.0, 1.25, 2.0] {
                for child_width in [32.0, 48.0] {
                    for stroke in [0.0, 1.0, 2.0] {
                        let mut view = HeadlessView::new();
                        for frame_index in 0..3 {
                            let raw = HeadlessView::raw_input(vec2(width, 768.0), scale, frame_index as f64 / 60.0, vec![]);
                            view.run(raw, |ui| {
                                let frame = egui::Frame::NONE.stroke(egui::Stroke::new(stroke, egui::Color32::GRAY));
                                let expected = centered_reservation(48.0, child_width, frame_with_separator(frame, ui.style()));
                                let root = ui.available_rect_before_wrap();
                                egui::Panel::right("intrinsic-regression").exact_size(48.0).resizable(false).frame(frame).show(ui, |ui| {
                                    ui.vertical_centered(|ui| {
                                        ui.allocate_exact_size(vec2(child_width, 40.0), egui::Sense::hover());
                                    });
                                });
                                let actual = root.right() - ui.available_rect_before_wrap().right();
                                assert_eq!(actual, expected, "width={width} scale={scale} child={child_width} stroke={stroke}");
                                if child_width == 32.0 {
                                    assert_eq!(actual, 48.0, "a non-overflowing child must not receive a parity offset");
                                }
                            });
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn presentation_footprint_is_unchanged_on_both_end_sides() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let width = Tokens::get(&ctx).strip_w;
        let extent = shell_extent(&ctx);
        for outer in [1025.0, 1400.0] {
            for rtl in [false, true] {
                let slot = if rtl {
                    egui::Rect::from_min_max(egui::pos2(0.0, 42.0), egui::pos2(extent, 768.0))
                } else {
                    egui::Rect::from_min_max(egui::pos2(outer - extent, 42.0), egui::pos2(outer, 768.0))
                };
                let rect = presentation_rect(slot, width, rtl);
                assert_eq!(rect.width(), width);
                assert_eq!((rect.top(), rect.bottom()), (slot.top(), slot.bottom()));
                if rtl {
                    assert_eq!((rect.left(), rect.right()), (0.0, width));
                } else {
                    assert_eq!((rect.left(), rect.right()), (outer - width, outer));
                }
            }
        }
    }
}
