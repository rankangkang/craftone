//! The native layer receives only a settled, unobstructed single-photo view.
//! The regular preview stays underneath while the high-depth frame renders.
pub use lightcraft_workspace_api::DisplayMode as Mode;
pub use lightcraft_workspace_ui::preview::{Canvas, Target};
use serde_json::{Value, json};
pub fn status(canvas: &Canvas) -> Value {
    json!({"available":canvas.available,"requested":canvas.requested.name(),"presented":canvas.presented.name(),"headroom":canvas.headroom,"reason":canvas.reason})
}
pub fn toggle(canvas: &mut Canvas, mode: Mode, p: &Value) -> Result<Value, String> {
    let enabled = p.get("enabled").map(|v| v.as_bool().ok_or("Expected a boolean enabled value")).transpose()?;
    canvas.set_mode(mode, enabled)?;
    Ok(status(canvas))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_engine::Session;
    use lightcraft_workspace_api::{DisplayPixels, PhotoRef, PrecisionRequest};
    use lightcraft_workspace_runtime::preview::precision;

    fn request(s: &Session, mode: Mode, size: [usize; 2]) -> PrecisionRequest {
        let photo = PhotoRef { library: s.library_generation(), id: s.active().unwrap().0 };
        PrecisionRequest { photo, mode, size, origin: [0; 2], extent: size }
    }

    #[test]
    fn native_p3_requests_high_depth_and_keeps_hdr_opt_out_independent() {
        let mut s = Session::with_demo();
        let target = request(&s, Mode::P3, [320, 200]);
        let job = precision(&mut s, target).unwrap();
        let key = job.key();
        let image = job
            .render(|w, h, pixels| {
                let DisplayPixels::DisplayP3(v) = pixels else { panic!("missing encoded channels") };
                assert_eq!(v.len(), w * h * 3);
                assert!(v.iter().any(|c| !c.is_multiple_of(257)));
                Ok(())
            })
            .unwrap();
        assert!(image.accept(&mut s, key).is_some());
        let mut canvas = Canvas { available: true, hdr_disabled: true, ..Default::default() };
        toggle(&mut canvas, Mode::P3, &json!({"enabled":true})).unwrap();
        assert!(toggle(&mut canvas, Mode::Hdr, &json!({"enabled":true})).is_err());
        toggle(&mut canvas, Mode::Hdr, &json!({"enabled":false})).unwrap();
        assert_eq!(canvas.requested, Mode::P3);
        assert_eq!(canvas.presented, Mode::Standard);
    }

    #[test]
    fn hdr_target_delivers_linear_highlights_without_claiming_a_screen() {
        let mut s = Session::with_demo();
        s.execute("develop.hdr", &json!({"enabled":true,"maxEv":3.0})).unwrap();
        s.execute("develop.set", &json!({"control":"light.exposure","value":3.0})).unwrap();
        let target = request(&s, Mode::Hdr, [360, 240]);
        let job = precision(&mut s, target).unwrap();
        let key = job.key();
        let image = job
            .render(|w, h, pixels| {
                let DisplayPixels::ExtendedLinearP3(v) = pixels else { panic!("lost floating-point samples") };
                assert_eq!(v.len(), w * h * 3);
                assert!(v.iter().all(|c| c.is_finite()) && v.iter().any(|&c| c > 1.0));
                Ok(())
            })
            .unwrap();
        assert!(image.accept(&mut s, key).is_some());
        let mut canvas = Canvas::default();
        assert!(toggle(&mut canvas, Mode::Hdr, &json!({"enabled":true})).is_err());
        assert_eq!(canvas.presented, Mode::Standard);
    }
}
