//! Linked native-pixel inspection. Map the viewport center through the
//! registration, then copy pixels without resizing either pane.
use super::{MergeJob, err, render_preview};
use lightcraft_geom::{Homography, Orientation, Point};
use lightcraft_merge::{
    PanoResult, Projection,
    pano::{camera::Camera, finish::BoundaryMap},
};
use lightcraft_raster::Rgba8;

struct Surface {
    camera: Camera,
    projection: Projection,
    origin: (f64, f64),
    focal: f64,
    warp: BoundaryMap,
}

#[derive(Default)]
pub(super) struct Registration {
    pub h: Homography,
    surface: Option<Surface>,
}

impl Registration {
    pub fn panorama(&mut self, r: &PanoResult, i: usize) -> Result<(), String> {
        let camera = r.cameras.get(i).copied().flatten().ok_or("Selected frame was not used in the panorama")?;
        self.surface = Some(Surface { camera, projection: r.projection, origin: r.origin, focal: r.focal, warp: r.boundary.clone() });
        Ok(())
    }
}

pub struct Comparison {
    pub master: Rgba8,
    pub source: Rgba8,
    orientation: Orientation,
    registration: Registration,
}

impl Comparison {
    pub(super) fn load(job: &MergeJob, index: usize, master: Rgba8, registration: Registration) -> Result<Self, String> {
        let bytes = (job.read)(&job.sources[index].1)?;
        let mut f = lightcraft_merge::load_frame_with(&bytes, None, false, &crate::camera_preview::starting_colour_tags).map_err(err)?;
        if let Some(wb) = f.wb_multipliers {
            f.color.set_as_shot_multipliers(wb);
        }
        let dng = lightcraft_merge::write_linear_dng(
            &f.image,
            &f.color,
            f.orientation,
            &f.metadata,
            f.baseline_exposure,
            lightcraft_merge::DngSamples::Half,
            &f.lens,
        )
        .map_err(err)?;
        let edge = f.width().max(f.height());
        let orientation = f.orientation;
        drop(f);
        let source = render_preview(&dng, edge, false, None, None)?;
        Ok(Self { master, source, orientation, registration })
    }

    pub fn source_point(&self, center: [f64; 2]) -> Option<[f64; 2]> {
        let [mut x, mut y] = self.master_point(center);
        if let Some(p) = &self.registration.surface {
            let (u, v) = p.warp.original(x, y);
            (x, y) = p.camera.project(p.projection.inverse(u + p.origin.0, v + p.origin.1, p.focal))?;
        }
        let (sw, sh) = (self.source.width as f64, self.source.height as f64);
        let (x, y) = self.orientation.inverse().map(x, y, sw, sh);
        let q = self.registration.h.apply(Point::new(x, y));
        let (w, h) = if self.orientation.swaps_axes() { (sh, sw) } else { (sw, sh) };
        let (x, y) = self.orientation.map(q.x, q.y, w, h);
        ((0.0..sw).contains(&x) && (0.0..sh).contains(&y)).then_some([x, y])
    }

    fn master_point(&self, [u, v]: [f64; 2]) -> [f64; 2] {
        let at = |x: f64, n: usize| (x.clamp(0.0, 1.0) * n as f64).floor().min(n.saturating_sub(1) as f64) + 0.5;
        [at(u, self.master.width), at(v, self.master.height)]
    }

    /// The left pane contains source pixels, the right pane the result.
    /// Transparent pixels are outside the image or the selected camera.
    pub fn view(&self, center: [f64; 2], pane: [usize; 2]) -> Rgba8 {
        let [w, h] = pane.map(|n| n.clamp(1, 2048));
        let a = self.source_point(center);
        let b = self.master_point(center);
        Rgba8::from_fn(2 * w, h, |x, y| {
            let (image, p) = if x < w { (&self.source, a) } else { (&self.master, Some(b)) };
            let Some([u, v]) = p else { return [0; 4] };
            let x = (u as usize + x % w).checked_sub(w / 2);
            let y = (v as usize + y).checked_sub(h / 2);
            match x.zip(y) {
                Some((x, y)) if x < image.width && y < image.height => image.get(x, y),
                _ => [0; 4],
            }
        })
    }
}
