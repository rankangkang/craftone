//! What's New rendered from the pure parsed release-note blocks.

use egui::{RichText, Ui};
use lightcraft_workspace_api::dialogs::common::WhatsNewBlock;

use crate::theme::Tokens;

use super::shell;

/// What's New's scrolling blocks. The host supplies blocks already translated and stripped of
/// Markdown; a measuring pass only lays them out.
pub fn body(ui: &mut Ui, blocks: &[WhatsNewBlock]) {
    let t = Tokens::get(ui.ctx());
    egui::ScrollArea::vertical().max_height(shell::list_height(ui, 460.0)).auto_shrink([false, true]).show(ui, |ui| {
        for block in blocks {
            match block {
                WhatsNewBlock::Change(h) => {
                    ui.add_space(6.0);
                    ui.label(RichText::new(h.as_str()).font(t.semibold(12.5)).color(t.text));
                }
                WhatsNewBlock::Release(h) => {
                    ui.add_space(8.0);
                    ui.label(RichText::new(h.as_str()).font(t.semibold(14.0)).color(t.text));
                }
                WhatsNewBlock::Bullet(b) => {
                    ui.label(RichText::new(format!("•  {b}")).color(t.text_label));
                }
                WhatsNewBlock::Paragraph(p) => {
                    ui.label(RichText::new(p.as_str()).color(t.text_label));
                }
            }
        }
    });
}
