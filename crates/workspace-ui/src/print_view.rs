//! Independent Print dialog: read-only presentation and closed operation intents.
use crate::{
    form::{measuring, register},
    labels::Labels,
    theme::Tokens,
};
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _};
use craft::ui::pickers::Select;
use craft::ui::text::NumberField;
use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use lightcraft_workspace_api::{
    PhotoRef,
    printing::{
        self as layout, Change, ColorView, Flag, Intent, Key, ManagedSpace, Media, Number, Operation, Profile, Rgb, Sharpen, Snap, Stack, Style,
        Templates, Unit, View,
    },
};
use std::ops::RangeInclusive;
mod pictures;
use pictures::{Overlay, OverlayPhotos, Picture};
pub struct Info<'a> {
    pub templates: &'a Templates,
    pub can_import: bool,
    pub can_export: bool,
    pub can_profile: bool,
    pub floating: &'a [Rect],
    pub field_edges: Option<crate::text_field::Edges>,
}
#[derive(Default)]
pub struct Output {
    pub actions: Vec<Operation>,
    pub pictures: Vec<Picture>,
    pub overlays: Vec<Overlay>,
}
fn text_button(ui: &mut Ui, labels: &Labels, id: &str, label: &str, on: bool) -> crate::text_button::TextButtonOutput {
    crate::text_button::show(ui, id, labels.text(label), on)
}
/// Width of the settings column.
pub const SETTINGS_W: f32 = 290.0;
/// Handle for resizing the selected cell, screen points.
const HANDLE: f32 = 12.0;
/// Snap distance while dragging, screen points.
const SNAP_PX: f32 = 8.0;
/// Cell sizes offered as buttons, inches (width, height).
const CELL_SIZES: &[(f64, f64)] = &[(2.0, 2.0), (2.5, 3.5), (3.5, 5.0), (4.0, 5.0), (4.0, 6.0), (5.0, 7.0), (8.0, 10.0), (3.0, 3.0)];

/// A drag of a cell in progress: the cell's rectangle when it began and how far the pointer went.
#[derive(Clone, Debug)]
pub struct Drag {
    pub cell: u32,
    pub origin: layout::Rect,
    pub resize: bool,
    /// Where the pointer was pressed; the distance dragged is measured from it, so the first few
    /// points egui spends deciding between a click and a drag are not lost.
    pub press: Pos2,
    pub total: Vec2,
}

/// What the Print dialog remembers between frames (not saved).
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The page being shown, zero-based.
    pub page: usize,
    /// The selected cell.
    pub selected: Option<u32>,
    pub drag: Option<Drag>,
    pub key: Option<Key>,
    input_epoch: u64,
    /// The name typed for Save Template.
    pub template_name: String,
    /// The folder Save and Import… put a template in, as the user last chose it: `Unpicked` until the Folder selector is
    /// used (Save over an existing name then leaves that template in its folder), `User` for User Templates (an explicit
    /// choice, which moves an overwritten template out of its folder), `Named` for one of the user's folders.
    pub save_folder: SaveFolder,
    /// A folder name being typed in the Template Browser.
    pub folder_edit: Option<FolderEdit>,
    /// The folder whose Delete Folder waits for a confirmation.
    pub delete_folder: Option<String>,
    /// Template Browser folders shown closed, by their case-insensitive key.
    pub closed_folders: Vec<String>,
    /// The template being dragged onto a folder.
    pub dragging_template: Option<String>,
    /// Size of the next cell added, inches.
    pub new_cell: Option<(f64, f64)>,
}

pub use crate::template_browser::FolderEdit;

fn heading(ui: &mut Ui, labels: &Labels, t: &Tokens, text: &str) {
    ui.add_space(8.0);
    ui.label(egui::RichText::new(labels.text(text)).font(t.semibold(12.0)).color(t.text));
    ui.add_space(2.0);
}

fn row<R>(ui: &mut Ui, labels: &Labels, t: &Tokens, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(86.0, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.label(egui::RichText::new(labels.text(label)).color(t.text_label));
        });
        add(ui)
    })
    .inner
}

fn decimals(unit: Unit) -> usize {
    match unit {
        Unit::Inches | Unit::Centimeters => 2,
        Unit::Millimeters => 1,
        Unit::Points => 0,
    }
}

pub fn fmt_len(inches: f64, unit: Unit) -> String {
    format!("{:.*} {}", decimals(unit), unit.from_inches(inches), unit.label())
}

struct NumberSpec<'a> {
    id: &'a str,
    label: &'a str,
    range: RangeInclusive<f64>,
    step: f64,
    decimals: usize,
    unit: &'a str,
}

/// Mount fields in the native settings rows, not an inherited SDK column width.
/// The engine owns inches; only the displayed value and scrub step use the ruler unit.
fn number(ui: &mut Ui, labels: &Labels, spec: NumberSpec<'_>, value: f64) -> Option<f64> {
    let NumberSpec { id, label, range, step, decimals, unit } = spec;
    let mut typed = Some(value);
    let (rect, _) = ui.allocate_exact_size(vec2(76.0, 24.0), Sense::hover());
    let shown = NumberField::new(labels.text(label).to_owned(), Bind::bound(&mut typed))
        .id_salt(("print-number", id))
        .range(range)
        .step(step)
        .commit_decimals(decimals)
        .fixed_decimals(decimals)
        .unit(unit.to_owned())
        .show_at(ui, rect);
    if measuring(ui) {
        return None;
    }
    // Return applies the value and gives up the keyboard, as the app's fields do: a focused number field keeps
    // taking the wheel, so the settings column would not scroll.
    let returned = ui.input(|i| i.raw.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, .. })));
    if returned && crate::text_field::has_focus_id(ui.ctx(), shown.response.id) {
        crate::text_field::blur_id(ui.ctx(), shown.response.id);
    }
    // (the rect it was laid out at: below the column's visible part too)
    crate::registry::register_response(format!("drag:{id}"), rect, &shown.response);
    typed.filter(|v| ui.is_enabled() && v.is_finite() && *v != value)
}

/// A length field in the ruler's unit; the new value in inches when it changed.
fn length(ui: &mut Ui, labels: &Labels, id: &str, inches: f64, unit: Unit, min_in: f64, max_in: f64) -> Option<f64> {
    let spec = NumberSpec {
        id,
        label: id,
        range: unit.from_inches(min_in)..=unit.from_inches(max_in),
        step: unit.per_inch() * 0.01,
        decimals: decimals(unit),
        unit: unit.label(),
    };
    number(ui, labels, spec, unit.from_inches(inches)).map(|v| unit.to_inches(v))
}

