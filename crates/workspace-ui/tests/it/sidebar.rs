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

fn album_entry(id: u64, parent: Option<u64>, name: &str, folder: bool, children: Vec<u64>) -> lightcraft_workspace_api::sidebar::AlbumEntry {
    lightcraft_workspace_api::sidebar::AlbumEntry {
        id,
        parent,
        name: name.into(),
        folder,
        smart: false,
        quick: false,
        count: None,
        photos: Vec::new().into(),
        children,
        target: false,
        problems: false,
        tip: None,
        exportable: false,
        ordered: false,
    }
}

fn album_sidebar_snapshot() -> lightcraft_workspace_api::sidebar::AlbumSnapshot {
    use lightcraft_workspace_api::sidebar::AlbumSnapshot;
    let mut alps = album_entry(2, Some(1), "Alps", false, Vec::new());
    alps.count = Some(3);
    alps.photos = vec![10, 11, 12].into();
    alps.target = true;
    alps.exportable = true;
    let mut picks = album_entry(4, Some(1), "Picks", false, Vec::new());
    picks.smart = true;
    picks.count = Some(2);
    picks.problems = true;
    picks.tip = Some("Smart album: Flag is Pick\n\nNeeds fixing:\nrule 1".into());
    picks.exportable = true;
    let mut beach = album_entry(3, None, "Beach", false, Vec::new());
    beach.count = Some(2);
    beach.photos = vec![20, 21].into();
    beach.exportable = true;
    let mut old = album_entry(6, Some(5), "Old", false, Vec::new());
    old.count = Some(1);
    old.exportable = true;
    let mut deep = album_entry(8, Some(7), "Deep", false, Vec::new());
    deep.count = Some(1);
    deep.exportable = true;
    AlbumSnapshot {
        library: 7,
        top: vec![1, 5, 3],
        entries: vec![
            album_entry(1, None, "Trips", true, vec![2, 4, 7]),
            alps,
            beach,
            picks,
            album_entry(5, None, "Archive", true, vec![6]),
            old,
            album_entry(7, Some(1), "Inside", true, vec![8]),
            deep,
        ],
        selected: Some(2),
        target: Some(2),
        open_to: Vec::new(),
        root_ordered: false,
    }
}

#[test]
fn albums_rows_fold_reveal_and_selection_events_stay_pure_while_measuring() {
    use lightcraft_workspace_api::sidebar::SIDEBAR_ALBUMS;
    use lightcraft_workspace_ui::sidebar::albums::{AlbumEvent, album_tree};

    struct State {
        snapshot: lightcraft_workspace_api::sidebar::AlbumSnapshot,
        events: Vec<AlbumEvent>,
        capture: Capture,
    }

    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(340., 320.)).build_ui_state(
        |ui, state: &mut State| {
            let snapshot = state.snapshot.clone();
            let mut events = Vec::new();
            draw_capture(&mut state.capture, ui, |ui| {
                events = album_tree(ui, &snapshot, true, SIDEBAR_ALBUMS, &Labels::default()).events;
            });
            state.events.extend(events);
        },
        State { snapshot: album_sidebar_snapshot(), events: Vec::new(), capture: Capture::default() },
    );
    h.run_steps(3);
    assert!(h.state().capture.has("source:folder:1") && h.state().capture.has("source:album:2"));
    assert!(h.state().capture.has("source:album:4") && h.state().capture.has("source:album:3"));
    assert!(h.state().capture.has("albumProblem:4") && !h.state().capture.has("albumProblem:2"));
    assert!(h.state().capture.has("count:album:2") && h.state().capture.has("count:album:3"));
    assert!(!h.state().capture.has("count:folder:1"), "album folders show no photo count");
    assert!(h.state().capture.has("highlight:album:2"), "the selected album is marked");
    h.get_by_label("Alps +");
    let child_left = h.state().capture.rect("albumToggle:7").left();
    let parent_left = h.state().capture.rect("albumToggle:1").left();
    assert!(child_left > parent_left, "nested folders step right");

    let toggle = h.state().capture.rect("albumToggle:1").center();
    click_at(&mut h, toggle);
    assert!(h.state().capture.has("source:folder:1") && !h.state().capture.has("source:album:2"));
    assert!(!h.state().capture.has("source:album:4") && h.state().capture.has("source:album:3"));

    h.state_mut().snapshot.open_to = vec![1];
    h.run_steps(3);
    assert!(h.state().capture.has("source:album:2") && h.state().capture.has("source:album:4"), "reveal opens the folder above");

    h.state_mut().events.clear();
    let row = h.state().capture.rect("source:album:2").center();
    click_at(&mut h, row);
    assert!(h.state().events.iter().any(|event| matches!(event, AlbumEvent::Activate { id: 2 })));

    h.state_mut().snapshot.open_to.clear();
    let row = h.state().capture.rect("source:folder:1").center();
    click_at(&mut h, row);
    assert!(!h.state().capture.has("source:album:2"), "clicking a folder row folds it");

    h.state_mut().events.clear();
    h.state_mut().capture.pass = Pass::Sizing;
    h.run_steps(2);
    assert!(h.state().capture.rects.is_empty() && h.state().events.is_empty(), "a sizing pass publishes no controls or events");
    h.state_mut().capture.pass = Pass::Measure;
    h.run_steps(2);
    assert!(h.state().capture.rects.is_empty() && h.state().events.is_empty(), "a measure pass publishes no controls or events");
    h.state_mut().capture.pass = Pass::Real;
    h.run_steps(2);
    assert!(h.state().capture.has("source:folder:1"), "the live tree returns after measuring");
}

