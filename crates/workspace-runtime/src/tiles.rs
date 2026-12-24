//! One bounded decoded-tile cache and the current/previous-pass demand union for every map.
//! RGBA stays borrowed from the engine image; no additional pixel copy is made here.
use lightcraft_engine::{
    Session,
    map::{TileEvent, TileImage, TileKey, TileService, TileSource},
};
use lightcraft_workspace_api::map as v;
use std::{collections::HashMap, sync::Arc};
const PARENTS: u8 = 4;
#[derive(Default)]
pub struct Cache {
    library: u64,
    source: Option<(TileSource, bool)>,
    source_epoch: u64,
    serial: u64,
    frame: u64,
    this_frame: Vec<TileKey>,
    last_frame: Vec<TileKey>,
    images: HashMap<TileKey, (v::TileRef, Option<Arc<TileImage>>, u64)>,
}
impl Cache {
    fn roll(&mut self, pass: u64) {
        if self.frame != pass {
            self.last_frame = std::mem::take(&mut self.this_frame);
            self.frame = pass;
            // Only metadata for uploaded resources survives a pass. Unused arrival bytes expire.
            self.images.retain(|_, (_, image, _)| image.is_none());
        }
    }
    fn wanted(&self) -> Vec<TileKey> {
        let mut out = self.this_frame.clone();
        for k in &self.last_frame {
            if !out.contains(k) {
                out.push(*k)
            }
        }
        out
    }
    fn bind(&mut self, s: &Session) {
        let library = s.library_generation();
        // Compare the borrowed configuration before making a source key or cloning a custom URL.
        // This also runs when no map is visible, so stable frames must allocate nothing here.
        let source = s.map.source();
        let keyed = s.map.esri_key_set();
        if self.library != library || self.source.as_ref().is_none_or(|(old, key)| old != source || *key != keyed) {
            self.library = library;
            self.source = Some((source.clone(), keyed));
            self.source_epoch = self.source_epoch.wrapping_add(1);
            self.images.clear();
            self.this_frame.clear();
            self.last_frame.clear();
        }
    }
    fn image(&mut self, svc: &TileService, k: TileKey, pass: u64) -> Option<v::TileRef> {
        if let Some((r, _, used)) = self.images.get_mut(&k) {
            *used = pass;
            return Some(*r);
        }
        let img = svc.get(k)?;
        Some(self.insert(k, img, pass))
    }
    fn insert(&mut self, k: TileKey, img: Arc<TileImage>, pass: u64) -> v::TileRef {
        self.serial = self.serial.wrapping_add(1);
        let r = v::TileRef { library: self.library, source: self.source_epoch, serial: self.serial, tile: [u32::from(k.z), k.x, k.y] };
        self.images.insert(k, (r, Some(img), pass));
        r
    }
    pub fn pixels(&self, r: v::TileRef) -> Option<v::TilePixels<'_>> {
        if r.library != self.library || r.source != self.source_epoch {
            return None;
        }
        let k = TileKey::new(u8::try_from(r.tile[0]).ok()?, r.tile[1], r.tile[2])?;
        let (seen, img, _) = self.images.get(&k)?;
        let img = img.as_ref()?;
        if *seen != r {
            return None;
        }
        let size = [usize::try_from(img.width).ok()?, usize::try_from(img.height).ok()?];
        (size[0].checked_mul(size[1]).and_then(|n| n.checked_mul(4)) == Some(img.rgba.len())).then_some(v::TilePixels { size, rgba: &img.rgba })
    }
    /// The host has uploaded this exact version. The engine/service remains the pixel owner.
    pub fn uploaded(&mut self, r: v::TileRef) {
        if let Some(k) = TileKey::new(r.tile[0] as u8, r.tile[1], r.tile[2])
            && let Some((seen, image, _)) = self.images.get_mut(&k)
            && *seen == r
        {
            *image = None;
        }
    }
    /// A window resource was evicted or could not be uploaded; its metadata must not promise it.
    pub fn release(&mut self, r: v::TileRef) {
        if let Some(k) = TileKey::new(r.tile[0] as u8, r.tile[1], r.tile[2])
            && self.images.get(&k).is_some_and(|(seen, _, _)| *seen == r)
        {
            self.images.remove(&k);
        }
    }
    pub fn plan(&mut self, s: &mut Session, pass: u64, current: v::View, ring: u32) -> v::TilePlan {
        self.bind(s);
        let source = s.map.effective_source();
        let mut out = v::TilePlan { status: v::TileStatus::Online, tiles: Vec::new(), repaint_ms: None };
        if source.is_offline() {
            out.status = v::TileStatus::Offline;
            return out;
        }
        let Some(svc) = s.map_tiles() else {
            out.status = v::TileStatus::Offline;
            return out;
        };
        if cfg!(target_arch = "wasm32") && !svc.can_load() {
            out.status = v::TileStatus::Unsupported;
            return out;
        }
        self.roll(pass);
        let events = svc.poll();
        for e in &events {
            if let TileEvent::Ready { key, image, .. } = e {
                self.insert(*key, image.clone(), pass);
            }
        }
        let view = crate::map_view::viewport(current);
        for k in view.tile_keys(source.max_zoom(), ring.min(1)) {
            if !self.this_frame.contains(&k) {
                self.this_frame.push(k)
            }
        }
        svc.want(&self.wanted());
        let mut incomplete = false;
        for vt in view.tiles(source.max_zoom()) {
            if vt.rect.x1 < 0. || vt.rect.y1 < 0. || vt.rect.x0 > view.width || vt.rect.y0 > view.height {
                continue;
            }
            let rect = [vt.rect.x0 as f32, vt.rect.y0 as f32, vt.rect.x1 as f32, vt.rect.y1 as f32];
            let mut tile = v::Tile { image: self.image(svc, vt.key, pass), rect, uv: [0., 0., 1., 1.], parent: false };
            if tile.image.is_none() {
                incomplete = true;
                for d in 1..=PARENTS.min(vt.key.z) {
                    let Some(pk) = TileKey::new(vt.key.z - d, vt.key.x >> d, vt.key.y >> d) else { continue };
                    let Some(id) = self.image(svc, pk, pass) else { continue };
                    let n = f32::from(1u16 << d);
                    let (x, y) = ((vt.key.x - (pk.x << d)) as f32 / n, (vt.key.y - (pk.y << d)) as f32 / n);
                    tile.image = Some(id);
                    tile.uv = [x, y, x + 1. / n, y + 1. / n];
                    tile.parent = true;
                    break;
                }
            }
            out.tiles.push(tile);
        }
        if !events.is_empty() {
            out.repaint_ms = Some(0)
        } else if incomplete || !svc.is_idle() {
            out.repaint_ms = Some(100)
        }
        out
    }
    pub fn end_frame(&mut self, s: &Session, pass: u64) {
        self.bind(s);
        if self.frame == pass {
            return;
        }
        self.roll(pass);
        if let Some(svc) = s.map.service() {
            svc.want(&self.wanted())
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uploaded_tile_identity_survives_without_retaining_another_pixel_cache() {
        let mut cache = Cache::default();
        let session = Session::new();
        cache.bind(&session);
        let key = TileKey::new(1, 0, 0).unwrap();
        let image = Arc::new(TileImage { width: 1, height: 1, rgba: vec![10, 120, 200, 255] });
        let weak = Arc::downgrade(&image);
        let pointer = image.rgba.as_ptr();
        let reference = cache.insert(key, image, 1);
        assert_eq!(cache.pixels(reference).unwrap().rgba.as_ptr(), pointer);
        cache.uploaded(reference);
        assert!(weak.upgrade().is_none(), "upload drops the adapter's additional pixel owner");
        cache.roll(2);
        assert!(cache.images.contains_key(&key));
        let new_image = Arc::new(TileImage { width: 1, height: 1, rgba: vec![20, 80, 180, 255] });
        let replacement = cache.insert(key, new_image, 2);
        assert_ne!(reference, replacement);
        assert!(cache.pixels(reference).is_none());
        cache.release(reference);
        assert!(cache.pixels(replacement).is_some());
        cache.bind(&Session::new());
        assert!(cache.pixels(replacement).is_none());
    }

    #[test]
    fn a_reconfigured_tile_source_cannot_reuse_the_previous_servers_image() {
        let mut session = Session::new();
        let source = |host: &str| {
            TileSource::custom(Some("synthetic"), &format!("https://{host}.example/{{z}}/{{x}}/{{y}}.png"), Some("Synthetic"), None).unwrap()
        };
        session.map.choose(source("first")).unwrap();
        let mut cache = Cache::default();
        cache.bind(&session);
        let key = TileKey::new(1, 0, 0).unwrap();
        let old = cache.insert(key, Arc::new(TileImage { width: 1, height: 1, rgba: vec![10, 120, 200, 255] }), 1);
        cache.bind(&session);
        assert!(cache.pixels(old).is_some(), "unchanged sources retain their exact image identity");
        session.map.choose(source("second")).unwrap();
        cache.bind(&session);
        assert!(cache.pixels(old).is_none(), "a repeated source name must not bind the old server's image");
        let next = cache.insert(key, Arc::new(TileImage { width: 1, height: 1, rgba: vec![20, 80, 180, 255] }), 2);
        assert_ne!(old.source, next.source);
        assert!(cache.pixels(next).is_some());
    }

    #[test]
    fn the_wanted_tiles_are_this_frame_and_the_last() {
        let k = |x| TileKey::new(5, x, 1).unwrap();
        let mut s = Cache::default();
        s.roll(1);
        s.this_frame = vec![k(1), k(2)];
        s.roll(2);
        s.this_frame.push(k(3));
        assert_eq!(s.wanted(), vec![k(3), k(1), k(2)]);
        s.roll(3);
        assert_eq!(s.wanted(), vec![k(3)]);
        s.roll(4);
        assert!(s.wanted().is_empty());
    }
}
