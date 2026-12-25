use super::{LightcraftApp, SCREEN_PROFILE, theme};
#[cfg(not(target_arch = "wasm32"))]
use crate::services::PowerThermalState;

impl LightcraftApp {
    /// The system's appearance: the host's answer first, then egui's (none: unknown).
    pub fn system_theme(&self, ctx: &egui::Context) -> Option<egui::Theme> {
        self.services.system_theme.as_ref().and_then(|read| read(ctx)).or_else(|| ctx.system_theme())
    }

    /// Whether motion is reduced: the user's choice, else the system's Reduce Motion (off when unknown).
    pub fn reduce_motion(&self) -> bool {
        self.ui.settings.reduce_motion.unwrap_or(self.system_reduce_motion.unwrap_or(false))
    }

    /// Whether there is a system Reduce Motion to follow: a reader that has answered.
    pub(crate) fn system_reduce_motion_available(&self) -> bool {
        self.services.system_reduce_motion.is_some() && self.system_reduce_motion.is_some()
    }

    /// Read the system's Reduce Motion (`services.system_reduce_motion`) at most once a second.
    fn follow_system_reduce_motion(&mut self) {
        let now = self.tick_now();
        if self.system_reduce_motion_read.is_some_and(|t| (0.0..1.0).contains(&(now - t))) {
            return;
        }
        let Some(read) = self.services.system_reduce_motion.as_mut() else { return };
        self.system_reduce_motion_read = Some(now);
        self.system_reduce_motion = read();
    }

    /// Read Low Power Mode and thermal state (`services.system_power_thermal`) at most once a second.
    #[cfg(not(target_arch = "wasm32"))]
    fn follow_system_power_thermal(&mut self) {
        let now = self.tick_now();
        if self.system_power_thermal_read.is_some_and(|t| (0.0..1.0).contains(&(now - t))) {
            return;
        }
        let Some(read) = self.services.system_power_thermal.as_mut() else { return };
        self.system_power_thermal_read = Some(now);
        self.system_power_thermal = read();
    }

    /// Whether Low Power Mode or thermal pressure pauses automatic background preheating.
    pub(crate) fn preheat_paused_for_power_or_thermal(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.system_power_thermal.is_some_and(PowerThermalState::should_pause_preheat)
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }

    /// Restyle `ctx` when the theme the settings select (Appearance Mode, the dark and light
    /// themes, the system's appearance in Auto) is not the one it shows. A no-op otherwise.
    pub fn sync_theme(&mut self, ctx: &egui::Context) {
        self.follow_system_reduce_motion();
        #[cfg(not(target_arch = "wasm32"))]
        self.follow_system_power_thermal();
        crate::motion::sync(ctx, self.reduce_motion());
        let wanted = self.ui.settings.theme(self.system_theme(ctx));
        if theme::current(ctx) != Some(wanted) {
            theme::apply_kind(ctx, wanted);
        }
        if self.ui.workflow.is_some() {
            crate::workspace::material::sync_style(ctx, wanted);
        }
    }

    /// Back from an external editor: pick up the files it saved. Reads `i.focused`, which
    /// `run_logic` does not refresh, so it belongs to the UI phase.
    pub(crate) fn check_external_editor(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        if focused && !self.ui.was_focused && !self.ui.external_edits.is_empty() {
            let ids = self.ui.external_edits.clone();
            if let Ok(r) = self.runtime_mut().session_mut().execute("photo.reload", &serde_json::json!({"ids": ids})) {
                if r["reloaded"].as_array().is_some_and(|a| !a.is_empty()) {
                    self.toast(ctx, crate::i18n::tr("Updated the edits saved in the external editor"));
                }
                // only failures not reported yet; one that reads again is forgotten
                let failed = r["failed"].as_array().map(Vec::as_slice).unwrap_or_default();
                let new: Vec<_> = failed.iter().filter(|f| !f["id"].as_u64().is_some_and(|id| self.ui.external_failed.contains(&id))).collect();
                if let Some(first) = new.first() {
                    crate::reload::report_read_failures(self, ctx, new.len(), first["error"].as_str().unwrap_or_default());
                }
                self.ui.external_failed = failed.iter().filter_map(|f| f["id"].as_u64()).collect();
            }
        }
        self.ui.was_focused = focused;
    }