#[test]
fn album_photo_drop_feedback_and_context_menus_keep_the_host_contract() {
    use lightcraft_workspace_api::sidebar::{AlbumDevice, AlbumMenuAction, AlbumPhotoDrag, SIDEBAR_ALBUMS};
    use lightcraft_workspace_ui::sidebar::{
        albums::{AlbumEvent, AlbumMenuInput, AlbumPhotoFeedback, added_message, album_context_menu, album_tree, photo_feedback},
        rows::{MenuAt, host_menu},
    };

    let snapshot = album_sidebar_snapshot();
    let labels = Labels::default();
    let folder = snapshot.entry(1).unwrap();
    let smart = snapshot.entry(4).unwrap();
    let album = snapshot.entry(2).unwrap();
    let drag = AlbumPhotoDrag { ids: vec![10, 20], library_count: 2, local_only: false };
    assert!(matches!(photo_feedback(folder, &drag, &labels), AlbumPhotoFeedback::Refuse { .. }), "a folder takes no photos");
    assert!(matches!(photo_feedback(smart, &drag, &labels), AlbumPhotoFeedback::Refuse { .. }), "a smart album chooses its own");
    assert_eq!(photo_feedback(album, &drag, &labels), AlbumPhotoFeedback::Add { hint: "Add 1 photo to “Alps”".into(), fresh: 1, already: 1 });
    let mixed = AlbumPhotoDrag { ids: vec![10, 11, 99], library_count: 2, local_only: false };
    match photo_feedback(album, &mixed, &labels) {
        AlbumPhotoFeedback::Nothing { hint, why: Some(why), skipped } => {
            assert!(hint.contains("Add to My Photos first"));
            assert!(why.contains("1 Local photo skipped"));
            assert_eq!(skipped, 1);
        }
        other => panic!("expected a skipped Local photo, got {other:?}"),
    }
    let already = AlbumPhotoDrag { ids: vec![10], library_count: 1, local_only: false };
    assert_eq!(photo_feedback(album, &already, &labels), AlbumPhotoFeedback::Nothing { hint: "Already in “Alps”".into(), why: None, skipped: 0 });
    let local_only = AlbumPhotoDrag { ids: vec![99], library_count: 0, local_only: true };
    assert!(matches!(photo_feedback(album, &local_only, &labels), AlbumPhotoFeedback::Refuse { .. }));
    let added = added_message("Alps", 2, 1, 1, &labels);
    assert!(added.contains("Added 2 photos to “Alps”") && added.contains("1 already there") && added.contains("1 Local photo skipped"));

    struct State {
        snapshot: lightcraft_workspace_api::sidebar::AlbumSnapshot,
        local_only_selection: bool,
        events: Vec<AlbumEvent>,
        actions: Vec<AlbumMenuAction>,
        capture: Capture,
    }

    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(340., 340.)).build_ui_state(
        |ui, state: &mut State| {
            let snapshot = state.snapshot.clone();
            let local_only_selection = state.local_only_selection;
            let presets = vec!["Web".to_string()];
            let devices = vec![AlbumDevice { name: "Card".into(), path: "/dev/card".into() }];
            let mut request = None;
            let mut actions = Vec::new();
            let mut events = Vec::new();
            draw_capture(&mut state.capture, ui, |ui| {
                let labels = Labels::default();
                let out = album_tree(ui, &snapshot, true, SIDEBAR_ALBUMS, &labels);
                for event in &out.events {
                    if let AlbumEvent::Menu { key, at, .. } = event {
                        request = Some((key.clone(), MenuAt::Point(egui::pos2(at[0], at[1]))));
                    }
                    events.push(event.clone());
                }
                let header = egui::Rect::from_min_size(ui.min_rect().min, vec2(200., 28.));
                lightcraft_workspace_ui::sidebar::albums::paint_top_level_drop(
                    ui,
                    header,
                    egui::Color32::RED,
                    egui::Color32::GRAY,
                    egui::FontId::proportional(12.),
                    false,
                    "Top Level",
                );
                let input = AlbumMenuInput { export_presets: &presets, devices: &devices, local_only_selection };
                host_menu(ui, SIDEBAR_ALBUMS, "Album", out.side.response.as_ref(), request.take(), |ui, key| {
                    let Some(node) = out.node(key) else { return };
                    if let Some(action) = album_context_menu(ui, &snapshot, node.id, &input, &labels) {
                        actions.push(action);
                    }
                });
            });
            state.events.extend(events);
            state.actions.extend(actions);
        },
        State {
            snapshot: album_sidebar_snapshot(),
            local_only_selection: false,
            events: Vec::new(),
            actions: Vec::new(),
            capture: Capture::default(),
        },
    );
    h.run_steps(3);
    assert!(h.state().capture.has("albumDrop:top"), "the Albums header registers the top-level drop target");

    h.state_mut().actions.clear();
    let beach = h.state().capture.rect("source:album:3").center();
    right_click_at(&mut h, beach);
    h.get_by_label("Add Selected Photos");
    h.get_by_label("Export Album…");
    h.get_by_label("Move to");
    h.get_by_label("Rename…").click();
    h.run_steps(2);
    assert!(h.state().actions.contains(&AlbumMenuAction::Rename { id: 3, name: "Beach".into() }));

    h.state_mut().actions.clear();
    h.state_mut().local_only_selection = true;
    let beach = h.state().capture.rect("source:album:3").center();
    right_click_at(&mut h, beach);
    let before = h.state().actions.len();
    h.get_by_label("Add Selected Photos").click();
    h.run_steps(2);
    assert_eq!(h.state().actions.len(), before, "a Local-only selection cannot add to an album");
    h.get_by_label("Delete").click();
    h.run_steps(2);
    assert!(h.state().actions.contains(&AlbumMenuAction::Delete { id: 3 }));

    h.state_mut().actions.clear();
    let folder = h.state().capture.rect("source:folder:1").center();
    right_click_at(&mut h, folder);
    h.get_by_label("New");
    h.get_by_label("Move to");
    assert!(h.query_by_label("Export Album…").is_none(), "an album folder has nothing to export");
    h.get_by_label("Rename…").click();
    h.run_steps(2);
    assert!(h.state().actions.contains(&AlbumMenuAction::Rename { id: 1, name: "Trips".into() }));

    h.state_mut().actions.clear();
    let smart = h.state().capture.rect("source:album:4").center();
    right_click_at(&mut h, smart);
    h.get_by_label("Edit Smart Album…").click();
    h.run_steps(2);
    assert!(h.state().actions.contains(&AlbumMenuAction::EditSmart { id: 4 }));
}