fn check(ui: &mut Ui, labels: &Labels, id: &str, label: &str, value: bool) -> Option<bool> {
    let shown = Checkbox::new(Bind::given(value)).id_salt(("print-check", id)).label(labels.text(label).to_owned()).show(ui);
    if measuring(ui) {
        return None;
    }
    crate::registry::register_response(format!("check:{id}"), shown.response.rect, &shown.response);
    shown.events.committed().copied().filter(|v| ui.is_enabled() && *v != value)
}

fn choice<V: PartialEq + Copy>(ui: &mut Ui, labels: &Labels, id: &str, options: &[(V, &str)], current: V) -> Option<V> {
    let mut out = None;
    ui.spacing_mut().item_spacing.x = 3.0;
    for (i, (v, l)) in options.iter().enumerate() {
        if text_button(ui, labels, &format!("{id}-{i}"), l, current == *v).clicked() && current != *v {
            out = Some(*v);
        }
    }
    out
}

fn colour(ui: &mut Ui, id: &str, rgb: [u8; 3]) -> Option<[u8; 3]> {
    let mut c = rgb;
    let r = ui.color_edit_button_srgb(&mut c);
    register(ui, format!("color:{id}"), r.rect);
    (c != rgb).then_some(c)
}

pub fn paper_label(name: &str) -> String {
    match name {
        "a3" | "a4" | "a5" => name.to_uppercase(),
        "letter" => "Letter".into(),
        "legal" => "Legal".into(),
        "tabloid" => "Tabloid".into(),
        "custom" => "Custom".into(),
        // Japanese photo and postcard papers: the customary name and its metric size.
        "l" => "L判 (89 × 127 mm)".into(),
        "2l" => "2L判 (127 × 178 mm)".into(),
        "kg" => "KG判 (102 × 152 mm)".into(),
        "postcard" => "はがき (100 × 148 mm)".into(),
        "double-postcard" => "往復はがき (148 × 200 mm)".into(),
        "6cut" => "六切 (203 × 254 mm)".into(),
        "4cut" => "四切 (254 × 305 mm)".into(),
        "business-card" => "名刺 (55 × 91 mm)".into(),
        other => other.replace('x', " × ") + " in",
    }
}

/// Show the complete print view. Measuring uses a disposable local draft.
pub fn show(ui: &mut Ui, t: &Tokens, pu: &mut State, st: &View, info: &Info<'_>, labels: &Labels) -> Output {
    if measuring(ui) {
        return ui.add_enabled_ui(false, |ui| show_inner(ui, t, &mut pu.clone(), st, info, labels)).inner;
    }
    show_inner(ui, t, pu, st, info, labels)
}
fn show_inner(ui: &mut Ui, t: &Tokens, pu: &mut State, st: &View, info: &Info<'_>, labels: &Labels) -> Output {
    if pu.key != Some(st.key) {
        if pu.key.is_some() {
            pu.input_epoch = pu.input_epoch.wrapping_add(1);
        }
        pu.drag = None;
        if pu.key.is_some_and(|k| k.library != st.key.library) {
            pu.page = 0;
            pu.selected = None
        }
        pu.key = Some(st.key);
    }
    content(ui, t, pu, st, info, labels)
}
fn content(ui: &mut Ui, t: &Tokens, pu: &mut State, st: &View, info: &Info<'_>, labels: &Labels) -> Output {
    let mut out = Output::default();
    let screen = ui.ctx().content_rect();
    let width = (screen.width() - 80.0).clamp(640.0, 1180.0);
    let height = (screen.height() - 190.0).clamp(280.0, 780.0);
    let pages = st.pages;
    pu.page = pu.page.min(pages.saturating_sub(1));
    if pu.selected.is_some_and(|c| st.layout.cell(c).is_none_or(|c| c.page as usize != pu.page)) && pu.drag.is_none() {
        pu.selected = pu.selected.filter(|c| st.layout.cell(*c).is_some());
    }
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(SETTINGS_W, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_min_size(vec2(SETTINGS_W, height));
            egui::ScrollArea::vertical().id_salt("print-settings").max_height(height).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(SETTINGS_W - 14.0);
                if pu.input_epoch == 0 {
                    settings(&mut out, ui, t, pu, st, info, labels);
                } else {
                    ui.push_id(("print-document", pu.input_epoch), |ui| settings(&mut out, ui, t, pu, st, info, labels));
                }
            });
        });
        let (line, _) = ui.allocate_exact_size(vec2(1.0, height), Sense::hover());
        ui.painter().line_segment([line.center_top(), line.center_bottom()], Stroke::new(1.0, t.divider));
        let w = (width - SETTINGS_W - 24.0).max(300.0);
        ui.allocate_ui_with_layout(vec2(w, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_min_size(vec2(w, height));
            preview(&mut out, ui, t, pu, st, pages, labels);
        });
    });
    out
}
pub use crate::printing::SaveFolder;
impl State {
    pub fn take_browser(&mut self) -> crate::template_browser::State {
        crate::template_browser::State {
            template_name: std::mem::take(&mut self.template_name),
            save_folder: std::mem::take(&mut self.save_folder),
            folder_edit: std::mem::take(&mut self.folder_edit),
            delete_folder: std::mem::take(&mut self.delete_folder),
            closed_folders: std::mem::take(&mut self.closed_folders),
            dragging_template: std::mem::take(&mut self.dragging_template),
        }
    }
    pub fn restore_browser(&mut self, state: crate::template_browser::State) {
        self.template_name = state.template_name;
        self.save_folder = state.save_folder;
        self.folder_edit = state.folder_edit;
        self.delete_folder = state.delete_folder;
        self.closed_folders = state.closed_folders;
        self.dragging_template = state.dragging_template;
    }
}
fn templates_section(out: &mut Output, ui: &mut Ui, t: &Tokens, pu: &mut State, info: &Info<'_>, labels: &Labels) {
    let mut state = pu.take_browser();
    out.actions.extend(
        crate::template_browser::show(
            ui,
            t,
            &mut state,
            info.templates,
            &crate::template_browser::Info {
                can_import: info.can_import,
                can_export: info.can_export,
                floating: info.floating,
                field_edges: info.field_edges,
            },
            labels,
        )
        .into_iter()
        .map(Operation::Template),
    );
    pu.restore_browser(state);
}
/// The image settings: zoom, rotation, border and stroke.
fn image_section(out: &mut Output, ui: &mut Ui, t: &Tokens, st: &View, labels: &Labels) {
    let l = &st.layout;
    let unit = st.guides.units;
    heading(ui, labels, t, "Image Settings");
    let im = &st.image;
    if let Some(v) = check(ui, labels, "printZoomFill", "Zoom to Fill Frame", im.zoom_to_fill) {
        out.actions.push(Operation::Change(Change::Flag(Flag::ZoomFill, v)));
    }
    if let Some(v) = check(ui, labels, "printRotateFit", "Rotate to Fit", im.rotate_to_fit) {
        out.actions.push(Operation::Change(Change::Flag(Flag::RotateFit, v)));
    }
    if l.style.is_package() {
        ui.horizontal(|ui| {
            if let Some(v) = check(ui, labels, "printBorder", "Photo Border", im.border_enabled) {
                out.actions.push(Operation::Change(Change::Flag(Flag::Border, v)));
            }
            if let Some(w) = length(ui, labels, "printBorderWidth", im.border_width, unit, 0.0, 2.0) {
                out.actions.push(Operation::Change(Change::Number(Number::BorderWidth, w)));
            }
            if let Some(c) = colour(ui, "printBorderColor", im.border_color) {
                out.actions.push(Operation::Change(Change::Rgb(Rgb::Border, c)));
            }
        });
    }
    ui.horizontal(|ui| {
        if let Some(v) = check(ui, labels, "printStroke", "Inner Stroke", im.stroke_enabled) {
            out.actions.push(Operation::Change(Change::Flag(Flag::Stroke, v)));
        }
        let width = NumberSpec { id: "printStrokeWidth", label: "Inner stroke width", range: 0.0..=36.0, step: 0.05, decimals: 2, unit: "pt" };
        if let Some(pt) = number(ui, labels, width, im.stroke_width_pt) {
            out.actions.push(Operation::Change(Change::Number(Number::StrokeWidth, pt)));
        }
        if let Some(c) = colour(ui, "printStrokeColor", im.stroke_color) {
            out.actions.push(Operation::Change(Change::Rgb(Rgb::Stroke, c)));
        }
    });
}

