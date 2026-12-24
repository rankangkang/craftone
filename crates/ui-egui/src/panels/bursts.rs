//! Host adapter for Window ▸ Bursts.
//!
//! The grouping cache and command mapping live in `lightcraft-workspace-runtime`, the model and
//! drop plan in `lightcraft-workspace-api`, and the panel surface in `lightcraft-workspace-ui`.
//! This module supplies the host's thumbnail textures, drag state, auto-scroll, hints and toasts.

use std::sync::Arc;

use egui::{TextureId, Vec2, vec2};
use lightcraft_catalog::PhotoId;
use lightcraft_workspace_api::bursts::{Action, PhotoInfo};
use lightcraft_workspace_runtime::bursts as bursts_runtime;
use lightcraft_workspace_ui::{bursts as bursts_view, labels::Labels};

use crate::LightcraftApp;

/// The bursts shown, by the view's generation (which follows every catalog change).
pub type Shown = lightcraft_workspace_api::bursts::Shown;

/// Every burst of the library: its number → its photos, pick first.
pub type All = lightcraft_workspace_api::bursts::All;

fn words(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("workspace-bursts-words");
    if let Some((_, text)) = ctx.data(|data| data.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return text;
    }
    let text = Arc::new(Labels::new(bursts_view::KEYS.iter().map(|key| {
        let value = match *key {
            "{n} photo{}" => crate::i18n::tr_format!("{n} photo{}", "{}", n = "{n}"),
            other => crate::i18n::tr(other).to_owned(),
        };
        (*key, value)
    })));
    ctx.data_mut(|data| data.insert_temp(id, (language, text.clone())));
    text
}

struct Host<'a> {
    app: &'a mut LightcraftApp,
}

impl bursts_view::Host for Host<'_> {
    fn auto_scroll(&mut self, ui: &egui::Ui) {
        super::left::drag_auto_scroll(self.app, ui);
    }

    fn photo(&mut self, id: u64) -> Option<PhotoInfo> {
        bursts_runtime::photo(self.app.runtime().session(), id)
    }

    fn thumbnail(&mut self, id: u64, cell_px: usize) -> Option<(TextureId, Vec2)> {
        let photo = PhotoId(id);
        if self.app.renderer.thumb(photo).is_none() && !self.app.renderer.is_pending(crate::render::Slot::Thumb(photo)) {
            super::grid::request_thumb(self.app, photo, cell_px, 12);
        }
        self.app.renderer.thumb(photo).map(|tex| (tex.tex.id(), vec2(tex.size[0] as f32, tex.size[1] as f32)))
    }

    fn drag_hint(&mut self, ctx: &egui::Context, text: String) {
        super::grid::drag_hint(ctx, text);
    }
}

pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let (shown, all) = {
        let (runtime, caches) = app.split_runtime_caches();
        bursts_runtime::Cache::read(&mut caches.bursts, runtime.session_mut())
    };
    let drag = app.ui.dragging_photos.as_ref().map(|ids| bursts_runtime::drag(app.runtime().session(), ids));
    let model = bursts_view::Model { shown: shown.clone(), all: all.clone(), drag };
    let text = words(ui.ctx());
    let output = {
        let mut host = Host { app };
        bursts_view::panel(ui, &model, &mut host, &text)
    };
    let ctx = ui.ctx().clone();
    for action in output.actions {
        match action {
            Action::StartDrag(ids) => app.ui.dragging_photos = Some(ids),
            Action::EndDrag => app.ui.dragging_photos = None,
            Action::Drop { .. } => {
                match bursts_runtime::commands(app.runtime().session(), &action, &all, &shown) {
                    Ok(commands) => {
                        for (id, params) in commands {
                            if let Err(error) = app.run(id, params) {
                                app.toast(&ctx, error);
                            }
                        }
                    }
                    Err(error) => {
                        let message = if error == "Only photos Assisted Culling scored can be in a burst: run Photo → Assisted Culling… on them first"
                        {
                            crate::i18n::tr(&error).to_owned()
                        } else {
                            error
                        };
                        app.toast(&ctx, message);
                    }
                }
                app.ui.dragging_photos = None;
            }
            Action::Select(_) => {
                if let Ok(commands) = bursts_runtime::commands(app.runtime().session(), &action, &all, &shown) {
                    for (id, params) in commands {
                        let _ = app.run(id, params);
                    }
                }
            }
        }
    }
}
