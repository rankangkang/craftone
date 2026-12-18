//! Headless coverage for the migrated sidebar list, section shell, By Date and Keywords surfaces.
use std::sync::Arc;

use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Ui, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::sidebar::{
    DateGroup, DateSnapshot, KeywordEvent, KeywordMenuAction, KeywordNode, KeywordSnapshot, PlacedSection, SectionMenuEntry, SideEvent, SideRow,
    SideSpec, section_drop_before,
};
use lightcraft_workspace_ui::{
    labels::Labels,
    registry::{self, WidgetHit},
    sidebar::{
        dates::date_tree,
        keywords::keyword_tree,
        rows::side_list,
        sections::{PinnedOutcome, SECTION_HEADER, SectionHeaderSpec, SectionMenu, pinned_header, section_header},
    },
};

use super::import_forms::setup;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pass {
    #[default]
    Real,
    Sizing,
    Measure,
}

#[derive(Default)]
struct Capture {
    pass: Pass,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
}

impl Capture {
    fn has(&self, id: &str) -> bool {
        self.rects.iter().any(|(name, _)| name == id)
    }

    fn rect(&self, id: &str) -> Rect {
        self.rects
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("missing rect {id}; have {:?}", self.rects.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
    }
}

fn draw_capture(state: &mut Capture, ui: &mut Ui, mut draw: impl FnMut(&mut Ui)) {
    let _ = registry::take_registries(ui.ctx());
    let ctx = ui.ctx().clone();
    match state.pass {
        Pass::Real => draw(ui),
        Pass::Sizing => {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
            draw(&mut child);
        }
        Pass::Measure => craft::ui::runtime::measure::run(&ctx, || draw(ui)),
    }
    (state.rects, state.hits) = registry::take_registries(ui.ctx());
}

fn click_with<S: 'static>(h: &mut Harness<'static, S>, at: Pos2, button: PointerButton, modifiers: Modifiers) {
    h.event(Event::ModifiersChanged(modifiers));
    h.event(Event::PointerMoved(at));
    h.run_steps(1);
    h.event(Event::PointerButton { pos: at, button, pressed: true, modifiers });
    h.run_steps(1);
    h.event(Event::PointerButton { pos: at, button, pressed: false, modifiers });
    h.run_steps(2);
    if modifiers != Modifiers::NONE {
        h.event(Event::ModifiersChanged(Modifiers::NONE));
        h.run_steps(1);
    }
}

fn click_at<S: 'static>(h: &mut Harness<'static, S>, at: Pos2) {
    click_with(h, at, PointerButton::Primary, Modifiers::NONE);
}

fn right_click_at<S: 'static>(h: &mut Harness<'static, S>, at: Pos2) {
    click_with(h, at, PointerButton::Secondary, Modifiers::NONE);
}

