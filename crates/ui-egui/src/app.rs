use super::clock::{AppClock, monotonic_ms};
use super::services::Services;
use super::state::{GestureFrame, InjectedDrop, InjectedPress};
use super::{
    AiModel, Caches, CommandError, ControlRequest, ControlResponse, ERROR_TOAST_SECONDS, ErrorKind, GESTURE_TIMEOUT_MS, LightcraftApp,
    MAX_PENDING_GESTURES, MAX_PENDING_SHOTS, MAX_SHOT_BYTES, MAX_SHOT_TOTAL_BYTES, MAX_TEXTURE_SIDE, PendingGesture, PendingShot, Perf, Receiver,
    SCREEN_PROFILE, SCREENSHOT_FALLBACK_MS, SCREENSHOT_SETTLE_MS, SHOT_FORCE_BUSY_MS, SHOT_SETTLE_FRAMES, SHOT_SETTLE_MS, Sender, Session,
    ShotGeometry, TOAST_SECONDS, UiState, Value, docking, drop_overlay, export_task, focus_scan, frame_rate, headless, i18n, import,
    lightroom_import, menus, merge, panels, pick, recheck, render, shortcuts, slideshow_export, state, sync, tasks, theme, updates_ui, widgets,
};
#[cfg(test)]
use craft::host::target::Caps;
use craft::host::target::ShellInfo;
use lightcraft_workspace_runtime::WorkspaceRuntime;

#[cfg(not(feature = "test-compat"))]
trait RuntimeAccess {
    fn runtime(&self) -> &WorkspaceRuntime;
    fn runtime_mut(&mut self) -> &mut WorkspaceRuntime;
}

#[cfg(not(feature = "test-compat"))]
impl RuntimeAccess for WorkspaceRuntime {
    fn runtime(&self) -> &WorkspaceRuntime {
        self
    }

    fn runtime_mut(&mut self) -> &mut WorkspaceRuntime {
        self
    }
}

mod completion;
mod control;
mod frame;
mod input;
mod prefs;
mod screenshot;
mod shell;

pub(crate) use frame::FullscreenCursor;
#[cfg(test)]
pub(crate) use frame::import_tick_allowed;
#[cfg(test)]
pub(crate) use screenshot::shot_ready;

/// Installs the framework runtime for a context without a native menu service, such as a headless view.
pub(crate) fn install_runtime(ctx: &egui::Context) -> Result<(), String> {
    install_runtime_for_host(ctx, ShellInfo::default(), false)
}

/// Installs the runtime once per context, with egui's wheel modifiers and the menu service the host provides.
fn install_runtime_for_host(ctx: &egui::Context, shell: ShellInfo, native_menu: bool) -> Result<(), String> {
    // Register before the SDK consumes the focus-walk keys.
    ctx.add_plugin(crate::panels::scroll_focus::FocusWalkKeys);
    lightcraft_workspace_ui::install(ctx, shell, native_menu)
}

impl LightcraftApp {
    /// Installs the framework runtime before this context's first pass and supplies the shell's
    /// presentation values. It does not replace LightCraft's fonts, commands or saved workspace.
    pub fn install_framework(&self, ctx: &egui::Context) {
        // A host that cannot install the runtime cannot draw the app at all; `assert!` reports it,
        // since the crate denies `expect` and `panic!`.
        let installed = self.try_install_framework(ctx);
        assert!(installed.is_ok(), "Craftone requires the UI runtime before the first pass: {installed:?}");
    }

    /// A host must not report successful startup with an unsensed SDK shell or About dialog.
    /// Set `native_menu` to the host's choice before the first installation on this context.
    pub fn try_install_framework(&self, ctx: &egui::Context) -> Result<(), String> {
        let shell = ShellInfo::default();
        // Match the desktop launcher's XWayland preference. On native Wayland the runtime
        // must know to avoid misaligned bitmap cursors under display scaling.
        #[cfg(all(unix, not(target_os = "macos")))]
        let shell = if std::env::var_os("DISPLAY").is_some() && std::env::var_os("LIGHTCRAFT_WAYLAND").is_none() {
            shell
        } else {
            shell.backend(craft::host::target::Backend::from_env())
        };
        install_runtime_for_host(ctx, shell, self.native_menu)?;
        // (before LightCraft's own fonts reach the context in its first pass)
        theme::tell_framework_fonts(ctx);
        completion::install(ctx);
        shell::prepare(self, ctx);
        Ok(())
    }

    /// Build the app with default UI, renderer, cache and control state around a new desktop
    /// [`WorkspaceRuntime`].
    pub fn new(session: Session, services: Services) -> Self {
        Self::from_runtime(WorkspaceRuntime::new(session), services)
    }

    /// Build the app around an existing workspace runtime, preserving its host profile and session.
    pub fn from_runtime(runtime: WorkspaceRuntime, services: Services) -> Self {
        #[cfg(feature = "test-compat")]
        let runtime = crate::workspace::CompatSession::from(runtime);
        Self {
            session: runtime,
            ui: UiState::default(),
            services,
            renderer: render::Renderer::default(),
            perf: Perf::default(),
            caches: Caches::default(),
            integrated_titlebar: false,
            window_movable: None,
            native_menu: false,
            native_shortcuts: Default::default(),
            recording_shortcut: None,
            text_focus: false,
            headless_host: false,
            notices: vec![],
            updates_rt: Default::default(),
            quit_prompt: None,
            notice_input: Default::default(),
            smart_rules_refocus: Default::default(),
            quit_confirmed: false,
            control_rx: None,
            #[cfg(not(target_arch = "wasm32"))]
            agents: Default::default(),
            pending_screenshots: vec![],
            pending_gestures: vec![],
            layout_epoch: 0,
            screenshot_token: 0,
            shot_bytes: 0,
            shot_geometry_epoch: 0,
            last_shot_geometry: None,
            max_texture_side: MAX_TEXTURE_SIDE,
            clock: AppClock::new(),
            accesskit_language: None,
            selection_seen: (0, 0),
            slideshow_hidden_at: None,
            slideshow_auto_paused: false,
            dropped_files: vec![],
            deferred_dropped_file_count: 0,
            synthetic_in_flight: false,
            ui_passes: 0,
            #[cfg(test)]
            library_passes: vec![],
            #[cfg(test)]
            prep_ticks: 0,
            #[cfg(test)]
            missing_count_test_delay: None,
            shadow: None,
            drawing_offscreen: false,
            fullscreen_cursor: Default::default(),
            drop_cancel_requested: false,
            synthetic: vec![],
            pointer_cleanup: false,
            drop_hover: vec![],
            drop_pending: vec![],
            copied: None,
            pending_picks: vec![],
            missing: Default::default(),
            synthetic_mods: egui::Modifiers::NONE,
            synthetic_mods_release: false,
            host_mods: egui::Modifiers::NONE,
            styled: false,
            font_language: i18n::Locale::En,
            chinese_font: None,
            #[cfg(not(target_arch = "wasm32"))]
            os_font_candidates: std::sync::Arc::new(craft::ui::fonts::SystemCandidates),
            fonts_ready: false,
            last_time: 0.0,
            canvas_rect: None,
            image_rect: None,
            after_pane: None,
            grid_scroll: None,
            film_scroll: None,
            film_hover: None,
            map_drawn: Default::default(),
            map_points: Default::default(),
            mini_map: None,
            map_tracks: Default::default(),
            widgets: vec![],
            widget_hits: vec![],
            next_widgets: vec![],
            next_widget_hits: vec![],
            gesture: None,
            crop_owner: None,
            space_hand: None,
            brush_live: None,
            precision: Default::default(),
            loupe_shown: None,
            loupe_timing: Default::default(),
            prep_synced: false,
            look_ahead: Default::default(),
            region_view: None,
            region_before_view: None,
            size_hold: Default::default(),
            drag_scale: Default::default(),
            window_refused: None,
            region_tiles: Default::default(),
            compare_windows: [None; 2],
            compare_tiles: Default::default(),
            compare_hold_until: f64::NEG_INFINITY,
            survey_motion: Default::default(),
            merge: merge::MergeState::default(),
            import: None,
            scan: None,
            scans_stopping: Default::default(),
            waiting_import: Default::default(),
            review_listed: None,
            sync: None,
            sync_owns_changes: false,
            sync_run: None,
            lightroom: None,
            lightroom_last: None,
            lightroom_queue: None,
            lightroom_results: Vec::new(),
            review_pending: None,
            review_pending_listed: None,
            shown_library: None,
            export: None,
            tasks: Default::default(),
            last_export_result: None,
            auto_result: None,
            slideshow_export_reported: true,
            hover_preview: None,
            window_is_fullscreen: false,
            gpu_applied: None,
            gpu_notice: false,
            disk_space_notice: false,
            disk_notice: None,
            memory_applied: None,
            hot_pixels_applied: None,
            display_applied: None,
            display_error: None,
            screen_profile: None,
            screen_profile_read: None,
            system_reduce_motion: None,
            system_reduce_motion_read: None,
            #[cfg(not(target_arch = "wasm32"))]
            system_power_thermal: None,
            #[cfg(not(target_arch = "wasm32"))]
            system_power_thermal_read: None,
            #[cfg(not(target_arch = "wasm32"))]
            system_power_thermal_stopped_build: false,
            library_problem: None,
            library_window_input: Default::default(),
            alt_asks_for_library: false,
            recent_checks: Default::default(),
            activity_expanded: false,
        }
    }