/// The Page panel: the background, and the Page Options or, on a package, Cut Guides.
fn page_section(out: &mut Output, ui: &mut Ui, t: &Tokens, st: &View, labels: &Labels) {
    heading(ui, labels, t, "Page");
    row(ui, labels, t, "Background", |ui| {
        if let Some(c) = colour(ui, "printBackground", st.page.background) {
            out.actions.push(Operation::Change(Change::Rgb(Rgb::Background, c)));
        }
    });
    if st.page_options {
        ui.label(egui::RichText::new(labels.text("Page Options")).color(t.text_label));
        let p = &st.page;
        for (id, label, on, key) in [
            ("printPageNumbers", "Page Numbers", p.page_numbers, Flag::PageNumbers),
            ("printPageInfo", "Page Info", p.page_info, Flag::PageInfo),
            ("printCropMarks", "Crop Marks", p.crop_marks, Flag::CropMarks),
        ] {
            if let Some(v) = check(ui, labels, id, label, on) {
                out.actions.push(Operation::Change(Change::Flag(key, v)));
            }
        }
    } else if let Some(v) = check(ui, labels, "printCropMarks", "Cut Guides", st.page.crop_marks) {
        out.actions.push(Operation::Change(Change::Flag(Flag::CropMarks, v)));
    }
}

