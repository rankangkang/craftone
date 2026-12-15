//! A window-free workspace host. Its only data comes from the public contract.
//! Recording an intent cannot edit a library or start an engine task.
use egui::{FontId, Key, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{FilterKey, QuickFilter, Status};
use lightcraft_workspace_ui::{Labels, Style, quick_filters, status_line};

#[derive(Default)]
struct Host {
    model: Status,
    activity_opens: usize,
    actions: Vec<FilterKey>,
}

fn host(width: f32) -> Harness<'static, Host> {
    let model = Status { selected: 2, visible: 5, dimensions: Some([6000, 4000]), ..Default::default() };
    Harness::builder().with_size(vec2(width, 160.)).build_ui_state(
        |ui, host: &mut Host| {
            let style = Style {
                normal: ui.visuals().text_color(),
                dim: ui.visuals().weak_text_color(),
                accent: ui.visuals().strong_text_color(),
                label: FontId::proportional(11.5),
                small: FontId::proportional(11.),
                key: FontId::proportional(12.),
            };
            let summary = format!("{} selected · {} photos", host.model.selected, host.model.visible);
            let labels = Labels { selection: &summary, activity: "Activity", notice: Some("Ready") };
            egui::Panel::bottom("status").exact_size(25.).show(ui, |ui| {
                let line = status_line(ui, host.model, &style, labels, |ui| {
                    ui.label("Working");
                });
                if line.activity.is_some_and(|b| b.clicked()) {
                    host.activity_opens += 1;
                }
                if let Some(notice) = line.notice {
                    assert!(!notice.rect.intersects(line.selection.rect));
                }
            });
            ui.horizontal(|ui| {
                let keys = [
                    (FilterKey { filter: QuickFilter::Picks, selected: false }, "Picks"),
                    (FilterKey { filter: QuickFilter::Unrated, selected: true }, "Unrated"),
                ];
                if let Some(key) = quick_filters(ui, &style, keys, |_, _, _| {}) {
                    host.actions.push(key);
                }
            });
        },
        Host { model, ..Default::default() },
    )
}

#[test]
fn selection_and_activity_follow_the_host_without_moving_keyboard_focus() {
    let mut h = host(1000.);
    h.run_steps(3);
    h.get_by_label("2 selected · 5 photos");
    h.get_by_label("6000 × 4000");
    for _ in 0..6 {
        if h.get_by_label("Activity").is_focused() {
            break;
        }
        h.key_press(Key::Tab);
        h.run_steps(2);
    }
    assert!(h.get_by_label("Activity").is_focused());
    h.state_mut().model.visible = 4;
    h.run_steps(2);
    h.get_by_label("2 selected · 4 photos");
    assert!(h.get_by_label("Activity").is_focused());
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().activity_opens, 1);
    h.state_mut().model.has_tasks = true;
    h.run_steps(3);
    h.get_by_label("Working");
    assert!(h.query_by_label("Activity").is_none());
}

#[test]
fn narrow_status_and_a_filter_click_return_only_the_requested_intent() {
    let mut h = host(420.);
    h.run_steps(3);
    assert!(h.query_by_label("6000 × 4000").is_none());
    h.get_by_label("Unrated").click();
    h.run_steps(3);
    assert_eq!(h.state().actions, [FilterKey { filter: QuickFilter::Unrated, selected: true }]);
    assert_eq!(h.state().activity_opens, 0);
}

#[test]
fn navigator_uses_one_host_texture_and_the_native_view_only_requests_the_visible_region() {
    use lightcraft_workspace_api::{DisplayMode, PhotoRef};
    use lightcraft_workspace_ui::preview;
    let photo = PhotoRef { library: 7, id: 4 };
    let mut h = Harness::builder().with_size(vec2(640., 480.)).with_pixels_per_point(2.).build_ui(move |ui| {
        let mut calls = 0;
        let frame = preview::navigator(ui, photo, |request| {
            calls += 1;
            assert_eq!(request.photo, photo);
            Some((egui::TextureId::User(1), [240, 120]))
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert!((frame.width() / frame.height() - 2.).abs() < 0.001);
        let screen = ui.ctx().content_rect();
        let image = screen.expand(50.);
        let target = preview::precision_target(photo, DisplayMode::P3, ui.ctx(), image, screen).unwrap();
        assert_eq!(target.request.photo, photo);
        assert!(target.request.origin.into_iter().all(|start| start > 0));
        assert!(target.request.extent[0] < target.request.size[0]);
        assert_eq!(target.request.extent[1], (screen.height() * ui.ctx().pixels_per_point()) as usize);
        assert!(preview::precision_target(photo, DisplayMode::Hdr, ui.ctx(), image, egui::Rect::NOTHING).is_none());
    });
    h.run_steps(2);
}