    /// The workspace runtime owning this app's engine session.
    pub fn runtime(&self) -> &WorkspaceRuntime {
        self.session.runtime()
    }

    /// Mutable access to the workspace runtime owning this app's engine session.
    pub fn runtime_mut(&mut self) -> &mut WorkspaceRuntime {
        self.session.runtime_mut()
    }

    /// Borrow the runtime and its cache container separately for cache reads that update their entries.
    pub(crate) fn split_runtime_caches(&mut self) -> (&mut WorkspaceRuntime, &mut Caches) {
        (self.session.runtime_mut(), &mut self.caches)
    }

    /// Borrow the runtime and UI state separately for stateful view transitions.
    pub(crate) fn split_runtime_ui_mut(&mut self) -> (&mut WorkspaceRuntime, &mut UiState) {
        (self.session.runtime_mut(), &mut self.ui)
    }

    /// Borrow the runtime and renderer separately while polling renderer work against the session.
    pub(crate) fn split_runtime_renderer(&mut self) -> (&mut WorkspaceRuntime, &mut render::Renderer) {
        (self.session.runtime_mut(), &mut self.renderer)
    }

    /// Borrow the runtime and background task list separately while polling a running task.
    pub(crate) fn split_runtime_tasks(&mut self) -> (&mut WorkspaceRuntime, &mut tasks::Tasks) {
        (self.session.runtime_mut(), &mut self.tasks)
    }

    /// Borrow the runtime and host services separately while an export writes through the host.
    pub(crate) fn split_runtime_services(&mut self) -> (&mut WorkspaceRuntime, &mut Services) {
        (self.session.runtime_mut(), &mut self.services)
    }

    /// Borrow the runtime and scans waiting to stop separately while collecting finished scans.
    pub(crate) fn split_runtime_scans_stopping(&mut self) -> (&mut WorkspaceRuntime, &mut import::StoppingScans) {
        (self.session.runtime_mut(), &mut self.scans_stopping)
    }

    /// Borrow the runtime and map pin projection separately while the map refreshes its points.
    pub(crate) fn split_runtime_map_points(&mut self) -> (&mut WorkspaceRuntime, &mut panels::map::Points) {
        (self.session.runtime_mut(), &mut self.map_points)
    }

    /// Borrow the runtime, map pins and caches separately while clustering the visible pins.
    pub(crate) fn split_runtime_map_points_caches(&mut self) -> (&mut WorkspaceRuntime, &mut panels::map::Points, &mut Caches) {
        (self.session.runtime_mut(), &mut self.map_points, &mut self.caches)
    }

    /// Borrow the runtime and track state separately while polling or drawing a track log.
    pub(crate) fn split_runtime_map_tracks(&mut self) -> (&mut WorkspaceRuntime, &mut panels::map::tracks::TrackState) {
        (self.session.runtime_mut(), &mut self.map_tracks)
    }

    /// Borrow the runtime, cache container and UI state separately for list views that read all three.
    pub(crate) fn split_runtime_caches_ui(&mut self) -> (&WorkspaceRuntime, &mut Caches, &UiState) {
        (self.session.runtime(), &mut self.caches, &self.ui)
    }

    /// Supply the browser's separately downloaded Simplified Chinese font before the first frame.
    pub fn with_chinese_font(mut self, bytes: Vec<u8>) -> Self {
        if !bytes.is_empty() {
            self.chinese_font = Some(std::sync::Arc::new(egui::FontData::from_owned(bytes)));
        }
        self
    }

    /// Attach the control-channel receiver and keep CPU copies of photo textures, which headless
    /// screenshots need; returns the app for chaining.
    pub fn with_control(mut self, rx: Receiver<ControlRequest>) -> Self {
        self.control_rx = Some(rx);
        // keep CPU copies of photo textures so `ui.screenshot {"headless": true}` can draw them
        self.renderer.keep_pixels = true;
        self
    }