pub fn settings(out: &mut Output, ui: &mut Ui, t: &Tokens, pu: &mut State, st: &View, info: &Info<'_>, labels: &Labels) -> bool {
    let l = &st.layout;
    let unit = st.guides.units;
    // main's density: the SDK rows are a little taller than the old native ones, so a 5 pt gap pushed the last
    // margin row (Bottom) out of the column
    ui.spacing_mut().item_spacing.y = 3.0;
    ui.label(
        egui::RichText::new(labels.format("{n} photo{}", &[("", if st.photos == 1 { "" } else { "s" }.into()), ("n", st.photos.to_string())]))
            .color(t.text_dim),
    );

    templates_section(out, ui, t, pu, info, labels);

    heading(ui, labels, t, "Layout Style");
    let styles =
        [(Style::SingleImage, "Single"), (Style::ContactSheet, "Contact"), (Style::PicturePackage, "Package"), (Style::CustomPackage, "Custom")];
    ui.horizontal_wrapped(|ui| {
        if let Some(s) = choice(ui, labels, "printStyle", &styles, l.style) {
            out.actions.push(Operation::Change(Change::Style(s)));
            pu.page = 0;
        }
    });

    image_section(out, ui, t, st, labels);

    heading(ui, labels, t, "Layout");
    match l.style {
        Style::SingleImage => {
            ui.label(egui::RichText::new(labels.text("One photo fills each page inside the margins.")).color(t.text_dim));
        }
        Style::ContactSheet => {
            let g = &l.grid;
            row(ui, labels, t, "Grid", |ui| {
                let cells = 1.0..=st.limits.max_grid as f64;
                let columns = NumberSpec { id: "printColumns", label: "Columns", range: cells.clone(), step: 1.0, decimals: 0, unit: "cols" };
                let rows = NumberSpec { id: "printRows", label: "Rows", range: cells, step: 1.0, decimals: 0, unit: "rows" };
                let c = number(ui, labels, columns, g.columns as f64);
                let r = number(ui, labels, rows, g.rows as f64);
                if c.is_some() || r.is_some() {
                    out.actions.push(Operation::Change(Change::Grid {
                        columns: c.unwrap_or(g.columns as f64) as usize,
                        rows: r.unwrap_or(g.rows as f64) as usize,
                    }));
                }
            });
            row(ui, labels, t, "Spacing", |ui| {
                if let Some(v) = length(ui, labels, "printSpacingX", g.spacing_x, unit, 0.0, 2.0) {
                    out.actions.push(Operation::Change(Change::Number(Number::SpacingX, v)));
                }
                if let Some(v) = length(ui, labels, "printSpacingY", g.spacing_y, unit, 0.0, 2.0) {
                    out.actions.push(Operation::Change(Change::Number(Number::SpacingY, v)));
                }
            });
            if let Some(v) = check(ui, labels, "printKeepSquare", "Keep Square", g.keep_square) {
                out.actions.push(Operation::Change(Change::Flag(Flag::KeepSquare, v)));
            }
        }
        Style::PicturePackage | Style::CustomPackage => {
            ui.label(egui::RichText::new(labels.text("Add a cell")).color(t.text_label));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                for (i, (w, h)) in CELL_SIZES.iter().enumerate() {
                    if text_button(ui, labels, &format!("printAddCell-{i}"), &format!("{} × {}", trim(*w), trim(*h)), false).clicked() {
                        add_cell(out, *w, *h);
                    }
                }
            });
            let (mut w, mut h) = pu.new_cell.unwrap_or((3.0, 2.0));
            row(ui, labels, t, "Custom size", |ui| {
                if let Some(v) = length(ui, labels, "printNewCellW", w, unit, st.limits.min_cell, 30.0) {
                    w = v;
                }
                if let Some(v) = length(ui, labels, "printNewCellH", h, unit, st.limits.min_cell, 30.0) {
                    h = v;
                }
            });
            pu.new_cell = Some((w, h));
            ui.horizontal(|ui| {
                if text_button(ui, labels, "printAddCustom", "Add Cell", false).clicked() {
                    add_cell(out, w, h);
                }
                if l.style == Style::PicturePackage && text_button(ui, labels, "printAutoLayout", "Auto Layout", false).clicked() {
                    out.actions.push(Operation::AutoLayout);
                    pu.page = 0;
                }
            });
            ui.horizontal(|ui| {
                if text_button(ui, labels, "printNewPage", "New Page", false).clicked() {
                    out.actions.push(Operation::NewPage);
                }
                if text_button(ui, labels, "printClear", "Clear Layout", false).clicked() {
                    out.actions.push(Operation::Clear);
                    pu.page = 0;
                    pu.selected = None;
                }
            });
            row(ui, labels, t, "Gap", |ui| {
                if let Some(v) = length(ui, labels, "printGap", l.spacing, unit, 0.0, 2.0) {
                    out.actions.push(Operation::Change(Change::Number(Number::Gap, v)));
                }
            });
        }
    }

    heading(ui, labels, t, "Rulers, Grid & Guides");
    let g = &st.guides;
    if let Some(v) = check(ui, labels, "printRulers", "Show Rulers", g.show_rulers) {
        out.actions.push(Operation::Change(Change::Flag(Flag::Rulers, v)));
    }
    row(ui, labels, t, "Units", |ui| {
        let units = [(Unit::Inches, "in"), (Unit::Centimeters, "cm"), (Unit::Millimeters, "mm"), (Unit::Points, "pt")];
        if let Some(u) = choice(ui, labels, "printUnits", &units, g.units) {
            out.actions.push(Operation::Change(Change::Unit(u)));
        }
    });
    row(ui, labels, t, "Snap", |ui| {
        if let Some(s) = choice(ui, labels, "printSnap", &[(Snap::Off, "Off"), (Snap::Cells, "Cells"), (Snap::Grid, "Grid")], g.snap) {
            out.actions.push(Operation::Change(Change::Snap(s)));
        }
    });
    row(ui, labels, t, "Grid size", |ui| {
        if let Some(v) = length(ui, labels, "printGridSize", g.grid_size, unit, 0.05, 10.0) {
            out.actions.push(Operation::Change(Change::Number(Number::GridSize, v)));
        }
    });
    for (id, label, on, key) in [
        ("printShowMargins", "Page Margins", g.show_margins, Flag::Margins),
        ("printShowBleed", "Page Bleed", g.show_bleed, Flag::Bleed),
        ("printShowGrid", "Page Grid", g.show_page_grid, Flag::PageGrid),
        ("printShowCells", "Image Cells", g.show_cells, Flag::Cells),
        ("printShowDims", "Dimensions", g.show_dimensions, Flag::Dimensions),
    ] {
        if let Some(v) = check(ui, labels, id, label, on) {
            out.actions.push(Operation::Change(Change::Flag(key, v)));
        }
    }

    heading(ui, labels, t, "Page Setup");
    row(ui, labels, t, "Paper", |ui| {
        let current = st.paper_choice.clone();
        let entries: Vec<_> =
            st.papers.iter().copied().chain(std::iter::once("custom")).map(|name| Entry::new(name.to_owned(), paper_label(name))).collect();
        let (rect, _) = ui.allocate_exact_size(vec2(170.0, 24.0), Sense::hover());
        let shown = Select::new(labels.text("Paper").to_owned(), Bind::given(current.clone()), &entries).id_salt("printPaper").show_at(ui, rect);
        if !measuring(ui) {
            crate::registry::register_response("combo:printPaper", shown.response.rect, &shown.response);
            if let Some(name) = shown.events.committed().filter(|name| **name != current) {
                out.actions.push(Operation::Change(Change::Paper(name.to_owned())));
            }
        }
    });
    if l.page.paper.eq_ignore_ascii_case("custom") {
        row(ui, labels, t, "Size", |ui| {
            if let Some(v) = length(ui, labels, "printCustomW", l.page.custom_width, unit, st.limits.min_page, st.limits.max_page) {
                out.actions.push(Operation::Change(Change::Number(Number::CustomWidth, v)));
            }
            if let Some(v) = length(ui, labels, "printCustomH", l.page.custom_height, unit, st.limits.min_page, st.limits.max_page) {
                out.actions.push(Operation::Change(Change::Number(Number::CustomHeight, v)));
            }
        });
    }
    row(ui, labels, t, "Orientation", |ui| {
        let o = [(layout::Orientation::Portrait, "Portrait"), (layout::Orientation::Landscape, "Landscape")];
        if let Some(v) = choice(ui, labels, "printOrientation", &o, l.page.orientation) {
            out.actions.push(Operation::Change(Change::Orientation(v)));
        }
    });
    let m = &l.page.margins;
    for (label, id, key, v) in [
        ("Left", "printMarginLeft", Number::MarginLeft, m.left),
        ("Right", "printMarginRight", Number::MarginRight, m.right),
        ("Top", "printMarginTop", Number::MarginTop, m.top),
        ("Bottom", "printMarginBottom", Number::MarginBottom, m.bottom),
    ] {
        row(ui, labels, t, label, |ui| {
            if let Some(v) = length(ui, labels, id, v, unit, 0.0, st.limits.max_margin) {
                out.actions.push(Operation::Change(Change::Number(key, v)));
            }
        });
    }

    page_section(out, ui, t, st, labels);

    heading(ui, labels, t, "Print Job");
    row(ui, labels, t, "Resolution", |ui| {
        let spec = NumberSpec { id: "printPpi", label: "Resolution", range: 72.0..=720.0, step: 1.0, decimals: 0, unit: "ppi" };
        if let Some(ppi) = number(ui, labels, spec, f64::from(st.job.ppi)) {
            out.actions.push(Operation::Change(Change::Number(Number::Ppi, ppi)));
        }
    });
    print_job_color(out, ui, t, &st.job.color, info, labels);
    false
}

