//! Window texture assembly for runtime tile plans and independent map painting.
use egui::{Painter, Rect, TextureHandle, TextureOptions};
use lightcraft_engine::Session;
use lightcraft_geom::LatLon;
use lightcraft_workspace_api::map as v;
pub use lightcraft_workspace_api::map::TilesDrawn as Drawn;
pub use lightcraft_workspace_ui::tiles::MAP_GREY;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};
pub const TEXTURE_CAP: usize = 256;
#[derive(Default)]
pub(crate) struct Store {
    runtime: lightcraft_workspace_runtime::tiles::Cache,
    textures: HashMap<v::TileRef, (TextureHandle, u64)>,
}
fn store(ctx: &egui::Context) -> Arc<Mutex<Store>> {
    let id = egui::Id::unique("lightcraft-map-tiles");
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Store>>>(id).clone())
}
pub fn draw(session: &mut Session, painter: &Painter, rect: Rect, center: LatLon, zoom: f64, ring: u32) -> Drawn {
    let ctx = painter.ctx();
    let pass = ctx.cumulative_pass_nr();
    let shared = store(ctx);
    let mut guard = shared.lock().unwrap_or_else(PoisonError::into_inner);
    let Store { runtime, textures } = &mut *guard;
    let view = v::View { center: [center.lat, center.lon], zoom, size: [f64::from(rect.width()), f64::from(rect.height())] };
    let plan = runtime.plan(session, pass, view, ring);
    let resolved: Vec<_> = plan
        .tiles
        .iter()
        .map(|t| {
            let key = t.image?;
            if let Some((tex, used)) = textures.get_mut(&key) {
                *used = pass;
                return Some(tex.id());
            }
            let image = runtime.pixels(key)?;
            let pixels = egui::ColorImage::from_rgba_unmultiplied(image.size, image.rgba);
            let tex =
                ctx.load_texture(format!("map-tile-{}-{}-{}-{}", key.source, key.tile[0], key.tile[1], key.tile[2]), pixels, TextureOptions::LINEAR);
            let id = tex.id();
            textures.insert(key, (tex, pass));
            runtime.uploaded(key);
            Some(id)
        })
        .collect();
    if textures.len() > TEXTURE_CAP {
        let mut old: Vec<_> = textures.iter().filter(|(_, (_, used))| *used != pass).map(|(k, (_, used))| (*used, *k)).collect();
        old.sort_by_key(|(used, _)| *used);
        let excess = textures.len() - TEXTURE_CAP;
        for (_, k) in old.into_iter().take(excess) {
            textures.remove(&k);
            runtime.release(k);
        }
    }
    let labels = super::map_labels(ctx);
    let drawn = lightcraft_workspace_ui::tiles::draw(painter, rect, &plan, &resolved, &labels);
    if let Some(ms) = plan.repaint_ms {
        if ms == 0 { ctx.request_repaint() } else { ctx.request_repaint_after(std::time::Duration::from_millis(ms)) }
    }
    drawn
}
pub fn end_frame(session: &Session, ctx: &egui::Context) {
    store(ctx).lock().unwrap_or_else(PoisonError::into_inner).runtime.end_frame(session, ctx.cumulative_pass_nr());
}
pub fn texture_count(ctx: &egui::Context) -> usize {
    store(ctx).lock().unwrap_or_else(PoisonError::into_inner).textures.len()
}