#[test]
fn side_list_virtualizes_long_trees_indents_levels_and_emits_disclosure_events() {
    struct State {
        rows: Vec<SideRow>,
        shown: Vec<String>,
        events: Vec<SideEvent>,
        capture: Capture,
    }

    let mut rows = vec![
        SideRow::new("root", "folder", "Item").group(true, "rootToggle"),
        SideRow::new("child", "folder", "Item").depth(1).group(true, "childToggle"),
        SideRow::new("grandchild", "folder", "Item").depth(2).group(true, "grandToggle"),
        SideRow::new("leaf", "pin", "Item").depth(3),
        SideRow::new("other", "pin", "Item").depth(3),
    ];
    for i in 0..240 {
        rows.push(SideRow::new(format!("row-{i}"), "pin", format!("Row {i}")).depth(1));
    }
    let total = rows.len();
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(320., 300.)).build_ui_state(
        |ui, state: &mut State| {
            let source = state.rows.clone();
            let mut shown = Vec::new();
            let mut events = Vec::new();
            draw_capture(&mut state.capture, ui, |ui| {
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    let out = side_list(ui, SideSpec::new("virtual", "Sidebar", true), source.clone(), &Labels::default());
                    shown = out.shown.iter().map(|row| row.key.clone()).collect();
                    events = out.events;
                });
            });
            state.shown = shown;
            for event in &events {
                if let SideEvent::Open { key, open } = event {
                    for row in &mut state.rows {
                        if row.key == *key {
                            row.open = *open;
                        }
                    }
                }
            }
            state.events.extend(events);
        },
        State { rows, shown: Vec::new(), events: Vec::new(), capture: Capture::default() },
    );
    h.run_steps(4);
    assert!(h.state().shown.len() < 80 && h.state().shown.len() < total / 2, "only visible rows are built");
    assert!(h.state().capture.has("source:row-239"), "rows outside the view remain addressable");
    assert!(h.state().capture.has("label:root") && h.state().capture.has("label:leaf"));
    let (root, child, leaf) =
        (h.state().capture.rect("rootToggle").left(), h.state().capture.rect("childToggle").left(), h.state().capture.rect("grandToggle").left());
    assert!(child > root && leaf > child, "each tree level steps right: {root}, {child}, {leaf}");

    let toggle = h.state().capture.rect("rootToggle").center();
    click_at(&mut h, toggle);
    assert!(h.state().events.iter().any(|event| matches!(event, SideEvent::Open { key, open: false } if key == "root")));
    assert!(!h.state().rows.iter().find(|row| row.key == "root").unwrap().open);

    let toggle = h.state().capture.rect("rootToggle").center();
    click_at(&mut h, toggle);
    assert!(h.state().events.iter().any(|event| matches!(event, SideEvent::Open { key, open: true } if key == "root")));
    assert!(h.state().rows.iter().find(|row| row.key == "root").unwrap().open);
}

fn section_title(id: &str) -> &'static str {
    match id {
        "albums" => "Albums",
        "byDate" => "By Date",
        "keywords" => "Keywords",
        _ => "Section",
    }
}

#[test]
fn a_section_header_folds_and_reports_its_row_count() {
    struct State {
        open: bool,
        toggles: usize,
        capture: Capture,
    }

    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(360., 220.)).build_ui_state(
        |ui, state: &mut State| {
            let open = state.open;
            let mut toggled = false;
            let mut next = open;
            draw_capture(&mut state.capture, ui, |ui| {
                let entries =
                    [SectionMenuEntry { id: "albums", title: "Albums", hidden: false, available: true, can_move_up: false, can_move_down: true }];
                let menu = SectionMenu { entries: &entries, reset_enabled: false };
                let spec = SectionHeaderSpec { id: "albums", title: "Albums", rows: 3, open, has_button: false, show_counts: true };
                let out = section_header(ui, spec, menu, &Labels::default(), |_, _, _| {});
                if out.toggled {
                    toggled = true;
                    next = out.open;
                }
            });
            if toggled {
                state.open = next;
                state.toggles += 1;
            }
        },
        State { open: true, toggles: 0, capture: Capture::default() },
    );
    h.run_steps(3);
    assert!(h.state().capture.has("sidebarSection:albums"));
    assert!(!h.state().capture.has("sidebarSectionCount:albums"), "an open section does not show a folded count");

    let toggle = h.state().capture.rect("sidebarSectionChevron:albums").center();
    click_at(&mut h, toggle);
    assert!(!h.state().open && h.state().toggles == 1);
    assert!(h.state().capture.has("sidebarSectionCount:albums"), "a folded section says how many rows it holds");
    h.run_steps(2);
    assert!(!h.state().open && h.state().toggles == 1, "a held click does not fold twice");

    let toggle = h.state().capture.rect("sidebarSectionChevron:albums").center();
    click_at(&mut h, toggle);
    assert!(h.state().open && h.state().toggles == 2);
    assert!(!h.state().capture.has("sidebarSectionCount:albums"));
}

