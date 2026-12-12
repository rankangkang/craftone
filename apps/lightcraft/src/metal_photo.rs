//! A single in-flight high-depth render. The 8-bit preview and its histogram
//! stay available whenever the native layer cannot show this exact edit.
use eframe::egui;
use lightcraft_engine::{
    RenderJob,
    pipeline::{DeepSamples, OutputSpace},
};
use lightcraft_ui_egui::{
    LightcraftApp,
    precision::{Mode, Target},
};
use lightcraft_wincolor::apple::{Canvas, Format, Pixels};
use raw_window_handle::HasWindowHandle;
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

#[derive(PartialEq)]
struct Key {
    photo: u64,
    generation: u64,
    source: Option<String>,
    edit: u64,
    headroom: u32,
    mode: Mode,
}

type Response = (Key, Result<Pixels, String>);

#[derive(Default)]
pub(crate) struct Presenter {
    surface: Option<Canvas>,
    uploaded: Option<Key>,
    pending: Option<Receiver<Response>>,
    failure: Option<(Key, String)>,
    notice: Option<String>,
}

fn render(job: RenderJob, mode: Mode, headroom: f32) -> Result<Pixels, String> {
    let result = job.run().rendered?;
    let deep = result.deep.ok_or("No high-depth rendition was returned")?;
    if deep.space != OutputSpace::DisplayP3 {
        return Err("The preview is outside the requested display space".into());
    }
    match (mode, deep.samples) {
        (Mode::Hdr, DeepSamples::F32(rgb)) => Pixels::extended(deep.width, deep.height, &rgb, headroom),
        (Mode::P3, DeepSamples::U16(rgb)) => Pixels::p3(deep.width, deep.height, &rgb),
        _ => Err("The preview sample format does not match the native surface"),
    }
    .map_err(str::to_owned)
}

impl Presenter {
    fn draw(&mut self, app: &mut LightcraftApp, frame: &eframe::Frame, ctx: &egui::Context, target: Target) -> Result<bool, String> {
        let mode = app.precision.requested;
        let job = target.job(&mut app.session, mode).ok_or("This image area is unavailable in high precision")?;
        if mode == Mode::Hdr && !job.settings.hdr.enabled {
            return Err("Enable HDR editing for this photo to use HDR display".into());
        }
        let format = if mode == Mode::Hdr { Format::Extended } else { Format::DisplayP3 };
        if self.surface.as_ref().is_none_or(|s| s.format() != format) {
            self.uploaded = None;
            self.failure = None;
            self.surface = Some(Canvas::attach(frame.window_handle().map_err(|_| "No native window")?, format)?);
        }
        let surface = self.surface.as_ref().ok_or("No native display layer")?;
        // Screen brightness, display selection and available headroom can
        // change outside the app. Round down to avoid chasing tiny changes.
        let h = if mode == Mode::Hdr {
            ctx.request_repaint_after(Duration::from_secs(1));
            let h = (surface.headroom()? * 64.0).floor() / 64.0;
            app.precision.headroom = Some(h);
            h
        } else {
            1.0
        };
        let key = Key {
            photo: target.photo.0,
            generation: job.cache_generation,
            source: job.source_key.map(|s| s.to_string()),
            edit: job.key,
            headroom: h.to_bits(),
            mode,
        };
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok((done, result)) => {
                    self.pending = None;
                    if done == key {
                        match result.and_then(|pixels| surface.upload(&pixels).map_err(str::to_owned)) {
                            Ok(()) => {
                                self.uploaded = Some(done);
                                self.failure = None;
                            }
                            Err(e) => self.failure = Some((done, e)),
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.pending = None;
                    return Err("Display worker stopped".into());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if self.uploaded.as_ref() == Some(&key) {
            surface.position(target.rect)?;
            return Ok(true);
        }
        if let Some((failed, why)) = &self.failure
            && *failed == key
        {
            return Err(why.clone());
        }
        if self.pending.is_none() {
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            std::thread::Builder::new()
                .name("photo-display".into())
                .spawn(move || {
                    let result = render(job, mode, h);
                    let _ = tx.send((key, result));
                    ctx.request_repaint();
                })
                .map_err(|e| e.to_string())?;
            self.pending = Some(rx);
        }
        Ok(false)
    }

    pub fn update(&mut self, app: &mut LightcraftApp, frame: &eframe::Frame, ctx: &egui::Context) {
        let target = app.precision.target.take();
        app.precision.presented = Mode::Standard;
        app.precision.headroom = None;
        if app.precision.requested == Mode::Standard {
            self.surface = None;
            self.uploaded = None;
            self.failure = None;
            self.notice = None;
            app.precision.reason = None;
            return;
        }
        let result = if let Some(target) = target.filter(|_| app.ui.dialog.is_none() && !egui::Popup::is_any_open(ctx)) {
            self.draw(app, frame, ctx, target)
        } else {
            if let Some(s) = &self.surface {
                s.hide();
            }
            app.precision.reason = Some("Waiting for an unobstructed single-photo view".into());
            return;
        };
        if !matches!(result, Ok(true))
            && let Some(s) = &self.surface
        {
            s.hide();
        }
        match result {
            Ok(true) => {
                app.precision.presented = app.precision.requested;
                app.precision.reason = None;
                self.notice = None;
            }
            Ok(false) => app.precision.reason = Some("Rendering the high-precision preview".into()),
            Err(e) => {
                if self.notice.as_ref() != Some(&e) {
                    app.toast(ctx, lightcraft_ui_egui::i18n::tr(&e).to_owned());
                    self.notice = Some(e.clone());
                }
                app.precision.reason = Some(e);
            }
        }
    }
}