/// The Print Job panel's colour management, print adjustment, print sharpening and depth.
fn print_job_color(out: &mut Output, ui: &mut Ui, t: &Tokens, color: &ColorView, info: &Info<'_>, labels: &Labels) {
    let managed = |space| Profile::Managed { space };
    let shown = match &color.profile {
        Profile::Managed { space: ManagedSpace::Srgb } => labels.text("Managed by Printer (sRGB)").to_string(),
        Profile::Managed { space: ManagedSpace::AdobeRgb } => labels.text("Managed by Printer (Adobe RGB)").to_string(),
        Profile::Icc { label } => label.clone(),
    };
    let mut pick = false;
    row(ui, labels, t, "Profile", |ui| {
        crate::menus::dropdown_menu(ui, "combo:printProfile", labels.text("Profile"), &shown, Some(190.0), |ui| {
            for (space, label) in [(ManagedSpace::Srgb, "Managed by Printer (sRGB)"), (ManagedSpace::AdobeRgb, "Managed by Printer (Adobe RGB)")] {
                let name = format!("item:printProfile-{}", space.id());
                let current = color.profile == managed(space);
                if crate::menus::menu_row(ui, ("printProfile", label), Some(&name), labels.text(label), None, current, true) && !current {
                    out.actions.push(Operation::Change(Change::Managed(space)));
                }
            }
            if let Profile::Icc { .. } = &color.profile {
                let _ = crate::menus::menu_row(ui, ("printProfile", "icc"), None, &shown, None, true, true);
            }
            if info.can_profile {
                pick |=
                    crate::menus::menu_row(ui, ("printProfile", "other"), Some("item:printProfile-other"), labels.text("Other…"), None, false, true);
            }
        });
    });
    if pick {
        out.actions.push(Operation::PickProfile);
    }
    row(ui, labels, t, "Intent", |ui| {
        if let Some(v) = choice(ui, labels, "printIntent", &[(Intent::Perceptual, "Perceptual"), (Intent::Relative, "Relative")], color.intent) {
            out.actions.push(Operation::Change(Change::Intent(v)));
        }
    });
    ui.add_enabled_ui(color.intent == Intent::Relative, |ui| {
        if let Some(v) = check(ui, labels, "printBpc", "Black Point Compensation", color.black_point_compensation) {
            out.actions.push(Operation::Change(Change::Flag(Flag::Bpc, v)));
        }
    });
    for (key, label, value) in [(Number::Brightness, "Brightness", color.brightness), (Number::Contrast, "Contrast", color.contrast)] {
        row(ui, labels, t, label, |ui| {
            let id = format!("print{label}");
            let spec = NumberSpec { id: &id, label, range: -100.0..=100.0, step: 0.5, decimals: 0, unit: "" };
            if let Some(v) = number(ui, labels, spec, f64::from(value)) {
                out.actions.push(Operation::Change(Change::Number(key, v)));
            }
        });
    }
    row(ui, labels, t, "Sharpening", |ui| {
        let options = [(Sharpen::Off, "Off"), (Sharpen::Low, "Low"), (Sharpen::Standard, "Standard"), (Sharpen::High, "High")];
        if let Some(v) = choice(ui, labels, "printSharpen", &options, color.sharpen) {
            out.actions.push(Operation::Change(Change::Sharpen(v)));
        }
    });
    ui.add_enabled_ui(color.sharpen != Sharpen::Off, |ui| {
        row(ui, labels, t, "Media", |ui| {
            if let Some(v) = choice(ui, labels, "printMedia", &[(Media::Matte, "Matte"), (Media::Glossy, "Glossy")], color.media) {
                out.actions.push(Operation::Change(Change::Media(v)));
            }
        });
    });
    if let Some(v) = check(ui, labels, "print16bit", "16 bits per channel", color.sixteen_bit) {
        out.actions.push(Operation::Change(Change::Flag(Flag::SixteenBit, v)));
    }
    let bits = if color.sixteen_bit { "16-bit" } else { "8-bit" };
    let summary = format!("PDF · {shown} · {bits} · {}", labels.text("current edits"));
    ui.label(egui::RichText::new(summary).color(t.text_dim));
}

pub fn trim(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn add_cell(out: &mut Output, w: f64, h: f64) {
    out.actions.push(Operation::AddCell { width: w, height: h });
}
// ---- preview -------------------------------------------------------------------------------

/// Screen geometry of the page on show.
struct Sheet {
    painter: egui::Painter,
    page: Rect,
    /// Screen points per inch.
    scale: f32,
}

impl Sheet {
    fn rect(&self, r: &layout::Rect) -> Rect {
        Rect::from_min_size(self.page.min + vec2(r.x as f32, r.y as f32) * self.scale, vec2(r.w as f32, r.h as f32) * self.scale)
    }
}

fn preview(out: &mut Output, ui: &mut Ui, t: &Tokens, pu: &mut State, st: &View, pages: usize, labels: &Labels) {
    // room for the page buttons and, for a package, the selected cell's row (which may wrap)
    let footer = if st.layout.style.is_package() { 104.0 } else { 44.0 };
    let size = vec2(ui.available_width(), (ui.available_height() - footer).max(120.0));
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 4.0, t.canvas);
    let Some([pw, ph]) = st.page_size else {
        painter.text(area.center(), Align2::CENTER_CENTER, labels.text("This page setup is not valid"), t.font(13.0), t.caution);
        return;
    };
    let g = &st.guides;
    let ruler = if g.show_rulers { 22.0 } else { 0.0 };
    let inner = Rect::from_min_max(area.min + vec2(ruler, ruler), area.max).shrink(14.0);
    let scale = ((inner.width() as f64 / pw).min(inner.height() as f64 / ph) as f32).max(1.0);
    let sheet = Sheet { painter: painter.clone(), page: Rect::from_center_size(inner.center(), vec2(pw as f32, ph as f32) * scale), scale };
    register(ui, "print:page", sheet.page);

    painter.rect_filled(sheet.page.translate(vec2(2.0, 3.0)), 0.0, Color32::from_black_alpha(70));
    let bg = st.page.background;
    painter.rect_filled(sheet.page, 0.0, Color32::from_rgb(bg[0], bg[1], bg[2]));
    let guide = Stroke::new(1.0, Color32::from_rgb(90, 160, 240));
    if g.show_rulers {
        rulers(&painter, t, &sheet, area, pw, ph, g.units);
    }
    let area_in = st.printable;
    if g.show_bleed {
        let b = 0.125;
        dashed(&painter, sheet.page.expand(b as f32 * scale), Stroke::new(1.0, t.caution));
    }
    if g.show_page_grid
        && let Some(a) = area_in
    {
        let faint = Stroke::new(1.0, Color32::from_rgba_unmultiplied(120, 120, 120, 70));
        let step = g.grid_size.max(0.05);
        let mut x = 0.0;
        while a.x + x <= a.right() + 1e-9 && x < 200.0 {
            let sx = sheet.page.left() + (a.x + x) as f32 * scale;
            painter.line_segment([pos2(sx, sheet.page.top()), pos2(sx, sheet.page.bottom())], faint);
            x += step;
        }
        let mut y = 0.0;
        while a.y + y <= a.bottom() + 1e-9 && y < 200.0 {
            let sy = sheet.page.top() + (a.y + y) as f32 * scale;
            painter.line_segment([pos2(sheet.page.left(), sy), pos2(sheet.page.right(), sy)], faint);
            y += step;
        }
    }
    if g.show_margins
        && let Some(a) = area_in
    {
        dashed(&painter, sheet.rect(&layout::Rect::new(a.x, a.y, a.w, a.h)), guide);
    }

    let package = st.layout.style.is_package();
    if package {
        package_cells(out, ui, t, pu, st, &sheet, labels);
    } else {
        let cells = st.grid.as_slice();
        let start = out.pictures.len();
        for (i, (r, photo)) in cells.iter().enumerate() {
            let rect = sheet.rect(r);
            register(ui, format!("print:gridcell:{i}"), rect);
            paint_cell(out, t, st, rect, *photo, &sheet, r);
        }
        out.overlays.push(Overlay::reserve(&painter, st, &sheet, pu.page + 1, OverlayPhotos::Pictures(start..out.pictures.len())));
    }

    // footer: page navigation and the selected cell
    ui.horizontal(|ui| {
        if text_button(ui, labels, "printPagePrev", "◀", false).clicked() && pu.page > 0 {
            pu.page -= 1;
            pu.selected = None;
        }
        let label = ui.label(egui::RichText::new(format!("{} {} / {}", labels.text("Page"), pu.page + 1, pages)).color(t.text));
        register(ui, "print:pageLabel", label.rect);
        if text_button(ui, labels, "printPageNext", "▶", false).clicked() && pu.page + 1 < pages {
            pu.page += 1;
            pu.selected = None;
        }
        ui.label(egui::RichText::new(fmt_len(pw, g.units) + " × " + &fmt_len(ph, g.units)).color(t.text_dim));
        if package {
            ui.label(egui::RichText::new(format!("{} {}", st.layout.cells.len(), labels.text("cells"))).color(t.text_dim));
            if st.overlaps {
                ui.label(egui::RichText::new(labels.text("cells overlap")).color(t.caution));
            }
        }
    });
    if package {
        inspector(out, ui, t, pu, st, labels);
    }
}