#[test]
fn album_and_folder_hover_timers_open_a_closed_folder_and_forget_resets_them() {
    use lightcraft_workspace_api::sidebar::FolderNode;
    use lightcraft_workspace_ui::sidebar::{
        albums::{forget_hover, hover_open},
        folders::spring_open,
        rows::tree_open,
    };

    let node = FolderNode {
        name: "trip".into(),
        path: "/pics/trip".into(),
        key: "/pics/trip".into(),
        path_label: "pics/trip".into(),
        count: 1,
        own: 0,
        volume: false,
        selectable: true,
        label: None,
        children: vec![FolderNode {
            name: "day1".into(),
            path: "/pics/trip/day1".into(),
            key: "/pics/trip/day1".into(),
            path_label: "trip/day1".into(),
            count: 1,
            own: 1,
            volume: false,
            selectable: true,
            label: None,
            children: Vec::new(),
        }],
    };
    let ctx = egui::Context::default();
    let raw =
        |time: f64| egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 200.))), time: Some(time), ..Default::default() };
    let open_id = egui::Id::unique("test-folder-spring");
    let mut opened = false;
    for (time, expected) in [(0.0, false), (0.2, false), (0.8, true)] {
        let mut open = false;
        ctx.run_ui(raw(time), |ui| {
            open = tree_open(ui, open_id, false, None);
            spring_open(ui, &node, open_id, &mut open);
        })
        .textures_delta
        .clear();
        assert_eq!(open, expected, "spring open at {time}");
        opened |= open;
    }
    assert!(opened);
    let mut still_open = false;
    ctx.run_ui(raw(0.9), |ui| still_open = tree_open(ui, open_id, false, None)).textures_delta.clear();
    assert!(still_open, "the opened folder stays open");

    let mut hovered = false;
    for (time, inside, expected) in [(1.0, true, false), (1.3, true, false), (1.7, true, true), (1.8, false, false), (1.9, true, false)] {
        ctx.run_ui(raw(time), |ui| hovered = hover_open(ui, "albums", 9, inside)).textures_delta.clear();
        assert_eq!(hovered, expected, "hover open at {time} inside={inside}");
    }
    forget_hover(&ctx, &[9]);
    ctx.run_ui(raw(2.0), |ui| hovered = hover_open(ui, "albums", 9, true)).textures_delta.clear();
    assert!(!hovered, "forgetting the hover timer starts it over");
    ctx.run_ui(raw(2.7), |ui| hovered = hover_open(ui, "albums", 9, true)).textures_delta.clear();
    assert!(hovered, "the folder opens after resting on it again");
}

