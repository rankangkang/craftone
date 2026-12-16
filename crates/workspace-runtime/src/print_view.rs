//! Read-only print view and scoped registered requests. No UI or GPU resource is retained here.
use lightcraft_engine::Session;
use lightcraft_workspace_api::{PhotoRef, printing as v};
use serde_json::{Value, json};
#[derive(Default)]
pub struct Cache {
    library: u64,
    document: u64,
}
impl Cache {
    fn key(&mut self, s: &Session) -> v::Key {
        if self.library != s.library_generation() {
            self.library = s.library_generation();
            self.document = self.document.wrapping_add(1);
        }
        v::Key { library: self.library, document: self.document }
    }
    pub fn changed(&mut self, replaced: bool) {
        if replaced {
            self.document = self.document.wrapping_add(1);
        }
    }
    pub fn check(&mut self, s: &Session, key: v::Key) -> Result<(), String> {
        if self.key(s) != key {
            return Err("The print document changed before the operation".into());
        }
        Ok(())
    }
}
fn rect(r: lightcraft_engine::print::layout::Rect) -> v::Rect {
    v::Rect::new(r.x, r.y, r.w, r.h)
}
fn read_style(x: lightcraft_engine::print::layout::Style) -> v::Style {
    match x {
        lightcraft_engine::print::layout::Style::SingleImage => v::Style::SingleImage,
        lightcraft_engine::print::layout::Style::ContactSheet => v::Style::ContactSheet,
        lightcraft_engine::print::layout::Style::PicturePackage => v::Style::PicturePackage,
        lightcraft_engine::print::layout::Style::CustomPackage => v::Style::CustomPackage,
    }
}
fn write_style(x: v::Style) -> lightcraft_engine::print::layout::Style {
    match x {
        v::Style::SingleImage => lightcraft_engine::print::layout::Style::SingleImage,
        v::Style::ContactSheet => lightcraft_engine::print::layout::Style::ContactSheet,
        v::Style::PicturePackage => lightcraft_engine::print::layout::Style::PicturePackage,
        v::Style::CustomPackage => lightcraft_engine::print::layout::Style::CustomPackage,
    }
}
fn read_unit(x: lightcraft_engine::print::layout::Unit) -> v::Unit {
    match x {
        lightcraft_engine::print::layout::Unit::Inches => v::Unit::Inches,
        lightcraft_engine::print::layout::Unit::Centimeters => v::Unit::Centimeters,
        lightcraft_engine::print::layout::Unit::Millimeters => v::Unit::Millimeters,
        lightcraft_engine::print::layout::Unit::Points => v::Unit::Points,
    }
}
fn write_unit(x: v::Unit) -> lightcraft_engine::print::layout::Unit {
    match x {
        v::Unit::Inches => lightcraft_engine::print::layout::Unit::Inches,
        v::Unit::Centimeters => lightcraft_engine::print::layout::Unit::Centimeters,
        v::Unit::Millimeters => lightcraft_engine::print::layout::Unit::Millimeters,
        v::Unit::Points => lightcraft_engine::print::layout::Unit::Points,
    }
}
fn read_orientation(x: lightcraft_engine::print::layout::Orientation) -> v::Orientation {
    match x {
        lightcraft_engine::print::layout::Orientation::Portrait => v::Orientation::Portrait,
        lightcraft_engine::print::layout::Orientation::Landscape => v::Orientation::Landscape,
    }
}
fn write_orientation(x: v::Orientation) -> lightcraft_engine::print::layout::Orientation {
    match x {
        v::Orientation::Portrait => lightcraft_engine::print::layout::Orientation::Portrait,
        v::Orientation::Landscape => lightcraft_engine::print::layout::Orientation::Landscape,
    }
}
fn read_snap(x: lightcraft_engine::print::layout::Snap) -> v::Snap {
    match x {
        lightcraft_engine::print::layout::Snap::Off => v::Snap::Off,
        lightcraft_engine::print::layout::Snap::Cells => v::Snap::Cells,
        lightcraft_engine::print::layout::Snap::Grid => v::Snap::Grid,
    }
}
fn write_snap(x: v::Snap) -> lightcraft_engine::print::layout::Snap {
    match x {
        v::Snap::Off => lightcraft_engine::print::layout::Snap::Off,
        v::Snap::Cells => lightcraft_engine::print::layout::Snap::Cells,
        v::Snap::Grid => lightcraft_engine::print::layout::Snap::Grid,
    }
}
fn write_stack(x: v::Stack) -> lightcraft_engine::print::layout::Stack {
    match x {
        v::Stack::ToBack => lightcraft_engine::print::layout::Stack::ToBack,
        v::Stack::Backward => lightcraft_engine::print::layout::Stack::Backward,
        v::Stack::Forward => lightcraft_engine::print::layout::Stack::Forward,
        v::Stack::ToFront => lightcraft_engine::print::layout::Stack::ToFront,
    }
}
fn read_managedspace(x: lightcraft_engine::print_color::ManagedSpace) -> v::ManagedSpace {
    match x {
        lightcraft_engine::print_color::ManagedSpace::Srgb => v::ManagedSpace::Srgb,
        lightcraft_engine::print_color::ManagedSpace::AdobeRgb => v::ManagedSpace::AdobeRgb,
    }
}
fn write_managedspace(x: v::ManagedSpace) -> lightcraft_engine::print_color::ManagedSpace {
    match x {
        v::ManagedSpace::Srgb => lightcraft_engine::print_color::ManagedSpace::Srgb,
        v::ManagedSpace::AdobeRgb => lightcraft_engine::print_color::ManagedSpace::AdobeRgb,
    }
}
fn read_intent(x: lightcraft_engine::print_color::PrintIntent) -> v::Intent {
    match x {
        lightcraft_engine::print_color::PrintIntent::Perceptual => v::Intent::Perceptual,
        lightcraft_engine::print_color::PrintIntent::Relative => v::Intent::Relative,
    }
}
fn write_intent(x: v::Intent) -> lightcraft_engine::print_color::PrintIntent {
    match x {
        v::Intent::Perceptual => lightcraft_engine::print_color::PrintIntent::Perceptual,
        v::Intent::Relative => lightcraft_engine::print_color::PrintIntent::Relative,
    }
}
fn read_sharpen(x: lightcraft_engine::print_color::PrintSharpen) -> v::Sharpen {
    match x {
        lightcraft_engine::print_color::PrintSharpen::Off => v::Sharpen::Off,
        lightcraft_engine::print_color::PrintSharpen::Low => v::Sharpen::Low,
        lightcraft_engine::print_color::PrintSharpen::Standard => v::Sharpen::Standard,
        lightcraft_engine::print_color::PrintSharpen::High => v::Sharpen::High,
    }
}
fn write_sharpen(x: v::Sharpen) -> lightcraft_engine::print_color::PrintSharpen {
    match x {
        v::Sharpen::Off => lightcraft_engine::print_color::PrintSharpen::Off,
        v::Sharpen::Low => lightcraft_engine::print_color::PrintSharpen::Low,
        v::Sharpen::Standard => lightcraft_engine::print_color::PrintSharpen::Standard,
        v::Sharpen::High => lightcraft_engine::print_color::PrintSharpen::High,
    }
}
fn read_media(x: lightcraft_engine::print_color::PrintMedia) -> v::Media {
    match x {
        lightcraft_engine::print_color::PrintMedia::Matte => v::Media::Matte,
        lightcraft_engine::print_color::PrintMedia::Glossy => v::Media::Glossy,
    }
}
fn write_media(x: v::Media) -> lightcraft_engine::print_color::PrintMedia {
    match x {
        v::Media::Matte => lightcraft_engine::print_color::PrintMedia::Matte,
        v::Media::Glossy => lightcraft_engine::print_color::PrintMedia::Glossy,
    }
}

