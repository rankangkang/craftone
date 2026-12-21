//! Preview-only raws rechecked when a library opens (issue #662): a raw imported while its format
//! couldn't be decoded is probed again when the library opens in another LightCraft version (see
//! `lightcraft_engine::cmd::recheck`). The probe runs on a worker thread, so opening never waits
//! for it; the result is applied back here, unless another library was opened meanwhile.

use lightcraft_workspace_runtime::maintenance::Check;

use crate::LightcraftApp;

/// The activity stack's label while the files are read.
pub const LABEL: &str = "Checking raw files";

/// Once per opened library (called every frame): start the recheck when it has stale photos.
pub fn tick(app: &mut LightcraftApp) {
    let library = app.runtime().library_generation();
    if app.ui.rechecked_library == Some(library) {
        return;
    }
    app.ui.rechecked_library = Some(library);
    let Some(work) = Check::raw(app.runtime_mut().session_mut()) else { return };
    if let Err(e) = crate::tasks::submit(app, LABEL, work, Default::default()) {
        log::warn!("{e}");
    }
}

pub(crate) fn finish(app: &mut LightcraftApp, ctx: &egui::Context, result: Result<usize, String>) {
    match result {
        Ok(1) => app.toast(ctx, crate::i18n::tr("1 raw can now be developed from its raw data")),
        Ok(n) if n > 1 => app.toast(ctx, crate::i18n::tr_format!("{n} raws can now be developed from their raw data", n = n)),
        Ok(_) => {}
        Err(e) => log::warn!("recheck of preview-only raws: {e}"),
    }
}