fn folder_node(
    name: &str,
    path: &str,
    own: usize,
    volume: bool,
    selectable: bool,
    label: Option<lightcraft_workspace_api::Label>,
    children: Vec<lightcraft_workspace_api::sidebar::FolderNode>,
) -> lightcraft_workspace_api::sidebar::FolderNode {
    use lightcraft_workspace_api::sidebar::{FolderNode, folder_key, path_label};
    FolderNode {
        name: name.into(),
        path: path.into(),
        key: folder_key(path),
        path_label: path_label(path),
        count: own + children.iter().map(|child| child.count).sum::<usize>(),
        own,
        volume,
        selectable,
        label,
        children,
    }
}

fn folder_sidebar_snapshot() -> lightcraft_workspace_api::sidebar::FolderSnapshot {
    use lightcraft_workspace_api::Label;
    use lightcraft_workspace_api::sidebar::{FolderSnapshot, folder_selection};
    let day1 = folder_node("day1", "/pics/trip/day1", 1, false, true, None, Vec::new());
    let trip = folder_node("trip", "/pics/trip", 1, false, true, Some(Label::Red), vec![day1]);
    let home = folder_node("home", "/pics/home", 1, false, true, None, Vec::new());
    let pics = folder_node("pics", "/pics", 1, false, true, None, vec![home, trip]);
    let root = folder_node("/", "/", 0, true, false, None, vec![pics]);
    let usb = folder_node("USB", "/Volumes/USB", 1, true, true, Some(Label::Blue), Vec::new());
    let nodes: Arc<[lightcraft_workspace_api::sidebar::FolderNode]> = vec![root, usb].into();
    let selection = folder_selection(&nodes, Some("/pics/trip"), Some("/pics/trip"));
    FolderSnapshot { library: 7, nodes, selection }
}

