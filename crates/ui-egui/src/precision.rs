//! The native layer receives only a settled, unobstructed single-photo view.
//! The regular preview stays underneath while the high-depth frame renders.
use lightcraft_engine::{
    RenderJob, Session,
    catalog::PhotoId,
    pipeline::{OutputDepth, OutputSpace, PixelWindow, Quality},
};
use serde_json::{Value, json};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Standard,
    Hdr,
    P3,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Hdr => "hdr",
            Self::P3 => "p3",
        }
    }
}

#[derive(Default)]
pub struct Canvas {
    pub available: bool,
    pub hdr_disabled: bool,
    pub requested: Mode,
    pub presented: Mode,
    pub headroom: Option<f32>,
    pub reason: Option<String>,
    pub target: Option<Target>,
}

pub struct Target {
    pub photo: PhotoId,
    pub rect: [f64; 4],
    pub size: [usize; 2],
    pub window: PixelWindow,
}

impl Target {
    pub fn job(&self, s: &mut Session, mode: Mode) -> Option<RenderJob> {
        let [w, h] = self.size;
        let mut job = if (w, h) == (self.window.w, self.window.h) {
            s.render_job(self.photo, w, h, false, true)?
        } else {
            s.region_job(self.photo, w, h, self.window, true)?
        };
        job.request.depth = match mode {
            Mode::Standard => return None,
            Mode::Hdr => OutputDepth::F32Hdr,
            Mode::P3 => OutputDepth::U16,
        };
        job.request.quality = Quality::Full;
        job.request.space = OutputSpace::DisplayP3;
        Some(job)
    }
}

impl Canvas {
    pub fn status(&self) -> Value {
        json!({"available":self.available,"requested":self.requested.name(),"presented":self.presented.name(),
            "headroom":self.headroom,"reason":self.reason})
    }

    pub fn toggle(&mut self, mode: Mode, p: &Value) -> Result<Value, String> {
        let on = p.get("enabled").map(|v| v.as_bool().ok_or("Expected a boolean enabled value")).transpose()?.unwrap_or(self.requested != mode);
        if !on && self.requested != mode {
            return Ok(self.status());
        }
        if on && mode == Mode::Hdr && self.hdr_disabled {
            return Err("HDR display is switched off".into());
        }
        if on && !self.available {
            return Err("Native high-precision display is unavailable in this window".into());
        }
        self.requested = if on { mode } else { Mode::Standard };
        self.presented = Mode::Standard;
        self.reason = on.then(|| "Waiting for the single-photo preview".into());
        self.headroom = None;
        Ok(self.status())
    }

    pub fn place(&mut self, photo: PhotoId, ctx: &egui::Context, image: egui::Rect, clip: egui::Rect) {
        let screen = ctx.content_rect();
        let area = image.intersect(clip).intersect(screen);
        let scale = ctx.pixels_per_point();
        if !area.is_positive() || !area.is_finite() || !image.is_finite() || !screen.is_positive() {
            return;
        }
        let size = |f: f32| (f * scale).round().max(1.0) as usize;
        let (w, h) = (size(image.width()), size(image.height()));
        if w.max(h) > 65536 || size(area.width()).max(size(area.height())) > 8192 {
            return;
        }
        let window = PixelWindow {
            x: ((area.left() - image.left()) * scale).round() as usize,
            y: ((area.top() - image.top()) * scale).round() as usize,
            w: size(area.width()),
            h: size(area.height()),
        }
        .clamped(w, h);
        let rect = [
            (area.left() - screen.left()) / screen.width(),
            (area.top() - screen.top()) / screen.height(),
            area.width() / screen.width(),
            area.height() / screen.height(),
        ]
        .map(f64::from);
        self.target = Some(Target { photo, rect, size: [w, h], window });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_engine::pipeline::DeepSamples;

    #[test]
    fn native_p3_requests_high_depth_and_keeps_hdr_opt_out_independent() {
        let mut s = Session::with_demo();
        let target =
            Target { photo: s.active().unwrap(), rect: [0.0, 0.0, 1.0, 1.0], size: [320, 200], window: PixelWindow { x: 0, y: 0, w: 320, h: 200 } };
        let image = target.job(&mut s, Mode::P3).unwrap().run().rendered.unwrap().deep.unwrap();
        let DeepSamples::U16(v) = image.samples else { panic!("missing encoded channels") };
        assert_eq!(image.space, OutputSpace::DisplayP3);
        assert!(v.iter().any(|c| !c.is_multiple_of(257)));
        let mut canvas = Canvas { available: true, hdr_disabled: true, ..Default::default() };
        canvas.toggle(Mode::P3, &json!({"enabled":true})).unwrap();
        assert!(canvas.toggle(Mode::Hdr, &json!({"enabled":true})).is_err());
        canvas.toggle(Mode::Hdr, &json!({"enabled":false})).unwrap();
        assert_eq!(canvas.requested, Mode::P3);
        assert_eq!(canvas.presented, Mode::Standard);
    }

    #[test]
    fn hdr_target_delivers_linear_highlights_without_claiming_a_screen() {
        let mut s = Session::with_demo();
        let id = s.active().unwrap();
        s.execute("develop.hdr", &json!({"enabled":true,"maxEv":3.0})).unwrap();
        s.execute("develop.set", &json!({"control":"light.exposure","value":3.0})).unwrap();
        let target = Target { photo: id, rect: [0.0, 0.0, 1.0, 1.0], size: [360, 240], window: PixelWindow { x: 0, y: 0, w: 360, h: 240 } };
        let image = target.job(&mut s, Mode::Hdr).unwrap().run().rendered.unwrap().deep.unwrap();
        let DeepSamples::F32(v) = image.samples else { panic!("lost floating-point samples") };
        assert!(v.iter().all(|c| c.is_finite()) && v.iter().any(|&c| c > 1.0));
        let mut canvas = Canvas::default();
        assert!(canvas.toggle(Mode::Hdr, &json!({"enabled":true})).is_err());
        assert_eq!(canvas.presented, Mode::Standard);
    }
}