#[test]
fn pinned_headers_follow_open_sections_and_drops_use_section_midpoints() {
    struct State {
        placed: Vec<PlacedSection<&'static str>>,
        view_top: f32,
        capture: Capture,
        outcome: PinnedOutcome,
        toggled: Vec<String>,
    }

    let placed = vec![
        PlacedSection { section: "albums", top: 20.0, bottom: 180.0, open: true, rows: 3 },
        PlacedSection { section: "byDate", top: 190.0, bottom: 240.0, open: true, rows: 6 },
        PlacedSection { section: "keywords", top: 250.0, bottom: 320.0, open: true, rows: 2 },
    ];
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(360., 340.)).build_ui_state(
        |ui, state: &mut State| {
            let placed = state.placed.clone();
            let view_top = state.view_top;
            let mut outcome = PinnedOutcome::default();
            draw_capture(&mut state.capture, ui, |ui| {
                let specs = placed
                    .iter()
                    .map(|p| SectionHeaderSpec {
                        id: p.section,
                        title: section_title(p.section),
                        rows: p.rows,
                        open: p.open,
                        has_button: false,
                        show_counts: true,
                    })
                    .collect::<Vec<_>>();
                let entries = placed
                    .iter()
                    .map(|p| SectionMenuEntry {
                        id: p.section,
                        title: section_title(p.section),
                        hidden: false,
                        available: true,
                        can_move_up: false,
                        can_move_down: false,
                    })
                    .collect::<Vec<_>>();
                let menu = SectionMenu { entries: &entries, reset_enabled: false };
                outcome = pinned_header(ui, &placed, &specs, view_top, menu, &Labels::default(), |_, _, _, _| {});
            });
            if let Some(section) = &outcome.toggled {
                state.toggled.push(section.clone());
            }
            state.outcome = outcome;
        },
        State { placed: placed.clone(), view_top: 100.0, capture: Capture::default(), outcome: PinnedOutcome::default(), toggled: Vec::new() },
    );
    h.run_steps(3);
    assert!(h.state().capture.has("sidebarSectionPinned:albums"));
    assert!(!h.state().capture.has("sidebarSectionPinned:byDate"));
    let header = h.state().capture.rect("sidebarSectionPinned:albums");
    assert!((header.height() - SECTION_HEADER).abs() < 0.5 && header.top() >= 100.0 && header.bottom() <= 180.0);

    let toggle = h.state().capture.rect("sidebarSectionPinnedChevron:albums").center();
    click_at(&mut h, toggle);
    assert_eq!(h.state().toggled.as_slice(), ["albums"]);

    h.state_mut().view_top = 200.0;
    h.run_steps(2);
    assert!(h.state().capture.has("sidebarSectionPinned:byDate") && !h.state().capture.has("sidebarSectionPinned:albums"));

    h.state_mut().view_top = 175.0;
    h.run_steps(2);
    let pushed = h.state().capture.rect("sidebarSectionPinned:albums");
    assert!(pushed.top() < 175.0 && pushed.bottom() <= 180.0, "the next section pushes the pinned header out");

    h.state_mut().view_top = 200.0;
    h.state_mut().placed[1].open = false;
    h.run_steps(2);
    assert!(h.state().outcome.header.is_none());
    assert!(h.state().capture.rects.iter().all(|(id, _)| !id.starts_with("sidebarSectionPinned")));

    let placed = &h.state().placed;
    assert_eq!(section_drop_before(placed, 99.0), Some("albums"));
    assert_eq!(section_drop_before(placed, 100.0), Some("byDate"));
    assert_eq!(section_drop_before(placed, 214.9), Some("byDate"));
    assert_eq!(section_drop_before(placed, 215.0), Some("keywords"));
    assert_eq!(section_drop_before(placed, 320.0), None);
    assert_eq!(section_drop_before(placed, f32::NAN), None);
    let empty: [PlacedSection<&'static str>; 0] = [];
    assert_eq!(section_drop_before(&empty, 10.0), None);
}