fn press_origin(ui: &Ui, resp: &egui::Response) -> Pos2 {
    ui.input(|i| i.pointer.press_origin()).or_else(|| resp.interact_pointer_pos()).unwrap_or_default()
}

/// Draws and handles every cell of a package page, back to front.
fn package_cells(out: &mut Output, ui: &mut Ui, t: &Tokens, pu: &mut State, st: &View, sheet: &Sheet, labels: &Labels) {
    let painter = &sheet.painter;
    let first = st.first;
    let cells: Vec<layout::Cell> = st.layout.cells_on_page(pu.page as u32).cloned().collect();
    let mut shown = Vec::new();
    for c in &cells {
        let photo = if st.layout.style == Style::CustomPackage { c.photo.or(first) } else { first };
        let rect = sheet.rect(&c.rect);
        paint_cell(out, t, st, rect, photo, sheet, &c.rect);
        shown.push(rect);
        // A cell is host-painted; the framework senses it (click, drag, its accessible node), as the raw cell did, no Tab stop.
        if !crate::target::live(ui) {
            continue;
        }
        let label = format!("{} {}", labels.text("Cell"), c.id);
        let hit = crate::target::target(
            ui,
            ("print-cell", c.id),
            rect,
            crate::target::Target::new(label).drag().selected(pu.selected == Some(c.id)).pointer_only(),
        );
        let resp = hit.response.clone();
        crate::registry::register_response(format!("print:cell:{}", c.id), rect, &resp);
        if hit.clicked() || resp.drag_started() {
            pu.selected = Some(c.id);
        }
        if resp.drag_started() {
            pu.drag = Some(Drag { cell: c.id, origin: c.rect, resize: false, press: press_origin(ui, &resp), total: Vec2::ZERO });
        }
        if resp.dragged()
            && let Some(d) = pu.drag.as_mut().filter(|d| d.cell == c.id && !d.resize)
        {
            d.total = resp.interact_pointer_pos().map_or(d.total, |p| p - d.press);
            let (x, y) = (d.origin.x + f64::from(d.total.x / sheet.scale), d.origin.y + f64::from(d.total.y / sheet.scale));
            let threshold = f64::from(SNAP_PX / sheet.scale);
            out.actions.push(Operation::Move { id: c.id, x, y, snap: Some(threshold) });
        }
        if resp.drag_stopped() {
            pu.drag = None;
        }
        let id = c.id;
        crate::target::context_menu(ui, &resp, labels.text("Cell"), |ui| {
            use craft::ui::contract::{Props as _, Show as _};
            use craft::ui::menu::MenuItem;
            for (how, label) in [
                (Stack::ToFront, "Bring to Front"),
                (Stack::Forward, "Bring Forward"),
                (Stack::Backward, "Send Backward"),
                (Stack::ToBack, "Send to Back"),
            ] {
                if MenuItem::new(labels.text(label).to_owned()).id_salt(("print-cell-order", id, how.id())).show(ui).ran {
                    out.actions.push(Operation::Stack { id, order: how });
                }
            }
            craft::ui::display::Divider::horizontal().show(ui);
            if MenuItem::new(labels.text("Delete Cell").to_owned()).id_salt(("print-cell-delete", id)).show(ui).ran {
                out.actions.push(Operation::Delete(id));
            }
        });
    }
    out.overlays.push(Overlay::reserve(painter, st, sheet, pu.page + 1, OverlayPhotos::Cells(shown)));
    // the selected cell's outline and resize handle go over everything
    let Some(sel) = pu.selected.and_then(|s| cells.iter().find(|c| c.id == s)) else { return };
    let rect = sheet.rect(&sel.rect);
    painter.rect_stroke(rect, 0.0, Stroke::new(2.0, t.accent), StrokeKind::Outside);
    let handle = Rect::from_center_size(rect.right_bottom(), Vec2::splat(HANDLE));
    painter.rect_filled(handle, 2.0, t.accent);
    if !crate::target::live(ui) {
        return;
    }
    let hit =
        crate::target::target(ui, ("print-resize", sel.id), handle, crate::target::Target::new(labels.text("Resize Cell")).drag().pointer_only());
    let resp = hit.response.clone();
    crate::registry::register_response(format!("print:resize:{}", sel.id), handle, &resp);
    if resp.drag_started() {
        pu.drag = Some(Drag { cell: sel.id, origin: sel.rect, resize: true, press: press_origin(ui, &resp), total: Vec2::ZERO });
    }
    if resp.dragged()
        && let Some(d) = pu.drag.as_mut().filter(|d| d.cell == sel.id && d.resize)
    {
        d.total = resp.interact_pointer_pos().map_or(d.total, |p| p - d.press);
        let (w, h) = (d.origin.w + f64::from(d.total.x / sheet.scale), d.origin.h + f64::from(d.total.y / sheet.scale));
        let threshold = f64::from(SNAP_PX / sheet.scale);
        out.actions.push(Operation::Resize {
            id: sel.id,
            width: w.max(st.limits.min_cell),
            height: h.max(st.limits.min_cell),
            snap: Some(threshold),
        });
    }
    if resp.drag_stopped() {
        pu.drag = None;
    }
}

