//! SDK interaction targets shared with the independent workspace.
pub(crate) use lightcraft_workspace_ui::target::*;

use egui::{Context, Id};
use lightcraft_catalog::PhotoId;
use lightcraft_workspace_api::{PhotoRef, detail::InteractionOwner};

use crate::LightcraftApp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GestureKind {
    MaskHandle,
    Brush,
    SpotMove,
    SpotPaint,
    LensBlurArea,
    Eye,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GestureMeta {
    pub kind: GestureKind,
    pub photo: PhotoRef,
    pub owner: Option<InteractionOwner>,
}

fn meta_key() -> Id {
    Id::unique("detail-gesture-meta")
}

fn library_key() -> Id {
    Id::unique("detail-library-generation")
}

pub(crate) fn remember_library(ctx: &Context, generation: u64) {
    ctx.data_mut(|d| {
        d.insert_temp(library_key(), generation);
    });
}

pub(crate) fn library(ctx: &Context) -> u64 {
    ctx.data(|d| d.get_temp::<u64>(library_key())).unwrap_or(0)
}

pub(crate) fn gesture_meta(ctx: &Context, kind: GestureKind) -> Option<GestureMeta> {
    ctx.data(|d| d.get_temp::<GestureMeta>(meta_key())).filter(|m| m.kind == kind)
}

pub(crate) fn remember_gesture(ctx: &Context, meta: Option<GestureMeta>) {
    match meta {
        Some(meta) => {
            ctx.data_mut(|d| {
                d.insert_temp(meta_key(), meta);
            });
        }
        None => {
            ctx.data_mut(|d| {
                d.remove::<GestureMeta>(meta_key());
            });
        }
    }
}

pub(crate) fn photo_ref(app: &LightcraftApp, id: PhotoId) -> PhotoRef {
    PhotoRef { library: app.runtime().library_generation(), id: id.0 }
}

pub(crate) fn active_photo(app: &LightcraftApp) -> Option<PhotoRef> {
    app.runtime().active_photo_id().map(|id| photo_ref(app, id))
}

pub(crate) fn interaction_owner(app: &LightcraftApp, photo: PhotoRef, result: &serde_json::Value) -> Option<InteractionOwner> {
    let serial = result.get("interaction").and_then(serde_json::Value::as_u64).or_else(|| app.runtime().interaction_serial())?;
    (serial > 0).then_some(InteractionOwner { photo, serial })
}

pub(crate) fn run_commands(app: &mut LightcraftApp, commands: Vec<(&'static str, serde_json::Value)>) -> Result<serde_json::Value, String> {
    let mut out = serde_json::Value::Null;
    for (id, params) in commands {
        out = app.run(id, params)?;
    }
    Ok(out)
}

pub(crate) fn overlay_mode(mode: crate::state::ToolOverlay) -> lightcraft_workspace_api::tool_overlay::Mode {
    use crate::state::ToolOverlay;
    use lightcraft_workspace_api::tool_overlay::Mode;
    match mode {
        ToolOverlay::Auto => Mode::Auto,
        ToolOverlay::Always => Mode::Always,
        ToolOverlay::Selected => Mode::Selected,
        ToolOverlay::Never => Mode::Never,
    }
}