    /// Attach the agent link ([`crate::agents`]). With the suite's `AI-MCP` flag, keep CPU copies of
    /// photo textures from the first render on, as `--control` does: an agent's
    /// `ui.screenshot {"headless": true}` draws them, and a texture made without one isn't remade
    /// when the launcher's switch turns on later.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_agents(mut self, agents: crate::agents::Agents) -> Self {
        if agents.mcp_flag() {
            self.renderer.keep_pixels = true;
        }
        self.agents = agents;
        self
    }

    /// Seconds on the app's monotonic clock. Every timer that must advance while the window is
    /// hidden (imports, autosave, playback, toasts, captures) uses this, never `i.time`.
    pub fn tick_now(&self) -> f64 {
        self.clock.now()
    }

    /// The app clock in milliseconds, for control deadlines and timers.
    fn tick_now_ms(&self) -> f64 {
        self.clock.now() * 1000.0
    }

    /// Give a headless driver its simulated time (`None` returns to the monotonic host clock).
    pub fn set_simulated_clock(&mut self, seconds: Option<f64>) {
        self.clock.simulated = seconds.filter(|s| s.is_finite() && *s >= 0.0);
    }

    /// The open person page, the way back to it, and the photo it was opened from follow a rename.
    fn follow_renamed_person(&mut self, from: &str, to: &str) {
        let same = |n: &str| n.trim().to_lowercase() == from.trim().to_lowercase();
        if self.ui.person_page.as_deref().is_some_and(same) {
            self.ui.person_page = Some(to.to_string());
        }
        if self.ui.last_person.as_deref().is_some_and(same) {
            self.ui.last_person = Some(to.to_string());
        }
        if let Some((Some(name), photo)) = self.ui.person_from.clone()
            && same(&name)
        {
            self.ui.person_from = Some((Some(to.to_string()), photo));
        }
    }

    /// End a Brush stroke being painted, if one is: what already went to the photo stays (its undo step is
    /// closed), what didn't is dropped. The pointer still held paints nothing more until it is let go.
    /// Other gestures are left alone.
    pub(crate) fn cancel_brush_gesture(&mut self) {
        let Some(crate::panels::detail::Gesture::Brush { live, .. }) = &self.gesture else { return };
        let went_live = live.is_some();
        self.gesture = None;
        self.brush_live = None;
        if went_live {
            self.end_drag();
        }
    }

    /// Finish the drag in progress (a panel or tool that is left ends it first). It goes through the command, so an
    /// Auto white balance the commit kept for a photo that did not load is toasted as it is after a slider release.
    /// (`run_command`, not `run`: the command this is part of notes the panels and the selection once, at its end)
    pub(crate) fn end_drag(&mut self) {
        // (with none open the command would do nothing but add an entry to the command journal)
        if self.runtime().session().interaction.is_none() {
            return;
        }
        let _ = self.run_command("develop.endInteraction", serde_json::json!({}));
    }

    /// Run a UI or engine command by id. The single entry point for every frontend path.
    pub fn run(&mut self, id: &str, params: Value) -> Result<Value, String> {
        self.run_typed(id, params).map_err(|e| e.message)
    }

    /// [`LightcraftApp::run`], keeping what kind of error a refusal is: for code that decides on it
    /// (offer a model's download, treat a cancel as one) instead of reading the message.
    pub fn run_typed(&mut self, id: &str, params: Value) -> Result<Value, CommandError> {
        // a brush stroke being painted belongs to the mask and photo it started on: picking another (also by
        // stepping through the photos with the arrow keys) ends it first, so its next live update or its release
        // can't land on the one picked; so does Undo, which takes the live stroke away (the next update would
        // otherwise replace the stroke before it)
        if brush_stroke_ends_before(id) {
            self.cancel_brush_gesture();
        }
        if brush_stroke_ends_before(id)
            || (id.starts_with("develop.") && !matches!(id, "develop.targeted" | "develop.get"))
            || id.starts_with("crop.")
        {
            panels::detail::target::end(self, id == "develop.cancelInteraction").map_err(CommandError::from)?;
        }
        // (seen before and after each command, so a selection changed and changed back between two
        // UI passes still counts as changed)
        self.selection_changes();
        let mask = self.runtime().session().active_mask;
        let replaces_print = lightcraft_workspace_runtime::print_view::replaces_document(id, &params);
        let r = self.run_command(id, params);
        if r.is_ok() {
            self.caches.print_templates.changed(id);
            if id.starts_with("profile.") || id.contains(".importDcp") || id.contains(".importLut") {
                self.caches.profile_browser.changed();
            }
            self.caches.print_view.changed(replaces_print);
        }
        if self.ui.stack_review.is_some() && crate::workspace::review::stack(self).is_none() {
            self.ui.stack_review = None;
        }
        if r.is_ok()
            && crate::workspace::review::stack(self).is_some()
            && matches!(
                id,
                "library.source"
                    | "library.sort"
                    | "library.filter"
                    | "library.clearFilter"
                    | "library.toggleFilters"
                    | "photo.delete"
                    | "stack.ungroup"
            )
        {
            crate::panels::compare::refresh_stack(self).map_err(CommandError::from)?;
        } else if r.is_ok()
            && self.ui.presentation().workspace_controls
            && matches!(id, "library.filter" | "library.clearFilter" | "library.toggleFilters")
        {
            crate::workspace::follow_results(self).map_err(CommandError::from)?;
        }
        // A fixed perspective shortcut can leave Guided while its drawing tool is still open.
        if self.ui.tool == "guidedUpright"
            && (id == "geometry.upright" || id.starts_with("geometry.upright."))
            && r.as_ref().is_ok_and(|v| v["mode"] != "guided")
        {
            self.ui.tool.clear();
        }
        // a gradient picked to draw a component goes into the mask selected when it was picked: selecting another
        // mask (or another photo) puts it down, so the drag can't add it to a mask nobody chose it for
        if self.runtime().session().active_mask != mask && crate::panels::detail::gradient_tool(&self.ui.tool).is_some_and(|(_, op)| op.is_some()) {
            self.ui.tool.clear();
        }
        // the panel a command left on show is noted now, not at the next frame, success or not: the next command
        // of the same frame (a script, queued shortcuts) sees it (Close Panel, B, Done = the column stays hidden)
        self.ui.note_right();
        self.selection_changes();
        self.end_stale_mask_preview();
        // after each command, not at the next frame: the next command of the same frame (a script) must not find
        // a way back left over from a loupe since left
        self.forget_person_from_outside_loupe();
        r
    }

    /// The way back to a person's page lasts while the loupe (or a comparison opened from it) is on show; any other
    /// view forgets it (People does so itself), so a later Escape doesn't jump to People.
    fn forget_person_from_outside_loupe(&mut self) {
        if !matches!(
            self.ui.view,
            state::ViewMode::Detail | state::ViewMode::Compare | state::ViewMode::Survey | state::ViewMode::Reference | state::ViewMode::People
        ) {
            self.ui.person_from = None;
        }
    }

    /// How many times the selection has been seen to change, counting a change to other photos and
    /// back as two. Each command and each finished UI pass looks at the selection.
    pub(crate) fn selection_changes(&mut self) -> u64 {
        let s = &self.runtime().session().selection;
        let key = if s.ids.is_empty() { crate::key_of(s.active.as_slice()) } else { crate::key_of(s.ids.as_slice()) };
        if key != self.selection_seen.0 {
            self.selection_seen = (key, self.selection_seen.1.wrapping_add(1));
        }
        self.selection_seen.1
    }

    // Component indices are local to a mask. Never carry a brush or a colour
    // sampler into a different photo, or reuse an index after a structural edit.
    fn sync_mask_target(&mut self, previous: (Option<lightcraft_catalog::PhotoId>, Option<u32>), id: &str, params: &Value) {
        let now = (self.runtime().session().active(), self.runtime().session().active_mask);
        let reindexed = id == "mask.component" && (params["action"] == "delete" || params["action"] == "duplicate");
        let restored = matches!(id, "edit.undo" | "edit.redo" | "develop.reset" | "history.restore");
        if previous != now || reindexed || restored || matches!(id, "mask.delete" | "mask.add" | "mask.addComponent") {
            self.ui.mask_focus = None;
            if matches!(self.ui.tool.as_str(), "brush" | "colorRange" | "object" | "linear" | "radial")
                && id != "mask.brushStroke"
                && (previous != now || reindexed || restored || matches!(id, "mask.delete" | "mask.addComponent"))
            {
                self.ui.tool.clear();
            }
            if previous != now || reindexed {
                self.ui.renaming_component = None;
                self.ui.renaming_mask = None;
            }
        }
    }

    /// The toast for a command that measured several frames: how many could not be measured (a conversion of a
    /// selection, a paste or a sync), or how many a roll measurement used.
    fn toast_measurements(&mut self, id: &str, r: &Result<Value, CommandError>) {
        // several frames, some of which could not be measured (a conversion of a selection, a paste or a sync)
        if matches!(id, "develop.negative" | "develop.paste" | "develop.pastePrevious" | "develop.sync")
            && let Some(list) = r.as_ref().ok().and_then(|v| v.get("notMeasured")).and_then(Value::as_array).filter(|l| !l.is_empty())
        {
            // one frame: the reason, as a conversion of one photo says it
            let why = if let [one] = list.as_slice() { one.get("reason").and_then(Value::as_str) } else { None };
            let message = match why {
                Some(why) => i18n::tr_format!("The scan could not be measured, so the film preset's levels are used: {why}", why = why),
                None => i18n::tr_format!(
                    "{count} frame{} could not be measured, so the film preset's levels are used.",
                    i18n::plural_s(list.len()),
                    count = list.len()
                ),
            };
            let until = self.tick_now() + 6.0;
            self.ui.toast = Some((message, until, None));
        }
        if id == "develop.negativeRoll"
            && let Some(v) = r.as_ref().ok()
        {
            let measured = v.get("measured").and_then(Value::as_array).map_or(0, Vec::len);
            let skipped = v.get("skipped").and_then(Value::as_array).map_or(0, Vec::len);
            let message = if skipped == 0 {
                i18n::tr_format!("Measured {count} frame{} as a roll.", i18n::plural_s(measured), count = measured)
            } else {
                i18n::tr_format!(
                    "Measured {count} frame{} as a roll. {skipped} could not be measured.",
                    i18n::plural_s(measured),
                    count = measured,
                    skipped = skipped
                )
            };
            let until = self.tick_now() + 6.0;
            self.ui.toast = Some((message, until, None));
        }
    }

    fn crop_command_params(&self, id: &str, params: Value) -> Value {
        if id == "crop.aspect"
            && params.get("aspect").and_then(Value::as_str) == Some("toggle")
            && self.crop_tool_aspect().is_some()
            && self
                .runtime()
                .session()
                .active()
                .and_then(|id| self.runtime().session().develop_of(id))
                .is_some_and(|d| d.crop == lightcraft_develop::Crop::default())
        {
            serde_json::json!({"aspect": "free"})
        } else {
            params
        }
    }

    fn remember_crop_aspect(&mut self, id: &str, params: &Value) {
        let aspect = if id == "crop.aspect" && params.get("aspect").and_then(Value::as_str) == Some("original") {
            Some(serde_json::json!("original"))
        } else {
            self.runtime()
                .session()
                .active()
                .and_then(|photo| self.runtime().session().develop_of(photo))
                .map(|d| d.crop.aspect.map_or(serde_json::json!("free"), |(w, h)| serde_json::json!([w as f64 / 100.0, h as f64 / 100.0])))
        };
        self.ui.crop_default_aspect = aspect;
    }

    fn run_command(&mut self, id: &str, params: Value) -> Result<Value, CommandError> {
        if let Some(r) = menus::run_ui_typed(self, id, &params) {
            // a panel this command showed drops Hide All Panels' snapshot at once, so a batch that
            // shows and closes a panel within one frame doesn't leave it stale
            self.ui.forget_hidden_panels_once_shown();
            if r.is_ok() {
                docking::reveal_command(self, id)?;
            }
            return r;
        }
        let params = self.crop_command_params(id, params);
        let previous = (self.runtime().session().active(), self.runtime().session().active_mask);
        // Keep EngineError::kind for UI classification; WorkspaceRuntime::execute is string-facing.
        let r = self.runtime_mut().session_mut().execute(id, &params).map_err(CommandError::from);
        if r.is_ok() && self.ui.presentation().workspace_controls {
            self.sync_mask_target(previous, id, &params);
        }
        self.after_command(id, &params, &r);
        r
    }

    /// Brings the UI in line with a command's result: crop/filter/mask controls, completion toasts, the
    /// kept Auto white balance warning, the unmeasured-negative notice, and status or follow-up on errors.
    pub(crate) fn after_command(&mut self, id: &str, params: &Value, r: &Result<Value, CommandError>) {
        if r.is_ok() && matches!(id, "crop.aspect" | "crop.rotateAspect") {
            self.remember_crop_aspect(id, params);
        }
        if r.is_ok() && id == "library.toggleFilters" {
            // the search field shows the text filter: empty while the filters are off, back with them
            let search = self.runtime().session().filter.text.clone();
            self.ui.search = search;
        }
        if r.is_ok() && id == "library.clearFilter" {
            // the search field shows the text filter: cleared from anywhere (the loupe's pill, the
            // menu), it must not keep a search that no longer applies (issue #1648)
            self.ui.search.clear();
        }
        if r.is_ok() && id == "mask.addComponent" && matches!(self.ui.tool.as_str(), "colorRange" | "brush" | "object") {
            // The eyedropper, the brush and the object tool take every press on the photo, so the
            // handles of a gradient (or any other shape) added meanwhile would be dead: disarm them.
            // A component of the tool's own kind keeps it (Pick → another colour range, Brush →
            // Brush, Object → another object). An omitted kind is a brush, as in the engine.
            let kind = params.get("kind").and_then(Value::as_str).unwrap_or("brush");
            if kind != self.ui.tool {
                self.ui.tool.clear();
            }
        }
        // (a mask's sliders don't switch the overlay off, and creating or picking a mask doesn't
        // switch it on: one rule decides when it shows, see `panels::detail::overlay_mask`)
        if r.is_ok() && !self.ui.mask_overlay_hidden.is_empty() {
            // a mask an undo, a history step or pasted settings took away frees its id for the next new
            // mask: whether O hid its overlay goes with it
            crate::panels::masking::forget_missing_overlays(self);
        }
        if r.is_ok() {
            self.toast_completed_command(id);
        }
        self.toast_command_warnings(id, r);
        self.toast_measurements(id, r);
        if r.is_ok() && matches!(id, "photo.label" | "photo.clearLabel") {
            self.toast_label_change(id, params);
        }
        match r {
            Err(e) => {
                log::warn!("{id}: {e}");
                self.ui.status = e.message.clone();
                // no detector yet: offer it (its terms first) instead of only saying so
                if id == "faces.detect" && e.kind == ErrorKind::ModelMissing(AiModel::FaceDetector) {
                    panels::faces::offer_detector(self);
                }
            }
            Ok(v) if v.get("autoLocal").is_some() => {
                let report = &v["autoLocal"];
                self.ui.status = crate::i18n::tr_format!(
                    "Auto Sync kept local masks · {unlinked} unlinked · {conflicts} changed · {skipped} unavailable",
                    unlinked = report["unlinked"],
                    conflicts = report["conflicts"],
                    skipped = report["skipped"]
                );
                self.ui.toast = Some((self.ui.status.clone(), self.tick_now() + TOAST_SECONDS, None));
            }
            Ok(v) if matches!(id, "develop.sync" | "develop.paste" | "develop.pastePrevious") => {
                let skipped = v["local"]["skipped"].as_u64().unwrap_or_default();
                let conflicts = v["local"]["conflicts"].as_u64().unwrap_or_default();
                if skipped + conflicts > 0 && v["preview"] != true {
                    self.ui.status = crate::i18n::tr_format!(
                        "Local edits skipped: {skipped} unavailable, {conflicts} changed on target",
                        skipped = skipped,
                        conflicts = conflicts
                    );
                    self.ui.toast = Some((self.ui.status.clone(), self.tick_now() + TOAST_SECONDS, None));
                }
            }
            Ok(v) if id == "faces.detect" => self.ui.status = detect_summary(v),
            Ok(v) if id == "photo.readMetadataFromFile" => {
                if let Some(message) = metadata_read_failures(v) {
                    self.ui.toast = Some((message, self.tick_now() + ERROR_TOAST_SECONDS, None));
                }
            }
            Ok(v) if id == "faces.renamePerson" => {
                let to = v["to"].as_str().unwrap_or("").to_string();
                let from = params.get("from").and_then(Value::as_str).unwrap_or("");
                if !to.is_empty() {
                    self.follow_renamed_person(from, &to);
                }
            }
            Ok(_) => {}
        }
    }

    fn toast_completed_command(&mut self, id: &str) {
        // These commands finish synchronously, so their completion would otherwise
        // be invisible once the activity stack is gone.
        let completed = match id {
            "library.compact" => Some(format!("✓ {}", i18n::tr("Optimize Library"))),
            "library.clearPreviews" => Some(format!("✓ {}", i18n::tr("Discard Preview Cache"))),
            "develop.autoSync" => Some(format!("{}: {}", i18n::tr("Auto Sync"), i18n::tr(if self.runtime().auto_sync() { "On" } else { "Off" }))),
            _ => None,
        };
        if let Some(message) = completed {
            let until = self.tick_now() + TOAST_SECONDS;
            self.ui.toast = Some((message, until, None));
        }
    }

    fn toast_command_warnings(&mut self, id: &str, r: &Result<Value, CommandError>) {
        // photos whose Auto white balance stayed as it was, their pixels not loading: said, not only logged
        let kept = r.as_ref().ok().and_then(|v| v.get("autoWbKept")).and_then(Value::as_array).map_or(0, Vec::len);
        if kept > 0 {
            let message =
                i18n::tr_format!("Auto white balance kept on {count} photo{}: the pixels could not be read.", i18n::plural_s(kept), count = kept);
            let until = self.tick_now() + TOAST_SECONDS;
            self.ui.kept_wb_toast = Some((message, until));
        }
        // a conversion that went on without a measurement: the scan could not be measured (rule: no partial result as success)
        if matches!(id, "develop.negative" | "develop.negativePick")
            && let Some(why) = r.as_ref().ok().and_then(|v| v.get("notMeasured")).and_then(Value::as_str)
        {
            let message = i18n::tr_format!("The scan could not be measured, so the film preset's levels are used: {why}", why = why);
            let until = self.tick_now() + 6.0;
            self.ui.toast = Some((message, until, None));
        }
    }

    fn toast_label_change(&mut self, id: &str, params: &Value) {
        // Clear Color Label takes no colour: whatever `label` it is given, the photo's label is cleared
        let label = params.get("label").and_then(Value::as_str).and_then(lightcraft_catalog::ColorLabel::parse).filter(|_| id == "photo.label");
        let text = match label {
            Some(label) => {
                let name = self
                    .runtime()
                    .session()
                    .catalog
                    .custom_label_name(label)
                    .map(str::to_owned)
                    .unwrap_or_else(|| i18n::tr(&format!("{label:?}")).into());
                i18n::tr_format!("{name} Label", name = name)
            }
            None => i18n::tr("Color label cleared").into(),
        };
        let now = self.tick_now();
        self.ui.toast = Some((text, now + TOAST_SECONDS, label));
    }

    /// The remembered ratio belongs to the tool until the user starts editing the crop.
    pub(crate) fn crop_tool_aspect(&self) -> Option<(u32, u32)> {
        let session = self.runtime().session();
        let photo = session.active()?;
        let d = session.develop_of(photo)?;
        if d.crop != lightcraft_develop::Crop::default() {
            return d.crop.aspect;
        }
        // nothing chosen yet: locked to the photo's own shape, as Lightroom starts (#991); one
        // Lock toggle (remembered as "free") unlocks it for good
        let remembered = self.ui.crop_default_aspect.clone().unwrap_or_else(|| Value::String("original".into()));
        match &remembered {
            Value::String(s) if s == "original" => {
                let p = session.catalog.photo(photo)?;
                let (w, h) = (p.width.max(1).saturating_mul(100), p.height.max(1).saturating_mul(100));
                Some(if d.orientation.swaps_axes() { (h, w) } else { (w, h) })
            }
            Value::Array(a) => {
                let number = |i: usize| {
                    let v = a.get(i)?.as_f64()? * 100.0;
                    (v.is_finite() && v >= 1.0 && v <= f64::from(u32::MAX)).then_some(v.round() as u32)
                };
                Some((number(0)?, number(1)?))
            }
            _ => None,
        }
    }

    /// The box the crop tool shows on an untouched photo with a remembered ratio (issue #3029): fitted
    /// as `begin_crop` (and Return) will apply it, so the box matches the dropdown before any edit.
    pub(crate) fn crop_tool_preview(&self) -> Option<lightcraft_geom::CropGeometry> {
        let session = self.runtime().session();
        let photo = session.active()?;
        let d = session.develop_of(photo)?;
        if d.crop != lightcraft_develop::Crop::default() || !matches!(self.ui.crop_default_aspect, Some(Value::Array(_))) {
            return None;
        }
        let (aw, ah) = self.crop_tool_aspect()?;
        let p = session.catalog.photo(photo)?;
        let (w, h) = (f64::from(p.width.max(1)), f64::from(p.height.max(1)));
        let (w, h) = if d.orientation.swaps_axes() { (h, w) } else { (w, h) };
        // turned like the photo's full-frame crop, as `crop.aspect` with `orientation: "crop"` does
        let (aw, ah) = if (aw >= ah) != (w >= h) { (ah, aw) } else { (aw, ah) };
        Some(lightcraft_geom::crop_fit_angle(w, h, d.crop.geometry.angle, Some(f64::from(aw) / f64::from(ah.max(1)))))
    }

    /// Return on an untouched photo crops it to the remembered ratio's box the tool showed.
    pub(crate) fn apply_crop_preview(&mut self) {
        if self.crop_tool_preview().is_some()
            && let Some(aspect) = self.ui.crop_default_aspect.clone()
            && let Err(e) = self.runtime_mut().session_mut().execute("crop.aspect", &serde_json::json!({"aspect": aspect, "orientation": "crop"}))
        {
            self.ui.status = e.to_string();
        }
    }

    /// Called only after a crop gesture begins, inside its undo transaction.
    pub(crate) fn begin_crop(&mut self) -> Result<(), String> {
        // nothing chosen yet: the photo's own shape, as `crop_tool_aspect` shows it
        let aspect = self.ui.crop_default_aspect.clone().unwrap_or_else(|| serde_json::json!("original"));
        if self.runtime().session().interaction.is_some()
            && self
                .runtime()
                .session()
                .active()
                .and_then(|id| self.runtime().session().develop_of(id))
                .is_some_and(|d| d.crop == lightcraft_develop::Crop::default())
            && aspect != serde_json::json!("free")
            // the remembered ratio, turned like the new photo's crop (as a named ratio is)
            && let Err(e) = self.runtime_mut().session_mut().execute("crop.aspect", &serde_json::json!({"aspect": aspect, "orientation": "crop"}))
        {
            // A remembered value the command refuses (a hand-edited settings file) would refuse
            // every crop drag on an untouched photo: forget it and let this drag go ahead.
            self.ui.crop_default_aspect = None;
            self.ui.status = e.to_string();
        }
        Ok(())
    }

    /// Advance a running slideshow, but not while the window is hidden: in 0.36 `i.time` froze
    /// there, and a minimized show must not keep waking the event loop or requesting full-size
    /// slide renders overnight. Playback is auto-paused on hide and resumed on unhide with the
    /// slide's remaining time preserved.
    fn slideshow_tick(&mut self, ctx: &egui::Context, now: f64) {
        let hidden = ctx.input(|i| i.viewport().visible() == Some(false));
        let Some(run) = self.ui.slideshow.as_mut() else {
            self.slideshow_hidden_at = None;
            self.slideshow_auto_paused = false;
            return;
        };
        if hidden {
            if self.slideshow_hidden_at.is_none() {
                self.slideshow_hidden_at = Some(now);
                if !run.play.is_paused() {
                    run.play.toggle_pause(now);
                    self.slideshow_auto_paused = true;
                }
            }
            return;
        }
        if self.slideshow_hidden_at.take().is_some() && self.slideshow_auto_paused {
            self.slideshow_auto_paused = false;
            if run.play.is_paused() {
                run.play.toggle_pause(now);
            }
        }
        panels::slideshow::tick(self, ctx, now);
    }

    /// A task waiting in line whose lane freed while nothing was asked starts now (commands start them too); then the
    /// run in progress is looked at, so that one started here is polled for its end from this frame on.
    pub(crate) fn tick_preview_builds(&mut self, ctx: &egui::Context) {
        self.runtime_mut().session_mut().start_waiting();
        #[cfg(not(target_arch = "wasm32"))]
        if self.preheat_paused_for_power_or_thermal() {
            self.pause_background_preview_build();
        }
        self.preview_build_status(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.release_paused_background_preview_build();
    }

    /// Stop an automatic background preview build while Low Power Mode or thermal pressure
    /// pauses preheating; explicit builds (`background == false`) are left alone.
    #[cfg(not(target_arch = "wasm32"))]
    fn pause_background_preview_build(&mut self) {
        use std::sync::atomic::Ordering;
        let Some(b) = self.runtime().session().preview_build.clone().filter(|b| b.background && b.running()) else {
            return;
        };
        b.cancel.store(true, Ordering::Relaxed);
        self.system_power_thermal_stopped_build = true;
    }

    /// Forget a background build stopped by power/thermal throttling once it ends, so the engine's
    /// preparation clears it without recording the view as declined by the user.
    #[cfg(not(target_arch = "wasm32"))]
    fn release_paused_background_preview_build(&mut self) {
        use std::sync::atomic::Ordering;
        if !self.system_power_thermal_stopped_build {
            return;
        }
        let Some(b) = self.runtime().session().preview_build.clone() else {
            self.system_power_thermal_stopped_build = false;
            return;
        };
        if !b.background || !b.cancel.load(Ordering::Relaxed) {
            self.system_power_thermal_stopped_build = false;
            return;
        }
        if b.running() {
            return;
        }
        self.runtime_mut().session_mut().preview_build = None;
        self.system_power_thermal_stopped_build = false;
    }

    /// Announce the end of a Build Previews run, and of those a build waiting in line replaced before it was announced
    /// (in one toast, oldest first). A build is announced once: its `reported` flag says so, not where it lives.
    fn preview_build_status(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::Ordering;
        let mut ended = self.runtime_mut().session_mut().take_unreported_builds();
        match self.runtime().session().preview_build.clone() {
            Some(b) if b.finished.load(Ordering::Relaxed) => ended.push(b),
            Some(_) => {
                // The activity stack shows the run while it works; poll for the end.
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
            None => {}
        }
        let msgs: Vec<String> = ended.iter().filter(|b| !b.reported.swap(true, Ordering::Relaxed)).map(|b| Self::build_message(b)).collect();
        if !msgs.is_empty() {
            // (what the build kept may be the thumbnail of a cell that showed the cloud)
            self.renderer.retry_online_only(None);
            self.toast(ctx, msgs.join("; "));
        }
    }

    /// How a finished Build Previews run ended, as the toast words it.
    fn build_message(b: &lightcraft_engine::cmd::previews::PreviewBuild) -> String {
        use std::sync::atomic::Ordering;
        let (done, failed) = (b.done.load(Ordering::Relaxed), b.failed.load(Ordering::Relaxed));
        let plural = if done == 1 { "" } else { "s" };
        let mut msg = match (b.error(), b.what) {
            (Some(e), what) => format!("{}: {e}", if what.is_empty() { "previews" } else { what }),
            (None, "") => crate::i18n::tr_format!("Previews ready for {done} photo{plural}", done = done, plural = plural),
            (None, what) => {
                crate::i18n::tr_format!("Done ({what}): {done} photo{plural}", done = done, plural = plural, what = crate::i18n::tr(what))
            }
        };
        if failed > 0 {
            msg.push_str(&crate::i18n::tr_format!(" · {failed} couldn't be rendered", failed = failed));
        }
        msg
    }

    /// Announce when saving the library starts failing (changes then live only in memory and are
    /// retried) and when it works again; the top bar's cloud icon shows the state meanwhile.
    fn save_status(&mut self, ctx: &egui::Context) {
        let unsaved = self.runtime().session().unsaved().map(|(n, e)| (n, e.to_string()));
        match (unsaved, self.ui.unsaved_seen) {
            (Some((n, e)), false) => {
                self.ui.unsaved_seen = true;
                let t = self.tick_now();
                self.ui.toast = Some((
                    crate::i18n::tr_format!(
                        "{n} change{} saved in memory but not written to disk: {e} — Craftone will retry",
                        if n == 1 { "" } else { "s" },
                        n = n,
                        e = e
                    ),
                    t + 6.0,
                    None,
                ));
            }
            (None, true) => {
                self.ui.unsaved_seen = false;
                self.toast(ctx, crate::i18n::tr("Library saved"));
            }
            (Some(_), true) => ctx.request_repaint_after(std::time::Duration::from_secs(2)), // retry
            (None, false) => {}
        }
    }

    pub fn toast(&mut self, ctx: &egui::Context, text: impl Into<String>) {
        self.toast_for(ctx, text, TOAST_SECONDS);
    }

    /// Auto straighten (the crop panel's Auto, a double-click with the Straighten tool), saying so
    /// when it finds nothing to level by instead of leaving the photo as it is without a word.
    pub fn auto_straighten(&mut self, ctx: &egui::Context) {
        match self.run("crop.autoStraighten", serde_json::json!({})) {
            Ok(r) if r.get("changed").and_then(Value::as_bool) == Some(false) => {
                self.toast(ctx, crate::i18n::tr("No horizon or vertical lines to level by"));
            }
            Ok(_) => {}
            Err(e) => self.toast(ctx, e),
        }
    }

    /// A toast that stays `secs` seconds (messages that say where to look or what to do next).
    pub fn toast_for(&mut self, _ctx: &egui::Context, text: impl Into<String>, secs: f64) {
        let until = self.tick_now() + secs;
        self.ui.toast = Some((text.into(), until, None));
    }

    /// Reverse geocoding: say how a place-names download ended (a failure stays readable, with what to do).
    fn place_names_outcome(&mut self, ctx: &egui::Context) {
        use lightcraft_engine::cmd::geocode::DownloadOutcome;
        let outcome = self.runtime_mut().session_mut().place_names.take_outcome();
        match outcome {
            Some(DownloadOutcome::Done(_)) => self.toast(ctx, crate::i18n::tr("Place names downloaded")),
            Some(DownloadOutcome::Cancelled) => self.toast(ctx, crate::i18n::tr("Place names download cancelled")),
            Some(DownloadOutcome::Failed(e)) => self.toast_error(ctx, e),
            None if self.runtime().session().place_names.downloading() => ctx.request_repaint_after(std::time::Duration::from_millis(500)),
            None => {}
        }
    }

    /// The app-wide background preparation settings live with the app settings (`ui.json`): taken
    /// into the session once, then a change made through `prefs.setBackgroundPrep` is saved with
    /// them. Run at the start of every logic pass, before any command of that pass (also before
    /// the fonts are ready and the window is drawn).
    fn sync_prep_settings(&mut self) {
        if !self.prep_synced {
            let configured = self.ui.settings.background_prep.sanitized();
            self.runtime_mut().session_mut().prep.app = configured;
            self.prep_synced = true;
        } else {
            let current = self.runtime().session().prep.app;
            if current != self.ui.settings.background_prep {
                self.ui.settings.background_prep = current;
            }
        }
    }

    /// Preparing photos in the background ([`lightcraft_engine::prep`]): the whole view's previews
    /// once the user is culling in the loupe, built from the photo on screen in the direction of travel.
    /// Advanced on every logic pass, the hidden ones too (a minimised window keeps preparing).
    pub(crate) fn background_prep(&mut self, ctx: &egui::Context) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.system_power_thermal_stopped_build {
            return;
        }
        if self.preheat_paused_for_power_or_thermal() {
            return;
        }
        #[cfg(test)]
        {
            self.prep_ticks += 1;
        }
        let mode = panels::detail::prep_mode(self);
        let loupe = self.ui.fullscreen || self.ui.view == state::ViewMode::Detail;
        let at = if loupe { self.runtime().session().active() } else { None };
        let backward = self.look_ahead.backward();
        self.runtime_mut().session_mut().prep_tick(mode, at, backward);
        if self.runtime().session().preview_build.as_ref().is_some_and(|b| b.running()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        // the build's photos are planned a slice a frame: the next frame goes on with them
        if self.runtime().session().prep_planning() {
            ctx.request_repaint();
        }
        // a build that couldn't start tries again at its time, also when nothing else draws a frame
        if let Some(wait) = self.runtime().session().prep_retry_in() {
            ctx.request_repaint_after(wait);
        }
    }

    /// The background preparation waiting for the library's denoise index (it was just opened):
    /// run after this pass's denoise pump, it asks for the pass at the next pump, also when nothing
    /// else draws a frame. Once the index is made, that pass looks at the view and the wait ends.
    pub(crate) fn prep_index_wake(&self, ctx: &egui::Context, now: f64) {
        if self.runtime().session().prep_waits_for_denoise_index() {
            ctx.request_repaint_after(panels::denoise::next_pump_in(self, now));
        }
    }

    /// AI masks: apply finished background requests (clicks, descriptions, detail passes) and
    /// show their errors; start a zoomed-in detail pass once the clicking stops
    /// (`ui.detail_due`); watch the model download. Never waits for the model.
    fn ai_mask_detail(&mut self, ctx: &egui::Context, now: f64) {
        let polled = self.runtime_mut().session_mut().segment_poll();
        if polled.changed {
            ctx.request_repaint();
        }
        if let Some(mask) = polled.refine {
            // (a new selection from a click or a description shows by the overlay rule while its
            // mask has no settings: `panels::detail::overlay_mask`)
            self.ui.detail_due = Some((now + 0.3, mask));
        }
        if let Some(e) = polled.messages.into_iter().last() {
            self.ai_error(ctx, e, None);
        }
        let seg = &self.runtime().session().segmenter;
        if seg.busy() || seg.pending_clicks().is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        let download = seg.download_status();
        if download.running {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        // a download finishing while its dialog is closed: say so once
        if self.ui.sam_downloading && !download.running {
            self.ui.sam_downloading = false;
            let open = matches!(self.ui.dialog, Some(state::Dialog::SamModel { .. }));
            match sam_download_ended(&download) {
                _ if open => {}
                Some((text, true)) => self.toast_error(ctx, text),
                Some((text, false)) => self.toast(ctx, text),
                None => {}
            }
        }
        if let Some((due, mask)) = self.ui.detail_due {
            if now >= due && !self.runtime().session().segmenter.busy() && !self.runtime().session().segmenter.detail_busy() {
                self.ui.detail_due = None;
                if let Err(e) = self.run("mask.refineDetail", serde_json::json!({"id": mask})) {
                    log::warn!("detail pass: {e}");
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            }
        }
        if self.runtime().session().segmenter.detail_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    /// An AI mask error: when the model isn't installed, the dialog that offers to download it
    /// (`then`: the AI mask to start afterwards); otherwise a toast. Decided on the error's kind
    /// ([`ErrorKind::ModelMissing`]), not its words.
    pub fn ai_error(&mut self, ctx: &egui::Context, e: impl Into<CommandError>, then: Option<(&str, &str)>) {
        let e = e.into();
        if lightcraft_engine::segment::Segmenter::AVAILABLE && e.kind == ErrorKind::ModelMissing(AiModel::Sam3) {
            self.offer_sam_download(then);
        } else {
            self.toast_error(ctx, e.message);
        }
    }

    /// Open the dialog offering the SAM 3 download (never downloads by itself).
    pub fn offer_sam_download(&mut self, then: Option<(&str, &str)>) {
        if self.ui.dialog.is_none() || matches!(self.ui.dialog, Some(state::Dialog::SamModel { .. })) {
            self.ui.dialog = Some(state::Dialog::SamModel { then: then.map(|(k, o)| (k.to_string(), o.to_string())), error: None });
        }
    }

    /// A toast for an error the user has to read and act on (stays [`ERROR_TOAST_SECONDS`]).
    pub fn toast_error(&mut self, _ctx: &egui::Context, text: impl Into<String>) {
        let until = self.tick_now() + ERROR_TOAST_SECONDS;
        self.ui.toast = Some((text.into(), until, None));
    }

    /// The process is about to end (settings and library are saved by then): make sure nothing is
    /// inside the GPU driver when it does (issue #620: a render running on a worker thread while
    /// the process exits crashes in the driver). No GPU work starts from here on; the render
    /// workers get up to `timeout` to finish their jobs, and what is left of it goes to GPU work
    /// on other threads (export, denoise). A device warm-up still inside the driver can't be given
    /// up on, so it is waited for past `timeout`, up to [`WARM_UP_EXIT_WAIT`]. `false`: a deadline
    /// passed first (the host exits anyway). The app renders nothing afterwards.
    pub fn shutdown(&mut self, timeout: std::time::Duration) -> bool {
        lightcraft_engine::gpu::begin_shutdown();
        #[cfg(not(target_arch = "wasm32"))]
        let t0 = std::time::Instant::now();
        let stopped = self.renderer.shutdown(timeout);
        #[cfg(not(target_arch = "wasm32"))]
        let timeout = timeout.saturating_sub(t0.elapsed());
        let idle = lightcraft_engine::gpu::wait_idle(timeout);
        // The device warm-up is not a render that can be given up on: it can't be called off once
        // it is inside the driver, and a process that ends meanwhile blocks in the Vulkan loader's
        // teardown until it leaves, then crashes there (issue #620: a quit while a slow device
        // start-up was still loading the driver). So it gets the time it needs, past `timeout`
        // (bounded), as dropping the app gives it when the process ends without this.
        #[cfg(not(target_arch = "wasm32"))]
        let idle = lightcraft_engine::gpu::wait_warm_up(WARM_UP_EXIT_WAIT) && idle;
        stopped && idle
    }

    /// Background and queue work. Called before layout on every host pass and, while the window is
    /// hidden, from `Context::run_logic`. It may read the refreshed viewport fields only: never
    /// `i.time`, events, keys or dropped files.
    pub fn logic(&mut self, ctx: &egui::Context) {
        self.drain_ui_completions(ctx);
        self.sync_prep_settings();
        i18n::set_language(self.ui.language);
        // The fork's AccessKit root language and bidi runs follow the locale; presentation only.
        // Compare against the cached string: `Context::language()` allocates on every call, and
        // this runs on every UI pass and every hidden logic tick.
        let language = self.ui.language.code();
        if self.accesskit_language.as_deref() != Some(language) {
            ctx.set_language(Some(language.to_owned()));
            self.accesskit_language = Some(language.to_owned());
        }
        let t0 = monotonic_ms();
        self.note_max_texture_side(ctx);
        self.note_shot_geometry(ctx);
        self.ensure_fonts(ctx);
        // Applying the theme belongs to logic: a host that only calls `logic` (and every hidden
        // tick) must see an Appearance Mode / system-theme change, and the UI pass that follows
        // then draws with the new visuals. `ui` keeps its own call for a settings change made by
        // a command during the same pass; it is a no-op when the theme already matches.
        self.sync_theme(ctx);
        // (also here, for a view changed without a command)
        self.forget_person_from_outside_loupe();
        self.logic_background(ctx);
        self.perf.logic_ms = monotonic_ms() - t0;
    }

    /// Frame timings once layout is done (`t0`: when layout started).
    fn end_frame(&mut self, ctx: &egui::Context, t0: f64) {
        if self.ui.frame_rate {
            frame_rate::show(ctx, self);
        } else {
            frame_rate::forget(ctx);
        }
        panels::detail::target::frame_end(self, ctx);
        panels::edit::wheel_pointer_frame_end(ctx);
        panels::right::forget_stale_enter_keywords(self, ctx);
        ctx.output(|o| {
            for c in &o.commands {
                if let egui::OutputCommand::CopyText(text) = c {
                    self.copied = Some(text.clone());
                }
            }
        });
        self.perf.frame_ms = monotonic_ms() - t0;
        self.perf.update_ms = self.perf.logic_ms + self.perf.frame_ms;
        self.perf.max_update_ms = self.perf.max_update_ms.max(self.perf.update_ms);
    }

    /// Ends drags that must not go on, before any panel or dialog sees the frame: Esc gives up a
    /// drag and is taken, so a dialog open over it doesn't also close; and a drag outlives its
    /// button in no layout (full screen and the slideshow don't run the panels that end it).
    /// The frame a button is released in is left to the drop targets, except in full screen, which has none.
    fn end_drags(&mut self, ctx: &egui::Context) {
        if self.drawing_offscreen {
            return;
        }
        let escape_requested = std::mem::take(&mut self.drop_cancel_requested);
        if !self.ui.drag_active() {
            return;
        }
        let (esc, down, released) = ctx.input(|i| (i.key_pressed(egui::Key::Escape), i.pointer.any_down(), i.pointer.any_released()));
        let esc = escape_requested || esc;
        // a release is left to the drop targets, except in full screen, where there are none: the
        // drag ends on that frame, so an Esc on the next one can't find it still going
        if !esc && (down || (released && !self.ui.fullscreen)) {
            return;
        }
        if esc {
            widgets::take_escape(ctx);
        }
        if self.ui.dragging_album.take().is_some() {
            panels::left::forget_hover(self, ctx);
        }
        self.ui.dragging_photos = None;
        self.ui.dragging_section = None;
        self.ui.dragging_keyword = None;
    }

    /// Lay out the whole window: input/setup for the known UI phase, then presentation, then the
    /// frame bookkeeping. A hidden `run_logic` never reaches this.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        i18n::set_language(self.ui.language);
        let ctx = ui.ctx().clone();
        self.drain_ui_completions(&ctx);
        if !self.fonts_ready {
            ctx.request_repaint();
            return;
        }
        self.sync_theme(&ctx);
        crate::shortcuts::hold_alt_digits(self, &ctx);
        self.ui_pass(&ctx);
        self.draw_window(ui);
        crate::shortcuts::finish_deferred(self, &ctx);
        self.capture_ui_completion(&ctx);
    }
}

/// The app's first frame starts the GPU device warm-up (`app.gpu`), on a thread that loads the
/// driver. A process that ends while it does crashes inside the driver (issue #620; in CI, tests
/// killed by SIGSEGV after they had passed). The window ends through [`LightcraftApp::shutdown`],
/// which decides that itself; any other end (a test returning, a headless run) passes through here
/// first, so it waits for the warm-up, bounded. (Native only: there is no warm-up thread on the web,
/// and the web host moves fields out of the app.)
#[cfg(not(target_arch = "wasm32"))]
impl Drop for LightcraftApp {
    fn drop(&mut self) {
        if !lightcraft_engine::gpu::shutting_down() {
            let _ = lightcraft_engine::gpu::wait_warm_up(WARM_UP_EXIT_WAIT);
        }
    }
}

/// How long ending the process waits for a device warm-up still inside the driver
/// ([`LightcraftApp::shutdown`], and dropping the app without it).
#[cfg(not(target_arch = "wasm32"))]
const WARM_UP_EXIT_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// "Found 3 faces in 2 photos" for a `faces.detect` result.
pub(crate) fn detect_summary(v: &Value) -> String {
    let photos = v["photos"].as_array().map(Vec::as_slice).unwrap_or_default();
    let counts: Vec<usize> = photos.iter().map(|p| p["faces"].as_array().map_or(0, Vec::len)).collect();
    let (faces, with) = (counts.iter().sum::<usize>(), counts.iter().filter(|n| **n > 0).count());
    let plural = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    match (faces, photos.len()) {
        (0, 1) => "No faces found".into(),
        (0, n) => format!("No faces found in {}", plural(n, "photo")),
        (f, 1) => format!("Found {}", plural(f, "face")),
        (f, _) => format!("Found {} in {}", plural(f, "face"), plural(with, "photo")),
    }
}

/// How many photos `photo.readMetadataFromFile` couldn't read, and the first one's reason; `None` when it read them all.
fn metadata_read_failures(v: &Value) -> Option<String> {
    let failed = v["failed"].as_array()?;
    let reason = failed.first()?["error"].as_str().unwrap_or_default();
    let n = failed.len();
    Some(i18n::tr_format!("Couldn't read metadata for {n} photo{}: {reason}", i18n::plural_s(n), n = n, reason = reason))
}

/// What to say when a SAM 3 download ended while its dialog was closed: the text, and whether it is
/// shown as an error toast. A cancel is told by `cancelled`, not by the error's words.
pub(crate) fn sam_download_ended(download: &lightcraft_engine::segment::DownloadStatus) -> Option<(String, bool)> {
    match &download.error {
        Some(_) if download.cancelled => {
            Some((crate::i18n::tr("SAM 3 download stopped: it resumes where it left off next time.").to_string(), false))
        }
        Some(e) => Some((crate::i18n::tr_format!("The SAM 3 download failed: {e}", e = e), true)),
        None if download.finished => Some((crate::i18n::tr("The SAM 3 model is installed: Object and Describe masks are ready.").to_string(), true)),
        None => None,
    }
}

/// Commands that end a Brush stroke being painted before they run ([`LightcraftApp::run_typed`]): the ones that pick
/// another mask or photo, and Undo / Redo, which change the strokes under it.
pub(crate) fn brush_stroke_ends_before(id: &str) -> bool {
    matches!(
        id,
        "mask.select"
            | "library.select"
            | "library.next"
            | "library.previous"
            | "library.up"
            | "library.down"
            | "slideshow.next"
            | "slideshow.previous"
            | "edit.undo"
            | "edit.redo"
    )
}

#[cfg(test)]
mod runtime_menu_tests {
    use super::{Caps, ShellInfo, install_runtime_for_host};
    use craft::host::target::{MenuPlacement, Os, Runtime};
    use craft::ui::runtime::windows::WindowHost;

    #[test]
    fn installed_mac_shell_menu_follows_the_host_service() {
        let mut mac = ShellInfo::default();
        mac.os = Os::Mac;
        mac.runtime = Runtime::Native;
        mac.caps = Caps::native(Os::Mac);

        for (native_menu, placement) in [(false, MenuPlacement::InWindow), (true, MenuPlacement::ScreenTop)] {
            let ctx = egui::Context::default();
            install_runtime_for_host(&ctx, mac.clone(), native_menu).unwrap();
            let installed = WindowHost::of(&ctx).shell();
            assert_eq!(installed.menu(), placement);
            assert_eq!(installed.os, Os::Mac);
            assert_eq!(installed.window.chrome, mac.window.chrome);
            assert_eq!(installed.caps, if native_menu { mac.caps } else { mac.caps.difference(Caps::NATIVE_MENU_BAR) });
        }
    }
}
