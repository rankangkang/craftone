//! A single in-flight high-depth render. The 8-bit preview and its histogram
//! stay available whenever the native layer cannot show this exact edit.
use eframe::egui;
use lightcraft_ui_egui::{
    LightcraftApp,
    precision::{Mode, Target},
};
use lightcraft_wincolor::apple::{Canvas, Format, Pixels};
use lightcraft_workspace_api::DisplayPixels;
use lightcraft_workspace_runtime::preview::{PrecisionKey, Ready, precision};
use raw_window_handle::HasWindowHandle;
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

#[derive(PartialEq)]
struct Key {
    preview: PrecisionKey,
    headroom: u32,
}

type Response = (Key, Result<Ready<Pixels>, String>);

#[derive(Default)]
pub(crate) struct Presenter {
    surface: Option<Canvas>,
    uploaded: Option<Key>,
    pending: Option<Receiver<Response>>,
    failure: Option<(Key, String)>,
    notice: Option<String>,
}

impl Presenter {
    // Keep at most one worker, even across toggles. Do not leave a finished
    // upload buffer and its decoded source in the channel behind a hidden view.
    fn discard_finished(&mut self) {
        if self.pending.as_ref().is_some_and(|rx| !matches!(rx.try_recv(), Err(TryRecvError::Empty))) {
            self.pending = None;
        }
    }

    fn draw(&mut self, app: &mut LightcraftApp, frame: &eframe::Frame, ctx: &egui::Context, target: Target) -> Result<bool, String> {
        let mode = app.precision.requested;
        if mode != target.request.mode {
            return Ok(false);
        }
        let job = precision(&mut app.session, target.request)?;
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
        let key = Key { preview: job.key(), headroom: h.to_bits() };
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok((done, result)) => {
                    self.pending = None;
                    if done == key {
                        match result.and_then(|ready| {
                            let Some(pixels) = ready.accept(&mut app.session, key.preview) else { return Ok(false) };
                            surface.upload(&pixels).map_err(str::to_owned)?;
                            Ok(true)
                        }) {
                            Ok(false) => return Ok(false),
                            Ok(true) => {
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
                    let result = job.render(|width, height, pixels| {
                        match pixels {
                            DisplayPixels::ExtendedLinearP3(rgb) => Pixels::extended(width, height, rgb, h),
                            DisplayPixels::DisplayP3(rgb) => Pixels::p3(width, height, rgb),
                        }
                        .map_err(str::to_owned)
                    });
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
            self.discard_finished();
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
            self.discard_finished();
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
                // A display that lost HDR headroom can fail before draw() polls its worker.
                self.discard_finished();
                if self.notice.as_ref() != Some(&e) {
                    app.toast(ctx, lightcraft_ui_egui::i18n::tr(&e).to_owned());
                    self.notice = Some(e.clone());
                }
                app.precision.reason = Some(e);
            }
        }
    }
}
