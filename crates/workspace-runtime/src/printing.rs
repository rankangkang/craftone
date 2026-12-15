//! The preview keeps just one page, even for a selection larger than
//! the print limit. The output job still validates and composes all pages.
use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    export::ExportOptions,
    print::{
        MAX_JOB_PAGES, compose,
        layout::{Layout, Rect},
        template::PrintSettings,
    },
};
use lightcraft_workspace_api::printing::Image;

fn targets(s: &Session) -> &[PhotoId] {
    if s.selection.ids.is_empty() { s.selection.active.as_slice() } else { &s.selection.ids }
}
pub fn count(s: &Session) -> usize {
    targets(s).len()
}
pub fn first(s: &Session) -> Option<PhotoId> {
    targets(s).first().copied()
}
pub fn grid(s: &Session, layout: &Layout, page: usize) -> Vec<(Rect, Option<PhotoId>)> {
    let ids = targets(s);
    let rects = layout.grid_rects().unwrap_or_default();
    let offset = page.saturating_mul(rects.len());
    if ids.len() > compose::MAX_PHOTOS || layout.page_count(ids.len()) > MAX_JOB_PAGES || offset >= ids.len() {
        return rects.into_iter().map(|r| (r, None)).collect();
    }
    rects.into_iter().zip(ids[offset..].iter().copied().map(Some)).collect()
}

pub fn image(s: &Session, st: &PrintSettings, photo: Option<PhotoId>, size: [f32; 2]) -> Option<Image> {
    let im = &st.image;
    // the photo's shape: its cropped size, or 3:2 for a placeholder
    let (nw, nh) = photo.and_then(|id| s.catalog.photo(id)).map_or((3.0, 2.0), |p| {
        let (w, h) = lightcraft_engine::export::output_size(p, &ExportOptions::default());
        (w as f64, h as f64)
    });
    let scale = 8.0; // sub-point resolution for the rounding in `place`
    let aw = (f64::from(size[0]) * scale).round() as usize;
    let ah = (f64::from(size[1]) * scale).round() as usize;
    let p = compose::place(nw, nh, aw, ah, im.zoom_to_fill, im.rotate_to_fit)?;

    Some(Image { size: [p.w as f32 / scale as f32, p.h as f32 / scale as f32], rotated: p.rotated })
}