fn date_snapshot() -> DateSnapshot {
    DateSnapshot {
        library: 7,
        groups: vec![
            DateGroup {
                year: "2026".into(),
                count: 3,
                months: vec![("2026-04".into(), 1), ("2026-03".into(), 2)],
                days: vec![("2026-03-15".into(), 1), ("2026-03-14".into(), 1), ("2026-04-02".into(), 1)],
            },
            DateGroup { year: "2025".into(), count: 1, months: vec![("2025-03".into(), 1)], days: vec![("2025-03-14".into(), 1)] },
        ]
        .into(),
        selected: Some("2026-03".into()),
    }
}

#[test]
fn by_date_collection_opens_activates_and_stays_pure_while_measuring() {
    struct State {
        snapshot: DateSnapshot,
        capture: Capture,
        activations: Vec<String>,
    }

    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(360., 320.)).build_ui_state(
        |ui, state: &mut State| {
            let snapshot = state.snapshot.clone();
            let mut activate = None;
            draw_capture(&mut state.capture, ui, |ui| {
                activate = date_tree(ui, &snapshot, true, &Labels::default(), |key| format!("Date {key}")).activate;
            });
            if let Some(key) = activate {
                state.activations.push(key);
            }
        },
        State { snapshot: date_snapshot(), capture: Capture::default(), activations: Vec::new() },
    );
    h.run_steps(3);
    assert!(h.state().capture.has("source:date:2026") && h.state().capture.has("source:date:2025"));
    assert!(h.state().capture.has("count:date:2026"));
    assert!(!h.state().capture.has("source:date:2026-03"), "a closed year does not show its months");

    let year_toggle = h.state().capture.rect("dateToggle:2026").center();
    click_at(&mut h, year_toggle);
    h.run_steps(6);
    assert!(h.state().capture.has("source:date:2026-03") && h.state().capture.has("source:date:2026-04"));
    assert!(h.state().capture.has("dateToggle:2026-03"));
    assert!(!h.state().capture.has("source:date:2026-03-14"), "a closed month does not show its days");

    let month_toggle = h.state().capture.rect("dateToggle:2026-03").center();
    click_at(&mut h, month_toggle);
    assert!(h.state().capture.has("source:date:2026-03-14") && h.state().capture.has("source:date:2026-03-15"));
    assert!(h.state().capture.has("highlight:date:2026-03"), "the chosen month stays marked");
    let row = h.state().capture.rect("source:date:2026-03");
    let label = h.state().capture.rect("label:date:2026-03");
    let count = h.state().capture.rect("count:date:2026-03");
    assert!(row.contains_rect(label) && row.contains_rect(count));
    assert!(label.right() <= count.left(), "the count stays beside the name in the row");

    let month = h.state().capture.rect("source:date:2026-03").center();
    click_at(&mut h, month);
    assert_eq!(h.state().activations, ["2026-03"]);

    h.state_mut().activations.clear();
    h.state_mut().capture.pass = Pass::Sizing;
    h.run_steps(2);
    assert!(h.state().activations.is_empty());
    assert!(h.state().capture.rects.is_empty(), "a sizing pass publishes no sidebar controls");
    h.state_mut().capture.pass = Pass::Measure;
    h.run_steps(2);
    assert!(h.state().activations.is_empty());
    assert!(h.state().capture.rects.is_empty(), "a measure pass publishes no sidebar controls");
    h.state_mut().capture.pass = Pass::Real;
    h.run_steps(2);
    assert!(h.state().capture.has("source:date:2026-03"), "the live tree returns after measuring");
}

fn keyword_snapshot() -> KeywordSnapshot {
    let nodes: Arc<[KeywordNode]> = vec![
        KeywordNode {
            name: "Places".into(),
            path: "Places".into(),
            count: 3,
            children: vec![KeywordNode {
                name: "Harbour".into(),
                path: "Places|Harbour".into(),
                count: 2,
                children: vec![KeywordNode {
                    name: "Night".into(),
                    path: "Places|Harbour|Night".into(),
                    count: 1,
                    children: vec![KeywordNode { name: "Late".into(), path: "Places|Harbour|Night|Late".into(), count: 1, children: Vec::new() }],
                }],
            }],
        },
        KeywordNode { name: "Keep".into(), path: "Keep".into(), count: 1, children: Vec::new() },
    ]
    .into();
    KeywordSnapshot { library: 7, nodes, selected: Some("places|harbour".into()) }
}

