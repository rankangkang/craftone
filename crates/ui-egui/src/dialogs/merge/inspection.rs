//! Host 100% comparison state: profile conversion, texture upload and comparison slices.

use std::sync::Arc;

use lightcraft_engine::merge::Comparison;
use lightcraft_workspace_ui::dialogs::merge::inspection::Frame;

use super::MergeDialog;

#[derive(Default)]
pub(super) struct Inspect {
    pub images: Option<Box<Comparison>>,
    pub center: Option<[f64; 2]>,
    pub size: [usize; 2],
    pub frame: Option<Frame>,
}

/// Borrows the host-owned comparison inputs while the workspace view draws.
pub(super) struct HostBridge<'a> {
    pub inspect: &'a mut Inspect,
    pub preview: &'a mut Option<(egui::TextureHandle, [usize; 2], MergeDialog, serde_json::Value)>,
    pub preview_pixels: &'a mut Option<Arc<egui::ColorImage>>,
    pub renderer: &'a mut crate::render::Renderer,
}

impl HostBridge<'_> {
    pub(super) fn master_size(&self) -> [usize; 2] {
        self.inspect.images.as_ref().map_or([0, 0], |images| [images.master.width, images.master.height])
    }

    pub(super) fn frame(&self) -> Option<Frame> {
        self.inspect.frame
    }

    pub(super) fn refresh(&mut self, _ctx: &egui::Context, center: [f64; 2], pane: [usize; 2]) -> Option<Frame> {
        let images = self.inspect.images.as_deref()?;
        let source_covers = images.source_point(center).is_some();
        let mut image = images.view(center, pane);
        if let Some(display) = self.renderer.display()
            && let Err(error) = display.profile.from_srgb(&mut image)
        {
            log::warn!("display profile: {error}");
        }
        let size = [image.width, image.height];
        let color = Arc::new(egui::ColorImage::from_rgba_unmultiplied(size, &image.as_bytes()));
        let (texture, dimensions, _, _) = self.preview.as_mut()?;
        texture.set(color.clone(), egui::TextureOptions::NEAREST);
        *dimensions = size;
        *self.preview_pixels = Some(color);
        let frame = Frame { texture: texture.id(), size, source_covers };
        self.inspect.frame = Some(frame);
        Some(frame)
    }
}