pub fn view(s: &Session, cache: &mut Cache, page: usize) -> v::View {
    use lightcraft_engine::{
        print::{compose, layout},
        print_color::PrintProfile,
    };
    let key = cache.key(s);
    let st = &s.print;
    let l = &st.layout;
    let im = &st.image;
    let g = &st.guides;
    let p = &l.page;
    let c = &st.job.color;
    let photo = |id: u64| PhotoRef { library: key.library, id };
    let pages = l.page_count(super::printing::count(s));
    v::View {
        key,
        layout: v::LayoutView {
            style: read_style(l.style),
            page: v::PageSetupView {
                paper: p.paper.clone(),
                custom_width: p.custom_width,
                custom_height: p.custom_height,
                orientation: read_orientation(p.orientation),
                margins: v::Margins { left: p.margins.left, right: p.margins.right, top: p.margins.top, bottom: p.margins.bottom },
            },
            grid: v::GridView {
                columns: l.grid.columns,
                rows: l.grid.rows,
                spacing_x: l.grid.spacing_x,
                spacing_y: l.grid.spacing_y,
                keep_square: l.grid.keep_square,
            },
            spacing: l.spacing,
            cells: l.cells.iter().map(|c| v::Cell { id: c.id, page: c.page, rect: rect(c.rect), photo: c.photo.map(photo) }).collect(),
        },
        image: v::ImageView {
            zoom_to_fill: im.zoom_to_fill,
            rotate_to_fit: im.rotate_to_fit,
            border_enabled: im.border_enabled,
            border_width: im.border_width,
            border_color: im.border_color,
            stroke_enabled: im.stroke_enabled,
            stroke_width_pt: im.stroke_width_pt,
            stroke_color: im.stroke_color,
        },
        page: v::PageView {
            background: st.page.background,
            page_numbers: st.page.page_numbers,
            page_info: st.page.page_info,
            crop_marks: st.page.crop_marks,
        },
        guides: v::GuidesView {
            show_rulers: g.show_rulers,
            units: read_unit(g.units),
            snap: read_snap(g.snap),
            grid_size: g.grid_size,
            show_margins: g.show_margins,
            show_bleed: g.show_bleed,
            show_page_grid: g.show_page_grid,
            show_cells: g.show_cells,
            show_dimensions: g.show_dimensions,
        },
        job: v::JobView {
            ppi: st.job.ppi,
            color: v::ColorView {
                profile: match &c.profile {
                    PrintProfile::Managed { space } => v::Profile::Managed { space: read_managedspace(*space) },
                    PrintProfile::Icc { path } => {
                        v::Profile::Icc { label: path.file_stem().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned()) }
                    }
                },
                intent: read_intent(c.intent),
                black_point_compensation: c.black_point_compensation,
                brightness: c.brightness,
                contrast: c.contrast,
                sharpen: read_sharpen(c.sharpen),
                media: read_media(c.media),
                sixteen_bit: c.sixteen_bit,
            },
        },
        photos: super::printing::count(s),
        pages,
        first: super::printing::first(s).map(|p| photo(p.0)),
        active: s.active().map(|p| photo(p.0)),
        page_size: l.page_size().ok().map(|(w, h)| [w, h]),
        printable: l.printable().ok().map(rect),
        paper_choice: canonical_paper(&p.paper).into(),
        papers: layout::paper_names().collect(),
        grid: super::printing::grid(s, l, page.min(pages.saturating_sub(1))).into_iter().map(|(r, p)| (rect(r), p.map(|p| photo(p.0)))).collect(),
        overlaps: l.has_overlaps(),
        page_options: compose::has_page_options(l.style),
        mark_ink: compose::mark_ink(st.page.background),
        page_info: compose::page_info_text(st),
        limits: v::Limits {
            max_grid: layout::MAX_GRID,
            min_page: layout::MIN_PAGE_IN,
            max_page: layout::MAX_PAGE_IN,
            min_cell: layout::MIN_CELL_IN,
            max_margin: layout::MAX_MARGIN_IN,
            crop_mark: compose::CROP_MARK_IN,
            crop_gap: compose::CROP_MARK_GAP_IN,
            page_text_pt: compose::PAGE_TEXT_PT,
        },
    }
}
pub fn image(s: &Session, cache: &mut Cache, q: &v::ImageQuery) -> Option<v::Image> {
    cache.check(s, q.key).ok()?;
    if q.photo.is_some_and(|p| p.library != q.key.library || s.catalog.photo(lightcraft_engine::catalog::PhotoId(p.id)).is_none()) {
        return None;
    }
    super::printing::image(s, &s.print, q.photo.map(|p| lightcraft_engine::catalog::PhotoId(p.id)), q.size)
}
pub fn command(s: &Session, cache: &mut Cache, r: &v::Request) -> Result<(&'static str, Value), String> {
    use v::Operation as O;
    cache.check(s, r.key)?;
    Ok(match &r.operation {
        O::Change(c) => ("print.set", change(c)),
        O::AddCell { width, height } => ("print.cell.add", json!({"width":width,"height":height})),
        O::AutoLayout => ("print.layout.autoLayout", json!({})),
        O::NewPage => ("print.layout.newPage", json!({})),
        O::Clear => ("print.layout.clear", json!({})),
        O::Move { id, x, y, snap } => {
            let mut p = json!({"id":id,"x":x,"y":y});
            if let Some(t) = snap {
                p["snap"] = json!(true);
                p["threshold"] = json!(t)
            }
            ("print.cell.move", p)
        }
        O::Resize { id, width, height, snap } => {
            let mut p = json!({"id":id,"width":width,"height":height});
            if let Some(t) = snap {
                p["snap"] = json!(true);
                p["threshold"] = json!(t)
            }
            ("print.cell.resize", p)
        }
        O::Stack { id, order } => ("print.cell.stack", json!({"id":id,"order":write_stack(*order)})),
        O::Delete(id) => ("print.cell.delete", json!({"id":id})),
        O::Photo { id, photo } => {
            if photo.is_some_and(|p| p.library != r.key.library) {
                return Err("The photo belongs to another library".into());
            }
            ("print.cell.photo", json!({"id":id,"photo":photo.map(|p|p.id)}))
        }
        O::PickProfile | O::Template(_) => return Err("The platform request needs a chosen file or a template handler".into()),
    })
}
fn change(c: &v::Change) -> Value {
    use v::{Change as C, Flag as F, Number as N, Rgb as R};
    match c {
        C::Flag(F::ZoomFill, v) => json!({"image":{"zoomToFill":v}}),
        C::Flag(F::RotateFit, v) => json!({"image":{"rotateToFit":v}}),
        C::Flag(F::Border, v) => json!({"image":{"borderEnabled":v}}),
        C::Flag(F::Stroke, v) => json!({"image":{"strokeEnabled":v}}),
        C::Flag(F::PageNumbers, v) => json!({"page":{"pageNumbers":v}}),
        C::Flag(F::PageInfo, v) => json!({"page":{"pageInfo":v}}),
        C::Flag(F::CropMarks, v) => json!({"page":{"cropMarks":v}}),
        C::Flag(F::KeepSquare, v) => json!({"layout":{"grid":{"keepSquare":v}}}),
        C::Flag(F::Rulers, v) => json!({"guides":{"showRulers":v}}),
        C::Flag(F::Margins, v) => json!({"guides":{"showMargins":v}}),
        C::Flag(F::Bleed, v) => json!({"guides":{"showBleed":v}}),
        C::Flag(F::PageGrid, v) => json!({"guides":{"showPageGrid":v}}),
        C::Flag(F::Cells, v) => json!({"guides":{"showCells":v}}),
        C::Flag(F::Dimensions, v) => json!({"guides":{"showDimensions":v}}),
        C::Flag(F::Bpc, v) => json!({"job":{"color":{"blackPointCompensation":v}}}),
        C::Flag(F::SixteenBit, v) => json!({"job":{"color":{"sixteenBit":v}}}),
        C::Number(N::BorderWidth, v) => json!({"image":{"borderWidth":v}}),
        C::Number(N::StrokeWidth, v) => json!({"image":{"strokeWidthPt":v}}),
        C::Number(N::SpacingX, v) => json!({"layout":{"grid":{"spacingX":v}}}),
        C::Number(N::SpacingY, v) => json!({"layout":{"grid":{"spacingY":v}}}),
        C::Number(N::Gap, v) => json!({"layout":{"spacing":v}}),
        C::Number(N::GridSize, v) => json!({"guides":{"gridSize":v}}),
        C::Number(N::CustomWidth, v) => json!({"layout":{"page":{"customWidth":v}}}),
        C::Number(N::CustomHeight, v) => json!({"layout":{"page":{"customHeight":v}}}),
        C::Number(N::MarginLeft, v) => json!({"layout":{"page":{"margins":{"left":v}}}}),
        C::Number(N::MarginRight, v) => json!({"layout":{"page":{"margins":{"right":v}}}}),
        C::Number(N::MarginTop, v) => json!({"layout":{"page":{"margins":{"top":v}}}}),
        C::Number(N::MarginBottom, v) => json!({"layout":{"page":{"margins":{"bottom":v}}}}),
        C::Number(N::Ppi, v) => json!({"job":{"ppi":v}}),
        C::Number(N::Brightness, v) => json!({"job":{"color":{"brightness":v}}}),
        C::Number(N::Contrast, v) => json!({"job":{"color":{"contrast":v}}}),
        C::Rgb(R::Border, v) => json!({"image":{"borderColor":v}}),
        C::Rgb(R::Stroke, v) => json!({"image":{"strokeColor":v}}),
        C::Rgb(R::Background, v) => json!({"page":{"background":v}}),
        C::Style(v) => json!({"layout":{"style":write_style(*v)}}),
        C::Unit(v) => json!({"guides":{"units":write_unit(*v)}}),
        C::Snap(v) => json!({"guides":{"snap":write_snap(*v)}}),
        C::Paper(v) => json!({"layout":{"page":{"paper":v}}}),
        C::Orientation(v) => json!({"layout":{"page":{"orientation":write_orientation(*v)}}}),
        C::Managed(v) => json!({"job":{"color":{"profile":{"kind":"managed","space":write_managedspace(*v)}}}}),
        C::ProfileFile(v) => json!({"job":{"color":{"profile":{"kind":"icc","path":v}}}}),
        C::Intent(v) => json!({"job":{"color":{"intent":write_intent(*v)}}}),
        C::Sharpen(v) => json!({"job":{"color":{"sharpen":write_sharpen(*v)}}}),
        C::Media(v) => json!({"job":{"color":{"media":write_media(*v)}}}),
        C::Grid { columns, rows } => json!({"layout":{"grid":{"columns":columns,"rows":rows}}}),
    }
}
pub fn result(v: &Value) -> v::ResultInfo {
    v::ResultInfo {
        cell: v["id"].as_u64().and_then(|v| u32::try_from(v).ok()),
        page: v.get("page").or_else(|| v["cell"].get("page")).and_then(Value::as_u64).map(|p| p as usize),
    }
}

pub fn replaces_document(id: &str, p: &Value) -> bool {
    matches!(id, "print.template.apply" | "print.layout.clear" | "edit.undo" | "edit.redo")
        || (id == "print.set" && p.get("layout").is_some_and(|l| l.get("style").is_some() || l.get("cells").is_some()))
}
pub fn canonical_paper(paper: &str) -> &str {
    lightcraft_engine::print::layout::paper_name(paper).unwrap_or("custom")
}