#[test]
fn folders_rows_reveal_drop_feedback_and_menus_stay_pure_while_measuring() {
    use lightcraft_workspace_api::sidebar::FolderMenuAction;
    use lightcraft_workspace_ui::sidebar::folders::{FolderEvent, FolderMenuInput, LabelStyle, folder_drop_feedback, folder_menu, folder_tree};
    use lightcraft_workspace_ui::sidebar::rows::{MenuAt, host_menu};

    let snapshot = folder_sidebar_snapshot();
    let labels = Labels::default();
    let trip = snapshot.node("/pics/trip").unwrap();
    let drag = lightcraft_workspace_api::sidebar::FolderPhotoDrag {
        ids: vec![1, 2],
        photos: vec![
            lightcraft_workspace_api::sidebar::DragPhoto {
                local: false,
                is_file: true,
                path: Some("/pics/trip/a.jpg".into()),
                parent_key: Some("/pics/trip".into()),
            },
            lightcraft_workspace_api::sidebar::DragPhoto {
                local: false,
                is_file: true,
                path: Some("/pics/trip/day1/b.jpg".into()),
                parent_key: Some("/pics/trip/day1".into()),
            },
        ],
    };
    let feedback = folder_drop_feedback(trip, &drag, "trip", &labels);
    assert!(feedback.can_move() && feedback.hint == "Move 1 file to “trip”");
    let here = lightcraft_workspace_api::sidebar::FolderPhotoDrag { ids: vec![1], photos: vec![drag.photos[0].clone()] };
    let feedback = folder_drop_feedback(trip, &here, "trip", &labels);
    assert!(!feedback.can_move() && feedback.hint == "Already in “trip”");
    let local = lightcraft_workspace_api::sidebar::FolderPhotoDrag {
        ids: vec![3],
        photos: vec![lightcraft_workspace_api::sidebar::DragPhoto {
            local: true,
            is_file: true,
            path: Some("/pics/trip/local.jpg".into()),
            parent_key: Some("/pics/trip".into()),
        }],
    };
    let feedback = folder_drop_feedback(trip, &local, "trip", &labels);
    assert!(!feedback.can_move() && feedback.why.unwrap().contains("Local photos"));
    let root = snapshot.node("/").unwrap();
    let feedback = folder_drop_feedback(root, &drag, "/", &labels);
    assert!(!feedback.can_move() && feedback.why.unwrap().contains("more than one disk"));

    struct State {
        snapshot: lightcraft_workspace_api::sidebar::FolderSnapshot,
        events: Vec<FolderEvent>,
        actions: Vec<FolderMenuAction>,
        capture: Capture,
    }

    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(360., 360.)).build_ui_state(
        |ui, state: &mut State| {
            let snapshot = state.snapshot.clone();
            let style = LabelStyle::default();
            let mut events = Vec::new();
            let mut actions = Vec::new();
            let mut request = None;
            draw_capture(&mut state.capture, ui, |ui| {
                let labels = Labels::default();
                let out = folder_tree(ui, &snapshot, true, &labels, &style);
                for event in &out.events {
                    match event {
                        FolderEvent::Menu { key, path, at } => {
                            request = Some((key.clone(), MenuAt::Point(egui::pos2(at[0], at[1]))));
                            events.push(FolderEvent::Menu { key: key.clone(), path: path.clone(), at: *at });
                        }
                        other => events.push(other.clone()),
                    }
                }
                let input = FolderMenuInput {
                    has_selection: true,
                    pick_available: true,
                    can_move_folder: true,
                    reveal_label: Some("Show in Finder"),
                    style: &style,
                };
                host_menu(ui, "folders", "Folder", out.side.response.as_ref(), request.take(), |ui, key| {
                    let Some(row) = out.row(key) else { return };
                    let Some(node) = snapshot.node(&row.path) else { return };
                    if let Some(action) = folder_menu(ui, node, &input, &labels) {
                        actions.push(action);
                    }
                });
            });
            state.events.extend(events);
            state.actions.extend(actions);
        },
        State { snapshot: folder_sidebar_snapshot(), events: Vec::new(), actions: Vec::new(), capture: Capture::default() },
    );
    h.run_steps(3);
    assert!(h.state().capture.has("source:libfolder:/") && h.state().capture.has("source:libfolder:/pics/trip"));
    assert!(h.state().capture.has("source:libfolder:/Volumes/USB"));
    assert!(h.state().capture.has("highlight:libfolder:/pics/trip"), "the chosen folder is marked");
    assert!(h.state().capture.has("labelMark:libfolder:/pics/trip"), "a labelled folder paints its dot");
    assert!(!h.state().capture.has("source:libfolder:/pics/trip/day1"), "the folder below the chosen one stays closed");
    h.get_by_label("This Computer, 4 photos");
    h.get_by_label("trip, Red, 2 photos");
    h.get_by_label("USB, Blue, 1 photos");

    let toggle = h.state().capture.rect("libraryFolderToggle:/pics/trip").center();
    click_at(&mut h, toggle);
    assert!(h.state().capture.has("source:libfolder:/pics/trip/day1"));

    h.state_mut().events.clear();
    let row = h.state().capture.rect("source:libfolder:/pics/trip").center();
    click_at(&mut h, row);
    assert!(h.state().events.iter().any(|event| matches!(event, FolderEvent::Activate { path } if path == "/pics/trip")));

    h.state_mut().actions.clear();
    let row = h.state().capture.rect("source:libfolder:/pics/trip").center();
    right_click_at(&mut h, row);
    h.get_by_label("Move Selected Photos Here");
    h.get_by_label("Rename Folder…").click();
    h.run_steps(2);
    assert!(h.state().actions.contains(&FolderMenuAction::Rename { path: "/pics/trip".into(), name: "trip".into(), label: "pics/trip".into() }));

    h.state_mut().actions.clear();
    let row = h.state().capture.rect("source:libfolder:/pics/trip").center();
    right_click_at(&mut h, row);
    h.get_by_label("Synchronize Folder…").click();
    h.run_steps(2);
    assert!(h.state().actions.contains(&FolderMenuAction::Synchronize { path: "/pics/trip".into(), name: "pics/trip".into(), disk: false }));

    h.state_mut().actions.clear();
    let row = h.state().capture.rect("source:libfolder:/Volumes/USB").center();
    right_click_at(&mut h, row);
    assert!(h.query_by_label("Rename Folder…").is_none(), "a disk has no rename item");
    h.get_by_label("Remove Disk from Library…").click();
    h.run_steps(2);
    assert!(h.state().actions.contains(&FolderMenuAction::RemoveFromLibrary {
        path: "/Volumes/USB".into(),
        name: "USB".into(),
        count: 1,
        disk: true,
    }));

    h.state_mut().events.clear();
    let root = h.state().capture.rect("source:libfolder:/").center();
    click_at(&mut h, root);
    assert!(!h.state().capture.has("source:libfolder:/pics"), "the root row folds the tree");
    h.state_mut().events.clear();
    h.state_mut().capture.pass = Pass::Sizing;
    h.run_steps(2);
    assert!(h.state().capture.rects.is_empty() && h.state().events.is_empty());
    h.state_mut().capture.pass = Pass::Measure;
    h.run_steps(2);
    assert!(h.state().capture.rects.is_empty() && h.state().events.is_empty());
}