/// The selected cell's numbers, its place in the stack and its photo.
fn inspector(out: &mut Output, ui: &mut Ui, t: &Tokens, pu: &mut State, st: &View, labels: &Labels) {
    let Some(cell) = pu.selected.and_then(|id| st.layout.cell(id)) else {
        ui.label(egui::RichText::new(labels.text("Click a cell to move, resize or arrange it")).color(t.text_dim));
        return;
    };
    let (id, r, unit) = (cell.id, cell.rect, st.guides.units);
    ui.push_id(("print-cell", pu.input_epoch, id), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if let Some(v) = length(ui, labels, "printCellX", r.x, unit, 0.0, 60.0) {
                out.actions.push(Operation::Move { id, x: v, y: r.y, snap: None });
            }
            if let Some(v) = length(ui, labels, "printCellY", r.y, unit, 0.0, 60.0) {
                out.actions.push(Operation::Move { id, x: r.x, y: v, snap: None });
            }
            if let Some(v) = length(ui, labels, "printCellW", r.w, unit, st.limits.min_cell, 60.0) {
                out.actions.push(Operation::Resize { id, width: v, height: r.h, snap: None });
            }
            if let Some(v) = length(ui, labels, "printCellH", r.h, unit, st.limits.min_cell, 60.0) {
                out.actions.push(Operation::Resize { id, width: r.w, height: v, snap: None });
            }
            for (i, (how, label)) in [(Stack::ToBack, "Back"), (Stack::Backward, "Backward"), (Stack::Forward, "Forward"), (Stack::ToFront, "Front")]
                .into_iter()
                .enumerate()
            {
                if text_button(ui, labels, &format!("printStack-{i}"), label, false).clicked() {
                    out.actions.push(Operation::Stack { id, order: how });
                }
            }
            if st.layout.style == Style::CustomPackage {
                if text_button(ui, labels, "printCellPhoto", "Use Active Photo", false).clicked() {
                    let active = st.active;
                    out.actions.push(Operation::Photo { id, photo: active });
                }
                if cell.photo.is_some() && text_button(ui, labels, "printCellPhotoClear", "Clear Photo", false).clicked() {
                    out.actions.push(Operation::Photo { id, photo: None });
                }
            }
            if text_button(ui, labels, "printCellDelete", "Delete", false).clicked() {
                out.actions.push(Operation::Delete(id));
                pu.selected = None;
            }
        })
    });
}

/// One cell on screen: the photo as it will print (fit or fill, turned, border, stroke).
fn paint_cell(out: &mut Output, t: &Tokens, st: &View, cell: Rect, photo: Option<PhotoRef>, sheet: &Sheet, inches: &layout::Rect) {
    if let Some(p) = Picture::reserve(&sheet.painter, t, st, cell, photo, sheet.scale, *inches) {
        out.pictures.push(p);
    }
}
/// The Page Options as the print draws them ([`compose`]): crop marks at the corners of each
/// photo, the page number at the bottom right and the print settings at the bottom left.
/// Packages draw only the crop marks, as their Cut Guides at each cell's corners
/// ([`compose::has_page_options`]).
fn dashed(painter: &egui::Painter, r: Rect, stroke: Stroke) {
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    painter.extend(egui::Shape::dashed_line(&pts, stroke, 5.0, 4.0));
}

/// Rulers along the top and left of the preview, in `unit`, zero at the page's corner.
fn rulers(painter: &egui::Painter, t: &Tokens, sheet: &Sheet, area: Rect, pw: f64, ph: f64, unit: Unit) {
    let (major, minor) = match unit {
        Unit::Inches => (1.0, 0.25),
        Unit::Centimeters => (1.0, 0.5),
        Unit::Millimeters => (10.0, 5.0),
        Unit::Points => (72.0, 18.0),
    };
    let tick = Stroke::new(1.0, t.text_dim);
    let ink = t.text_dim;
    let top = Rect::from_min_max(area.min, pos2(area.max.x, area.min.y + 20.0));
    let left = Rect::from_min_max(area.min, pos2(area.min.x + 20.0, area.max.y));
    painter.rect_filled(top, 0.0, t.chrome);
    painter.rect_filled(left, 0.0, t.chrome);
    let ticks = |len_in: f64| (0..).map(move |k| f64::from(k) * minor).take_while(move |v| *v <= unit.from_inches(len_in) + 1e-9).take(2000);
    for v in ticks(pw) {
        let x = sheet.page.left() + unit.to_inches(v) as f32 * sheet.scale;
        let is_major = (v / major - (v / major).round()).abs() < 1e-9;
        painter.line_segment([pos2(x, top.bottom()), pos2(x, top.bottom() - if is_major { 10.0 } else { 5.0 })], tick);
        if is_major {
            painter.text(pos2(x + 2.0, top.top() + 1.0), Align2::LEFT_TOP, format!("{}", v.round() as i64), t.font(9.0), ink);
        }
    }
    for v in ticks(ph) {
        let y = sheet.page.top() + unit.to_inches(v) as f32 * sheet.scale;
        let is_major = (v / major - (v / major).round()).abs() < 1e-9;
        painter.line_segment([pos2(left.right(), y), pos2(left.right() - if is_major { 10.0 } else { 5.0 }, y)], tick);
        if is_major {
            painter.text(pos2(left.left() + 1.0, y + 1.0), Align2::LEFT_TOP, format!("{}", v.round() as i64), t.font(9.0), ink);
        }
    }
}

