//! Complete surfaces mounted without an engine, renderer or host callbacks.
use super::import_forms::setup;
use egui::{Key, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{map as m, printing as p};
use lightcraft_workspace_ui::{labels::Labels, locations, print_view as view, registry, theme, tracks};
fn page() -> p::View {
    p::View {
        key: p::Key { library: 42, document: 1 },
        layout: p::LayoutView {
            style: p::Style::CustomPackage,
            page: p::PageSetupView {
                paper: "letter".into(),
                custom_width: 8.5,
                custom_height: 11.,
                orientation: p::Orientation::Portrait,
                margins: p::Margins { left: 0.2, right: 0.2, top: 0.2, bottom: 0.2 },
            },
            grid: p::GridView { columns: 1, rows: 1, spacing_x: 0.1, spacing_y: 0.1, keep_square: false },
            spacing: 0.1,
            cells: vec![
                p::Cell { id: 1, page: 0, rect: p::Rect::new(0.3, 0.4, 2., 2.), photo: None },
                p::Cell { id: 2, page: 0, rect: p::Rect::new(3., 0.4, 3., 2.), photo: None },
            ],
        },
        image: p::ImageView {
            zoom_to_fill: true,
            rotate_to_fit: true,
            border_enabled: true,
            border_width: 0.05,
            border_color: [255; 3],
            stroke_enabled: true,
            stroke_width_pt: 1.,
            stroke_color: [0; 3],
        },
        page: p::PageView { background: [255; 3], page_numbers: true, page_info: true, crop_marks: true },
        guides: p::GuidesView {
            show_rulers: true,
            units: p::Unit::Inches,
            snap: p::Snap::Off,
            grid_size: 0.1,
            show_margins: true,
            show_bleed: false,
            show_page_grid: false,
            show_cells: true,
            show_dimensions: true,
        },
        job: p::JobView {
            ppi: 300.,
            color: p::ColorView {
                profile: p::Profile::Managed { space: p::ManagedSpace::Srgb },
                intent: p::Intent::Relative,
                black_point_compensation: true,
                brightness: 0.,
                contrast: 0.,
                sharpen: p::Sharpen::Off,
                media: p::Media::Matte,
                sixteen_bit: false,
            },
        },
        photos: 0,
        pages: 1,
        first: None,
        active: None,
        page_size: Some([8.5, 11.]),
        printable: Some(p::Rect::new(0.2, 0.2, 8.1, 10.6)),
        paper_choice: "letter".into(),
        papers: vec!["letter"],
        grid: vec![],
        overlaps: false,
        page_options: true,
        mark_ink: [0; 3],
        page_info: "300 ppi".into(),
        limits: p::Limits {
            max_grid: 20,
            min_page: 1.,
            max_page: 100.,
            min_cell: 0.1,
            max_margin: 10.,
            crop_mark: 0.2,
            crop_gap: 0.1,
            page_text_pt: 9.,
        },
    }
}
struct Print {
    model: p::View,
    state: view::State,
    actions: Vec<p::Operation>,
}
fn print() -> Harness<'static, Print> {
    let mut state = view::State::default();
    state.selected = Some(1);
    Harness::builder().with_context_setup(setup).with_size(vec2(1400., 1000.)).build_ui_state(
        |ui, s: &mut Print| {
            let templates = p::Templates { library: s.model.key.library, folders: vec![None], rows: vec![vec![]] };
            let info =
                view::Info { templates: &templates, can_import: false, can_export: false, can_profile: false, floating: &[], field_edges: None };
            let _ = registry::take_registries(ui.ctx());
            let shown = view::show(ui, &theme::Tokens::get(ui.ctx()), &mut s.state, &s.model, &info, &Labels::default());
            for picture in &shown.pictures {
                let _ = picture.resolve(None, None);
            }
            for overlay in &shown.overlays {
                overlay.resolve(&vec![None; shown.pictures.len()]);
            }
            s.actions.extend(shown.actions);
        },
        Print { model: page(), state, actions: vec![] },
    )
}
#[test]
fn a_cell_draft_does_not_apply_to_another_cell_or_replaced_document() {
    let mut h = print();
    h.run_steps(3);
    h.get_by_label("printCellW").focus();
    h.run_steps(2);
    h.event(egui::Event::Text("7".into()));
    h.run_steps(2);
    h.state_mut().state.selected = Some(2);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.iter().all(|a| !matches!(a, p::Operation::Resize { id: 2, .. })));
    h.get_by_label("printCellW").focus();
    h.run_steps(2);
    h.event(egui::Event::Text("9".into()));
    h.run_steps(2);
    h.state_mut().model.key.document += 1;
    h.run_steps(2);
    let before = h.state().actions.len();
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().actions.len(), before, "an old numeric draft cannot become an operation in a replacement document");
    h.get_by_label("Delete").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().actions.iter().filter(|a| matches!(a, p::Operation::Delete(2))).count(), 1);
}
#[test]
fn a_print_measurement_does_not_change_page_selection_or_publish_controls() {
    let mut h = print();
    h.run_steps(2);
    let ctx = h.ctx.clone();
    // The complete view owns the isolation, not the host mounting it.
    let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1400., 1000.))), ..Default::default() };
    let mut state = view::State::default();
    state.page = 9;
    state.selected = Some(88);
    let model = page();
    let templates = p::Templates { library: 42, folders: vec![None], rows: vec![vec![]] };
    let mut output = ctx.run_ui(raw, |ui| {
        let _ = registry::take_registries(&ctx);
        let info = view::Info { templates: &templates, can_import: false, can_export: false, can_profile: false, floating: &[], field_edges: None };
        craft::ui::runtime::measure::run(&ctx, || {
            let out = view::show(ui, &theme::Tokens::get(&ctx), &mut state, &model, &info, &Labels::default());
            assert!(out.actions.is_empty());
        });
        assert!(registry::take_registries(&ctx).0.is_empty());
    });
    output.textures_delta.clear();
    assert_eq!(state.page, 9);
    assert_eq!(state.selected, Some(88));
    assert!(state.key.is_none());
}
#[test]
fn track_and_location_menus_emit_one_typed_request_from_keyboard() {
    #[derive(Default)]
    struct State {
        track: Vec<m::TrackAction>,
        location: Vec<m::LocationRequest>,
        ui: m::LocationState,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(600., 600.)).build_ui_state(
        |ui, s: &mut State| {
            let model = m::TrackMenu {
                key: m::TrackKey { library: 42, generation: 3 },
                loaded: true,
                name: "Synthetic".into(),
                count: 1,
                targets: 2,
                can_tag: true,
                ..Default::default()
            };
            s.track.extend(tracks::button(ui, &model, true, &Labels::default()));
            let model = m::Locations {
                library: 42,
                revision: 3,
                rows: vec![m::Location { id: 5, name: "Synthetic".into(), private: false, count: 2, selected: false, folder: None, radius: 0.0 }],
                ..Default::default()
            };
            s.location.extend(locations::list(ui, &mut s.ui, &model, &Labels::default(), Default::default()));
        },
        State::default(),
    );
    h.get_by_label("Tracklog").click();
    h.run_steps(2);
    h.get_by_label("Auto-Tag 2 Selected Photos").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().track, vec![m::TrackAction::AutoTag]);
    h.get_by_label("Synthetic").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().location.len(), 1);
    assert_eq!(h.state().location[0].action, m::LocationAction::GoTo);
    assert_eq!(h.state().location[0].library, 42);
}

/// Screen readers tell the folder/location rows and their checkboxes apart by the row they select.
#[test]
fn saved_location_tree_names_rows_and_checkboxes() {
    #[derive(Default)]
    struct State {
        ui: m::LocationState,
    }
    let model = m::Locations {
        library: 42,
        revision: 3,
        rows: vec![m::Location { id: 2, name: "Home".into(), private: false, count: 1, selected: false, folder: Some(1), radius: 100.0 }],
        folders: vec![m::LocationFolder { id: 1, name: "Trips".into(), parent: None, open: true, count: 1, all_selected: false }],
        ..Default::default()
    };
    let h = Harness::builder().with_context_setup(setup).with_size(vec2(600., 600.)).build_ui_state(
        move |ui, s: &mut State| {
            let _ = locations::list(ui, &mut s.ui, &model, &Labels::default(), Default::default());
        },
        State::default(),
    );
    let _ = h.get_by_label("Trips (folder)");
    let _ = h.get_by_label("Select the photos in “Trips”");
    let _ = h.get_by_label("Select the photos in “Home”");
}