    /// Apply settings that act outside the UI state: GPU rendering and window full screen.
    pub(super) fn apply_settings(&mut self, ctx: &egui::Context) {
        if self.gpu_applied != Some(self.ui.settings.gpu) {
            self.gpu_applied = Some(self.ui.settings.gpu);
            let enabled = self.ui.settings.gpu;
            let _ = self.runtime_mut().session_mut().execute("app.gpu", &serde_json::json!({"enabled": enabled, "wait": false}));
            // GPU device + kernels off the UI thread, once the window is up and only when GPU
            // rendering is on: a broken driver must not keep the window from appearing (issue #136)
            if self.ui.settings.gpu {
                lightcraft_engine::gpu::warm_up();
            }
        }
        let mb = self.ui.settings.memory_mb;
        // automatic at startup: leave the engine's default alone
        if self.memory_applied != Some(mb) && (mb > 0 || self.memory_applied.is_some()) {
            // 0 = automatic: the default may be under the 64 MB an explicit budget needs
            let _ = self.runtime_mut().session_mut().execute("app.memoryBudget", &serde_json::json!({"mb": mb}));
        }
        self.memory_applied = Some(mb);
        let limit = self.ui.settings.hot_pixel_limit;
        if self.hot_pixels_applied != Some(limit) {
            self.hot_pixels_applied = Some(limit);
            // (a value the engine refuses, from a hand-edited file, leaves its limit as it was)
            let _ = self.runtime_mut().session_mut().execute("app.hotPixelLimit", &serde_json::json!({"percent": limit}));
        }
        // the monitor profile (Settings ▸ Display): previews follow it from the next frame
        if self.display_applied.as_ref() != Some(&self.ui.settings.display_profile) {
            let path = self.ui.settings.display_profile.clone();
            match lightcraft_engine::display::Display::load_opt(&path) {
                Ok(d) => {
                    self.renderer.set_display(d);
                    self.display_error = None;
                }
                Err(msg) => {
                    // a profile that can't be used: previews are sRGB, the setting is kept
                    self.renderer.set_display(None);
                    log::warn!("display profile: {msg}");
                    self.toast_error(ctx, format!("{}: {msg}", crate::i18n::tr("Display profile not used")));
                    self.display_error = Some(msg);
                }
            }
            self.display_applied = Some(path);
            // none chosen again: the screen's profile is read afresh
            self.screen_profile = None;
            self.screen_profile_read = None;
        }
        if self.ui.settings.display_profile.is_empty() {
            self.follow_screen_profile(ctx);
        }
        if let Some(fs) = ctx.input(|i| i.viewport().fullscreen) {
            self.window_is_fullscreen = fs;
        }
        if let Some(on) = self.ui.window_fullscreen.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
            self.window_is_fullscreen = on;
        }
    }

    /// While no display profile is chosen, show previews through the profile of the screen the
    /// window is on (`services.screen_profile`), read about once a second so moving the window to
    /// another screen is followed. Without the service (or a profile) the display is sRGB.
    fn follow_screen_profile(&mut self, ctx: &egui::Context) {
        if self.services.screen_profile.is_none() {
            return;
        }
        // an idle window draws no frames: wake up to read again, so a profile changed in Windows is followed
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        let now = self.tick_now();
        if self.screen_profile_read.is_some_and(|t| (0.0..1.0).contains(&(now - t))) {
            return;
        }
        self.screen_profile_read = Some(now);
        self.apply_screen_profile();
    }

    /// Read the screen's profile now and show previews through it (sRGB without one).
    pub(crate) fn apply_screen_profile(&mut self) {
        let Some(read) = self.services.screen_profile.as_mut() else { return };
        let icc = read();
        if icc == self.screen_profile {
            return;
        }
        let display = icc.as_deref().and_then(|bytes| match lightcraft_engine::display::Display::from_bytes(SCREEN_PROFILE, bytes) {
            Ok(d) => Some(std::sync::Arc::new(d)),
            Err(msg) => {
                // a profile we can't use: previews stay sRGB, as before #787
                log::warn!("screen profile: {msg}");
                None
            }
        });
        self.renderer.set_display(display);
        self.screen_profile = icc;
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    use serde_json::json;

    use crate::headless::Headless;
    use crate::render::Slot;
    use crate::state::{RightPanel, ViewMode};
    use crate::tests_fixtures::SyntheticLibrary;
    use crate::{LightcraftApp, PowerThermalState, Services};
    use lightcraft_engine::cmd::previews::PreviewBuild;
    use lightcraft_engine::{Selection, Session};

    fn app_with_power_thermal(session: Session, state: Rc<Cell<Option<PowerThermalState>>>) -> LightcraftApp {
        LightcraftApp::new(session, Services { png: None, system_power_thermal: Some(Box::new(move || state.get())), ..Default::default() })
    }

    #[test]
    fn low_power_or_thermal_pressure_pauses_preheat() {
        let cases = [
            (PowerThermalState::default(), false),
            (PowerThermalState { low_power: true, thermal_throttled: false }, true),
            (PowerThermalState { low_power: false, thermal_throttled: true }, true),
            (PowerThermalState { low_power: true, thermal_throttled: true }, true),
        ];
        for (state, paused) in cases {
            assert_eq!(state.should_pause_preheat(), paused, "{state:?}");
        }
    }

    #[test]
    fn power_thermal_state_is_polled_at_most_once_a_second() {
        let low_power = PowerThermalState { low_power: true, thermal_throttled: false };
        let thermal = PowerThermalState { low_power: false, thermal_throttled: true };
        let state = Rc::new(Cell::new(Some(low_power)));
        let reads = Rc::new(Cell::new(0u32));
        let seen = state.clone();
        let count = reads.clone();
        let mut app = LightcraftApp::new(
            Session::new(),
            Services {
                png: None,
                system_power_thermal: Some(Box::new(move || {
                    count.set(count.get() + 1);
                    seen.get()
                })),
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();

        app.set_simulated_clock(Some(10.0));
        app.sync_theme(&ctx);
        assert_eq!(reads.get(), 1);
        assert_eq!(app.system_power_thermal, Some(low_power));
        assert!(app.preheat_paused_for_power_or_thermal());

        state.set(Some(thermal));
        app.set_simulated_clock(Some(10.9));
        app.sync_theme(&ctx);
        assert_eq!(reads.get(), 1, "the cached answer lasts one second");
        assert_eq!(app.system_power_thermal, Some(low_power));

        app.set_simulated_clock(Some(11.0));
        app.sync_theme(&ctx);
        assert_eq!(reads.get(), 2, "the answer is read again afterwards");
        assert_eq!(app.system_power_thermal, Some(thermal));
    }

    #[test]
    fn low_power_or_thermal_pressure_pauses_neighbour_prefetch_but_not_main_photo() {
        let photos = SyntheticLibrary::with_photos("power-prefetch", 4);
        let state = Rc::new(Cell::new(Some(PowerThermalState { low_power: true, thermal_throttled: false })));
        let mut app = photos.app();
        app.services.system_power_thermal = Some(Box::new({
            let state = state.clone();
            move || state.get()
        }));
        app.ui.settings.gpu = false;
        let mut h = Headless::new(app, [900.0, 650.0], 1.0);
        let request = Duration::from_secs(20);
        let settle = Duration::from_secs(120);

        let r = h.request("ui.set", json!({"view": "detail", "right": "none", "filmstrip": false}), request);
        assert_eq!(r["ok"], true, "{r}");
        let first = h.app.runtime().session().active().expect("an active photo");
        let shown = |h: &Headless, id: lightcraft_catalog::PhotoId| {
            h.app.renderer.textures.get(&Slot::Main).is_some_and(|t| t.photo == id) && !h.app.renderer.is_pending(Slot::Main)
        };
        assert!(h.step_until(settle, |h| shown(h, first)), "the active photo renders in low power mode");
        assert_eq!(h.app.renderer.prefetch_slots_asked(), 0, "low power skips neighbour prefetch");

        let ids = h.app.runtime_mut().session_mut().visible_cloned();
        let next = ids.get(1).copied().expect("a next photo");
        let r = h.request("engine.execute", json!({"command": "library.select", "params": {"ids": [next.0], "active": next.0}}), request);
        assert_eq!(r["ok"], true, "{r}");
        assert!(h.step_until(settle, |h| shown(h, next)), "stepping still renders the active photo");
        assert_eq!(h.app.renderer.prefetch_slots_asked(), 0, "neighbours stay unprefetched");

        state.set(Some(PowerThermalState { low_power: false, thermal_throttled: true }));
        h.time += 1.1;
        h.step();
        assert!(h.app.preheat_paused_for_power_or_thermal());
        for _ in 0..4 {
            h.step();
        }
        assert_eq!(h.app.renderer.prefetch_slots_asked(), 0, "thermal pressure also skips neighbour prefetch");

        state.set(Some(PowerThermalState::default()));
        h.time += 1.1;
        h.step();
        assert!(!h.app.preheat_paused_for_power_or_thermal());
        assert!(h.step_until(settle, |h| h.app.renderer.prefetch_slots_asked() > 0), "neighbour prefetch resumes when normal");
    }

    #[test]
    fn power_thermal_pause_skips_automatic_background_preheat_and_resumes() {
        let photos = SyntheticLibrary::with_photos("power-build", 4);
        let root = tempfile::tempdir().expect("a temp library");
        let paths: Vec<String> = photos.paths().iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let mut session = Session::new().with_fs();
        session.open_library(root.path().join("lib"), false).expect("the library opens");
        session.execute("library.import", &json!({"paths": paths})).expect("the photos import");
        session.execute("denoise.pump", &json!({"pace": "pause"})).expect("the denoise index is made");
        let ids = session.visible_cloned();
        assert!(ids.len() >= 4);

        let state = Rc::new(Cell::new(Some(PowerThermalState { low_power: false, thermal_throttled: true })));
        let mut app = app_with_power_thermal(session, state.clone());
        app.ui.settings.gpu = false;
        app.ui.view = ViewMode::Detail;
        app.ui.right = RightPanel::None;
        let ctx = egui::Context::default();
        let mut now = 10.0;
        for &id in &ids[..3] {
            now += 0.05;
            app.runtime_mut().session_mut().selection = Selection::single(id);
            app.set_simulated_clock(Some(now));
            app.sync_theme(&ctx);
            app.background_prep(&ctx);
            app.tick_preview_builds(&ctx);
        }
        assert!(app.runtime().session().preview_build.is_none(), "no automatic build while throttled");
        assert!(!app.runtime().session().prep_planning(), "no planning while throttled");

        state.set(Some(PowerThermalState::default()));
        now += 1.1;
        app.set_simulated_clock(Some(now));
        app.sync_theme(&ctx);
        assert!(!app.preheat_paused_for_power_or_thermal());
        for &id in &ids[..3] {
            now += 0.05;
            app.runtime_mut().session_mut().selection = Selection::single(id);
            app.set_simulated_clock(Some(now));
            app.sync_theme(&ctx);
            app.background_prep(&ctx);
            app.tick_preview_builds(&ctx);
            if app.runtime().session().preview_build.is_some() {
                break;
            }
        }
        let build = app.runtime().session().preview_build.clone().expect("automatic preheat resumes");
        assert!(build.background, "the resumed build is automatic background preheat");
        build.cancel.store(true, Ordering::Relaxed);
        for _ in 0..1500 {
            if !build.running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!build.running(), "the test's background build stops");
        drop(app);
    }

    #[test]
    fn power_thermal_pause_stops_background_preview_builds_but_not_explicit_ones() {
        let state = Rc::new(Cell::new(Some(PowerThermalState { low_power: true, thermal_throttled: false })));
        let mut app = app_with_power_thermal(Session::new(), state.clone());
        let ctx = egui::Context::default();
        app.set_simulated_clock(Some(1.0));
        app.sync_theme(&ctx);

        let explicit = Arc::new(PreviewBuild::default());
        app.runtime_mut().session_mut().preview_build = Some(explicit.clone());
        app.tick_preview_builds(&ctx);
        assert!(!explicit.cancel.load(Ordering::Relaxed), "an explicit build is not cancelled");
        assert!(app.runtime().session().preview_build.as_ref().is_some_and(|b| Arc::ptr_eq(b, &explicit)));

        let background = Arc::new(PreviewBuild { background: true, ..Default::default() });
        app.runtime_mut().session_mut().preview_build = Some(background.clone());
        app.tick_preview_builds(&ctx);
        assert!(background.cancel.load(Ordering::Relaxed), "background preheat is paused");
        assert!(app.system_power_thermal_stopped_build, "the stopped build is remembered");
        background.finished.store(true, Ordering::Release);
        app.tick_preview_builds(&ctx);
        assert!(app.runtime().session().preview_build.is_none(), "the stopped build is forgotten for a clean resume");
        assert!(!app.system_power_thermal_stopped_build);

        state.set(Some(PowerThermalState::default()));
        app.set_simulated_clock(Some(3.0));
        app.sync_theme(&ctx);
        let resumed = Arc::new(PreviewBuild { background: true, ..Default::default() });
        app.runtime_mut().session_mut().preview_build = Some(resumed.clone());
        app.tick_preview_builds(&ctx);
        assert!(!resumed.cancel.load(Ordering::Relaxed), "background preheat runs again when normal");
    }
}