#[test]
fn keywords_tree_alt_folds_recursively_indents_and_emits_context_menu_choices() {
    struct State {
        snapshot: KeywordSnapshot,
        capture: Capture,
        events: Vec<KeywordEvent>,
    }

    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(360., 360.)).build_ui_state(
        |ui, state: &mut State| {
            let snapshot = state.snapshot.clone();
            let mut events = Vec::new();
            draw_capture(&mut state.capture, ui, |ui| {
                events = keyword_tree(ui, &snapshot, true, true, &Labels::default()).events;
            });
            state.events.extend(events);
        },
        State { snapshot: keyword_snapshot(), capture: Capture::default(), events: Vec::new() },
    );
    h.run_steps(3);
    assert!(h.state().capture.has("source:keyword:Places") && h.state().capture.has("keywordToggle:Places"));
    assert!(h.state().capture.has("count:keyword:Places"));
    assert!(!h.state().capture.has("source:keyword:Places|Harbour"));

    let alt = Modifiers { alt: true, ..Default::default() };
    let toggle = h.state().capture.rect("keywordToggle:Places").center();
    click_with(&mut h, toggle, PointerButton::Primary, alt);
    assert!(h.state().capture.has("source:keyword:Places|Harbour"));
    assert!(h.state().capture.has("source:keyword:Places|Harbour|Night"));
    assert!(h.state().capture.has("source:keyword:Places|Harbour|Night|Late"));
    assert!(h.state().capture.has("highlight:keyword:Places|Harbour"), "selection matches keyword case-insensitively");
    let places = h.state().capture.rect("keywordToggle:Places").left();
    let harbour = h.state().capture.rect("keywordToggle:Places|Harbour").left();
    let night = h.state().capture.rect("keywordToggle:Places|Harbour|Night").left();
    assert!(harbour > places && night > harbour, "keyword levels step in: {places}, {harbour}, {night}");

    let toggle = h.state().capture.rect("keywordToggle:Places").center();
    click_with(&mut h, toggle, PointerButton::Primary, alt);
    assert!(!h.state().capture.has("source:keyword:Places|Harbour"));

    let toggle = h.state().capture.rect("keywordToggle:Places").center();
    click_at(&mut h, toggle);
    h.run_steps(4);
    assert!(h.state().capture.has("source:keyword:Places|Harbour"), "reopening the root lists its child");
    assert!(!h.state().capture.has("source:keyword:Places|Harbour|Night"), "the Alt-folded child stays folded");

    let toggle = h.state().capture.rect("keywordToggle:Places|Harbour").center();
    click_at(&mut h, toggle);
    assert!(h.state().capture.has("source:keyword:Places|Harbour|Night"));
    assert!(!h.state().capture.has("source:keyword:Places|Harbour|Night|Late"));

    h.state_mut().events.clear();
    let row = h.state().capture.rect("source:keyword:Places|Harbour").center();
    right_click_at(&mut h, row);
    h.get_by_label("Add to Selected Photos").click();
    h.run_steps(2);
    assert!(h.state().events.contains(&KeywordEvent::Menu(KeywordMenuAction::AddToSelected("Places|Harbour".into()))));

    h.state_mut().events.clear();
    let row = h.state().capture.rect("source:keyword:Places|Harbour").center();
    right_click_at(&mut h, row);
    h.get_by_label("Rename Keyword…").click();
    h.run_steps(2);
    assert!(h.state().events.contains(&KeywordEvent::Menu(KeywordMenuAction::Rename("Places|Harbour".into()))));
}
