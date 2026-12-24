use super::{Sheet, fmt_len};
use crate::theme::Tokens;
use egui::epaint::Shape;
use egui::layers::ShapeIdx;
use egui::{Align2, Color32, FontId, Painter, Rect, Stroke, StrokeKind, pos2, vec2};
use lightcraft_workspace_api::{
    PhotoRef,
    printing::{Image, ImageQuery, ImageView, PageView, Rect as Inches, View},
};
pub struct Picture {
    pub query: ImageQuery,
    painter: Painter,
    clip: Painter,
    slots: [ShapeIdx; 5],
    cell: Rect,
    avail: Rect,
    border: f32,
    style: ImageView,
    scale: f32,
    dimensions: Option<String>,
    font: FontId,
}
impl Picture {
    pub(super) fn reserve(p: &Painter, t: &Tokens, st: &View, cell: Rect, photo: Option<PhotoRef>, scale: f32, inches: Inches) -> Option<Self> {
        let im = st.image;
        if st.guides.show_cells {
            p.rect_stroke(cell, 0.0, Stroke::new(1.0, Color32::from_rgba_unmultiplied(120, 150, 190, 150)), StrokeKind::Inside);
        }
        let border = if st.layout.style.is_package() && im.border_enabled {
            (im.border_width as f32 * scale).min(cell.width().min(cell.height()).max(2.0) / 2.0 - 1.0).max(0.0)
        } else {
            0.0
        };
        let avail = cell.shrink(border);
        if avail.width() < 1.0 || avail.height() < 1.0 {
            return None;
        }
        let clip = p.with_clip_rect(avail.intersect(p.clip_rect()));
        let slots = [p.add(Shape::Noop), clip.add(Shape::Noop), p.add(Shape::Noop), p.add(Shape::Noop), p.add(Shape::Noop)];
        Some(Self {
            query: ImageQuery { key: st.key, photo, size: avail.size().into() },
            painter: p.clone(),
            clip,
            slots,
            cell,
            avail,
            border,
            style: im,
            scale,
            dimensions: st.guides.show_dimensions.then(|| format!("{} × {}", fmt_len(inches.w, st.guides.units), fmt_len(inches.h, st.guides.units))),
            font: t.font(10.0),
        })
    }
    pub fn resolve(&self, image: Option<&Image>, texture: Option<egui::TextureId>) -> Option<Rect> {
        let image = image?;
        let shown = Rect::from_center_size(self.avail.center(), image.size.into());
        let visible = shown.intersect(self.avail);
        let p = &self.painter;
        let im = self.style;
        if self.border > 0.0 {
            let c = im.border_color;
            p.set(self.slots[0], Shape::rect_filled(visible.expand(self.border).intersect(self.cell), 0.0, Color32::from_rgb(c[0], c[1], c[2])));
        }
        let shape = match texture {
            Some(id) => {
                let mut mesh = egui::Mesh::with_texture(id);
                let uv = if image.rotated {
                    [pos2(0., 1.), pos2(0., 0.), pos2(1., 0.), pos2(1., 1.)]
                } else {
                    [pos2(0., 0.), pos2(1., 0.), pos2(1., 1.), pos2(0., 1.)]
                };
                for (pos, uv) in [shown.left_top(), shown.right_top(), shown.right_bottom(), shown.left_bottom()].into_iter().zip(uv) {
                    mesh.vertices.push(egui::epaint::Vertex { pos, uv, color: Color32::WHITE });
                }
                mesh.indices.extend([0, 1, 2, 0, 2, 3]);
                Shape::mesh(mesh)
            }
            None => Shape::rect_filled(shown, 0.0, if self.query.photo.is_some() { Color32::from_gray(52) } else { Color32::from_gray(200) }),
        };
        self.clip.set(self.slots[1], shape);
        if im.stroke_enabled && im.stroke_width_pt > 0.0 {
            let w = (im.stroke_width_pt as f32 / 72.0 * self.scale).max(1.0).min(visible.width().min(visible.height()) / 2.0);
            let c = im.stroke_color;
            p.set(self.slots[2], Shape::rect_stroke(visible, 0.0, Stroke::new(w, Color32::from_rgb(c[0], c[1], c[2])), StrokeKind::Inside));
        }
        if let Some(text) = &self.dimensions {
            let galley = p.layout_no_wrap(text.clone(), self.font.clone(), Color32::WHITE);
            let at = pos2(self.cell.center().x - galley.size().x / 2.0, self.cell.bottom() - galley.size().y - 3.0);
            p.set(self.slots[3], Shape::rect_filled(Rect::from_min_size(at, galley.size()).expand(2.0), 2.0, Color32::from_black_alpha(160)));
            p.set(self.slots[4], Shape::galley(at, galley, Color32::WHITE));
        }
        Some(visible)
    }
}
pub(super) enum OverlayPhotos {
    Pictures(std::ops::Range<usize>),
    Cells(Vec<Rect>),
}
pub struct Overlay {
    painter: Painter,
    slot: ShapeIdx,
    photos: OverlayPhotos,
    page: PageView,
    page_rect: Rect,
    area: Option<Rect>,
    ink: Color32,
    crop_len: f32,
    crop_gap: f32,
    font: FontId,
    page_options: bool,
    page_info: String,
    number: usize,
}
impl Overlay {
    pub(super) fn reserve(p: &Painter, st: &View, sheet: &Sheet, number: usize, photos: OverlayPhotos) -> Self {
        let c = st.mark_ink;
        Self {
            painter: p.clone(),
            slot: p.add(Shape::Noop),
            photos,
            page: st.page,
            page_rect: sheet.page,
            area: st.printable.map(|r| sheet.rect(&r)),
            ink: Color32::from_rgb(c[0], c[1], c[2]),
            crop_len: st.limits.crop_mark as f32 * sheet.scale,
            crop_gap: st.limits.crop_gap as f32 * sheet.scale,
            font: FontId::proportional((st.limits.page_text_pt as f32 / 72.0 * sheet.scale).max(4.0)),
            page_options: st.page_options,
            page_info: st.page_info.clone(),
            number,
        }
    }
    pub fn resolve(&self, resolved: &[Option<Rect>]) {
        let photos = match &self.photos {
            OverlayPhotos::Cells(c) => c.clone(),
            OverlayPhotos::Pictures(range) => resolved.get(range.clone()).unwrap_or_default().iter().flatten().copied().collect(),
        };
        let mut shapes = Vec::new();
        if self.page.crop_marks {
            let (len, gap) = (self.crop_len, self.crop_gap);
            let stroke = Stroke::new(1.0, self.ink);
            for r in photos {
                for (corner, dx, dy) in [(r.left_top(), -1., -1.), (r.right_top(), 1., -1.), (r.left_bottom(), -1., 1.), (r.right_bottom(), 1., 1.)] {
                    shapes.push(Shape::line_segment([corner + vec2(dx * gap, 0.), corner + vec2(dx * (gap + len), 0.)], stroke));
                    shapes.push(Shape::line_segment([corner + vec2(0., dy * gap), corner + vec2(0., dy * (gap + len))], stroke));
                }
            }
        }
        if self.page_options
            && let Some(area) = self.area
        {
            let y = (area.bottom() + self.page_rect.bottom()) / 2.0;
            let text = |at, align: Align2, text: String| {
                let galley = self.painter.layout_no_wrap(text, self.font.clone(), self.ink);
                let rect = align.anchor_size(at, galley.size());
                Shape::galley(rect.min, galley, self.ink)
            };
            if self.page.page_numbers {
                shapes.push(text(pos2(area.right(), y), Align2::RIGHT_CENTER, self.number.to_string()));
            }
            if self.page.page_info {
                shapes.push(text(pos2(area.left(), y), Align2::LEFT_CENTER, self.page_info.clone()));
            }
        }
        self.painter.set(self.slot, Shape::Vec(shapes));
    }
}