fn local_sidebar_snapshot(hidden_count: usize) -> lightcraft_workspace_api::sidebar::LocalSnapshot {
    use lightcraft_workspace_api::sidebar::{local_places, local_snapshot};
    let builtin = vec![("Pictures".to_string(), "/home/example/Pictures".to_string()), ("Home".to_string(), "/home/example".to_string())];
    let saved = ["/home/example/Trips".to_string()];
    let current = "/home/example/Trips/Day1";
    let places = local_places(builtin, &saved, Some(current), None, &[]);
    let hidden =
        [("Old", "/old"), ("Archive", "/archive")].into_iter().take(hidden_count).map(|(name, path)| (name.to_string(), path.to_string())).collect();
    local_snapshot(7, &places, Some(current), hidden, true, None, "/home/example")
}

#[test]
fn local_rows_active_folder_menus_hidden_places_and_measurement_stay_pure() {
    use lightcraft_workspace_api::sidebar::{LOCAL_RESTORE, LocalMenuAction};
    use lightcraft_workspace_ui::sidebar::{
        local::{LocalEvent, LocalMenuInput, hidden_places_menu, local_context_menu, local_tree},
        rows::{MenuAt, host_menu},
    };

    struct State {
        snapshot: lightcraft_workspace_api::sidebar::LocalSnapshot,
        events: Vec<LocalEvent>,
        actions: Vec<LocalMenuAction>,
        menus: usize,
        capture: Capture,
    }

    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(360., 400.)).build_ui_state(
        |ui, state: &mut State| {
            let snapshot = state.snapshot.clone();
            let mut events = Vec::new();
            let mut actions = Vec::new();
            let mut request = None;
            let mut menus = 0;
            draw_capture(&mut state.capture, ui, |ui| {
                let labels = Labels::default();
                let subfolders = |_ui: &Ui, path: &str| -> Arc<Vec<(String, String)>> {
                    if path == "/home/example/Trips" {
                        Arc::new(vec![("Day1".into(), "/home/example/Trips/Day1".into()), ("Day2".into(), "/home/example/Trips/Day2".into())])
                    } else {
                        Arc::new(Vec::new())
                    }
                };
                let out = local_tree(ui, &snapshot, true, &labels, &subfolders);
                for event in &out.events {
                    match event {
                        LocalEvent::RestoreMenu { key, rect } => {
                            menus += 1;
                            request = Some((key.clone(), MenuAt::Rect(*rect)));
                            events.push(event.clone());
                        }
                        LocalEvent::Menu { key, path, at } => {
                            menus += 1;
                            request = Some((key.clone(), MenuAt::Point(egui::pos2(at[0], at[1]))));
                            events.push(LocalEvent::Menu { key: key.clone(), path: path.clone(), at: *at });
                        }
                        other => events.push(other.clone()),
                    }
                }
                host_menu(ui, "local", "Local", out.side.response.as_ref(), request.take(), |ui, key| {
                    if key == LOCAL_RESTORE {
                        if let Some(action) = hidden_places_menu(ui, &snapshot.hidden, &labels) {
                            actions.push(action);
                        }
                    } else if let Some(row) = out.row(key) {
                        let input = LocalMenuInput {
                            pick_available: true,
                            can_move_folder: true,
                            reveal_label: Some("Show in Finder"),
                            sync: row.sync.clone(),
                        };
                        if let Some(action) = local_context_menu(ui, row, &input, &labels) {
                            actions.push(action);
                        }
                    }
                });
            });
            state.events.extend(events);
            state.actions.extend(actions);
            state.menus += menus;
        },
        State { snapshot: local_sidebar_snapshot(2), events: Vec::new(), actions: Vec::new(), menus: 0, capture: Capture::default() },
    );
    h.run_steps(3);
    assert!(h.state().capture.has("source:local:/home/example/Pictures"));
    assert!(h.state().capture.has("source:local:/home/example/Trips"));
    assert!(h.state().capture.has("source:local:/home/example/Trips/Day1"));
    assert!(h.state().capture.has("source:local:/home/example/Trips/Day2"));
    assert!(h.state().capture.has("source:local:browse") && h.state().capture.has("source:local:restoreHidden"));
    assert!(h.state().capture.has("highlight:local:/home/example/Trips/Day1"), "the browsed folder is highlighted in place");
    let parent = h.state().capture.rect("folderToggle:/home/example/Trips").left();
    let child = h.state().capture.rect("folderToggle:/home/example/Trips/Day1").left();
    assert!(child > parent, "subfolders indent under their place");
    assert!(h.get_all_by_label("Show 2 hidden locations").next().is_some());

    h.state_mut().events.clear();
    let day1 = h.state().capture.rect("source:local:/home/example/Trips/Day1").center();
    click_at(&mut h, day1);
    assert!(h.state().events.iter().any(|event| matches!(event, LocalEvent::Activate { path } if path == "/home/example/Trips/Day1")));

    h.state_mut().events.clear();
    let browse = h.state().capture.rect("source:local:browse").center();
    click_at(&mut h, browse);
    assert!(h.state().events.contains(&LocalEvent::Browse));

    h.state_mut().events.clear();
    h.state_mut().actions.clear();
    let before_menus = h.state().menus;
    let restore = h.state().capture.rect("source:local:restoreHidden").center();
    click_at(&mut h, restore);
    assert!(h.state().menus > before_menus && h.state().events.iter().any(|event| matches!(event, LocalEvent::RestoreMenu { .. })));
    h.get_by_label("Old").click();
    h.run_steps(2);
    assert!(h.state().actions.contains(&LocalMenuAction::RestoreHidden { path: Some("/old".into()) }));

    h.state_mut().actions.clear();
    let trips = h.state().capture.rect("source:local:/home/example/Trips").center();
    right_click_at(&mut h, trips);
    h.get_by_label("Remove from Local");
    h.get_by_label("Rename Folder…");
    h.get_by_label("Remove from Local").click();
    h.run_steps(2);
    assert!(h.state().actions.contains(&LocalMenuAction::RemoveFromLocal { path: "/home/example/Trips".into() }));

    h.state_mut().actions.clear();
    let pictures = h.state().capture.rect("source:local:/home/example/Pictures").center();
    right_click_at(&mut h, pictures);
    assert!(h.query_by_label("Rename Folder…").is_none(), "a built-in top-level place offers no rename");
    h.get_by_label("Remove from Local").click();
    h.run_steps(2);
    assert!(h.state().actions.contains(&LocalMenuAction::RemoveFromLocal { path: "/home/example/Pictures".into() }));

    h.state_mut().actions.clear();
    let day1 = h.state().capture.rect("source:local:/home/example/Trips/Day1").center();
    right_click_at(&mut h, day1);
    h.get_by_label("Add to Local").click();
    h.run_steps(2);
    assert!(h.state().actions.contains(&LocalMenuAction::AddToLocal { path: "/home/example/Trips/Day1".into() }));

    h.state_mut().snapshot = local_sidebar_snapshot(1);
    h.state_mut().events.clear();
    h.run_steps(3);
    assert!(h.get_all_by_label("Show 1 hidden location").next().is_some());
    let restore = h.state().capture.rect("source:local:restoreHidden").center();
    click_at(&mut h, restore);
    assert!(h.state().events.contains(&LocalEvent::RestoreSingle { path: "/old".into() }), "one hidden place restores from the row itself");

    h.state_mut().events.clear();
    let menus = h.state().menus;
    h.state_mut().capture.pass = Pass::Sizing;
    h.run_steps(2);
    assert!(h.state().capture.rects.is_empty() && h.state().events.is_empty() && h.state().menus == menus);
    h.state_mut().capture.pass = Pass::Measure;
    h.run_steps(2);
    assert!(h.state().capture.rects.is_empty() && h.state().events.is_empty() && h.state().menus == menus);
}