pub const KEYS: &[&str] = &[
    "",
    " in",
    " × ",
    "1.00 in",
    "16 bits per channel",
    "16-bit",
    "2.5",
    "25.4 mm",
    "2L判 (127 × 178 mm)",
    "2l",
    "4",
    "4 × 6 in",
    "4cut",
    "4x6",
    "6cut",
    "72 pt",
    "8-bit",
    "A4",
    "Add Cell",
    "Add a cell",
    "Auto Layout",
    "Back",
    "Background",
    "Backward",
    "Black Point Compensation",
    "Bottom",
    "Brightness",
    "Bring Forward",
    "Bring to Front",
    "Cell",
    "Cells",
    "Clear Layout",
    "Clear Photo",
    "Click a cell to move, resize or arrange it",
    "Columns",
    "Contact",
    "Contrast",
    "Crop Marks",
    "Custom",
    "Custom size",
    "Cut Guides",
    "Delete",
    "Delete Cell",
    "Dimensions",
    "Exported to {path}",
    "Forward",
    "Front",
    "Gap",
    "Glossy",
    "Grid",
    "Grid size",
    "High",
    "Image Cells",
    "Image Settings",
    "Imported {name}",
    "Inner Stroke",
    "Inner stroke width",
    "Intent",
    "KG判 (102 × 152 mm)",
    "Keep Square",
    "Landscape",
    "Layout",
    "Layout Style",
    "Left",
    "Legal",
    "Letter",
    "Low",
    "L判",
    "L判 (89 × 127 mm)",
    "Managed by Printer (Adobe RGB)",
    "Managed by Printer (sRGB)",
    "Matte",
    "Media",
    "Moved {name} to {folder}",
    "New Page",
    "Off",
    "One photo fills each page inside the margins.",
    "Orientation",
    "Other…",
    "PDF · {shown} · {bits} · {}",
    "Package",
    "Page",
    "Page Bleed",
    "Page Grid",
    "Page Info",
    "Page Margins",
    "Page Numbers",
    "Page Options",
    "Page Setup",
    "Paper",
    "Perceptual",
    "Photo Border",
    "Portrait",
    "Print Job",
    "Profile",
    "Relative",
    "Resize Cell",
    "Resolution",
    "Right",
    "Rotate to Fit",
    "Rows",
    "Rulers, Grid & Guides",
    "Send Backward",
    "Send to Back",
    "Sharpening",
    "Show Rulers",
    "Single",
    "Size",
    "Snap",
    "Spacing",
    "Standard",
    "Tabloid",
    "This page setup is not valid",
    "Top",
    "Units",
    "Use Active Photo",
    "User Templates",
    "Zoom to Fill Frame",
    "a3",
    "a4",
    "a5",
    "background",
    "backward",
    "blackPointCompensation",
    "borderColor",
    "borderEnabled",
    "borderWidth",
    "bottom",
    "brightness",
    "business-card",
    "cell",
    "cells",
    "cells overlap",
    "check:{id}",
    "cm",
    "color",
    "color:{id}",
    "cols",
    "columns",
    "combo:printPaper",
    "combo:printProfile",
    "contrast",
    "cropMarks",
    "current edits",
    "custom",
    "customHeight",
    "customWidth",
    "double-postcard",
    "drag:{id}",
    "forward",
    "grid",
    "gridSize",
    "guides",
    "height",
    "icc",
    "id",
    "image",
    "in",
    "intent",
    "item:printProfile-other",
    "item:printProfile-{}",
    "job",
    "keepSquare",
    "kg",
    "kind",
    "l",
    "layout",
    "left",
    "legal",
    "letter",
    "margins",
    "media",
    "mm",
    "order",
    "orientation",
    "other",
    "page",
    "pageInfo",
    "pageNumbers",
    "paper",
    "path",
    "photo",
    "postcard",
    "ppi",
    "print-cell",
    "print-cell-delete",
    "print-cell-order",
    "print-check",
    "print-number",
    "print-resize",
    "print-settings",
    "print.cell.add",
    "print.cell.delete",
    "print.cell.move",
    "print.cell.photo",
    "print.cell.resize",
    "print.cell.stack",
    "print.layout.autoLayout",
    "print.layout.clear",
    "print.layout.newPage",
    "print.set",
    "print16bit",
    "print:cell:{}",
    "print:gridcell:{i}",
    "print:page",
    "print:pageLabel",
    "print:resize:{}",
    "printAddCell-{i}",
    "printAddCustom",
    "printAutoLayout",
    "printBackground",
    "printBorder",
    "printBorderColor",
    "printBorderWidth",
    "printBpc",
    "printCellDelete",
    "printCellH",
    "printCellPhoto",
    "printCellPhotoClear",
    "printCellW",
    "printCellX",
    "printCellY",
    "printClear",
    "printColumns",
    "printCropMarks",
    "printCustomH",
    "printCustomW",
    "printGap",
    "printGridSize",
    "printIntent",
    "printKeepSquare",
    "printMarginBottom",
    "printMarginLeft",
    "printMarginRight",
    "printMarginTop",
    "printMedia",
    "printNewCellH",
    "printNewCellW",
    "printNewPage",
    "printOrientation",
    "printPageInfo",
    "printPageNext",
    "printPageNumbers",
    "printPagePrev",
    "printPaper",
    "printPpi",
    "printProfile",
    "printRotateFit",
    "printRows",
    "printRulers",
    "printSharpen",
    "printShowBleed",
    "printShowCells",
    "printShowDims",
    "printShowGrid",
    "printShowMargins",
    "printSnap",
    "printSpacingX",
    "printSpacingY",
    "printStack-{i}",
    "printStroke",
    "printStrokeColor",
    "printStrokeWidth",
    "printStyle",
    "printUnits",
    "printZoomFill",
    "print_template_flow_tests.rs",
    "print_view_wave110_tests.rs",
    "print{label}",
    "profile",
    "pt",
    "right",
    "rotateToFit",
    "rows",
    "s",
    "sharpen",
    "showBleed",
    "showCells",
    "showDimensions",
    "showMargins",
    "showPageGrid",
    "showRulers",
    "sixteenBit",
    "snap",
    "spacing",
    "spacingX",
    "spacingY",
    "strokeColor",
    "strokeEnabled",
    "strokeWidthPt",
    "style",
    "tabloid",
    "threshold",
    "toBack",
    "toFront",
    "top",
    "units",
    "width",
    "x",
    "y",
    "zoomToFill",
    "{:.*} {}",
    "{id}-{i}",
    "{n} photo{}",
    "{v:.2}",
    "{}",
    "{} {}",
    "{} {} / {}",
    "{} × {}",
    "▶",
    "◀",
    "はがき",
    "はがき (100 × 148 mm)",
    "六切 (203 × 254 mm)",
    "名刺 (55 × 91 mm)",
    "四切 (254 × 305 mm)",
    "往復はがき (148 × 200 mm)",
];
