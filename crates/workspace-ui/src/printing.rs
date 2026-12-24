//! Clip a rotated or straight thumbnail to the print cell.
use egui::{Color32, Pos2, Rect, pos2};
pub fn paint(painter: &egui::Painter, avail: Rect, shown: Rect, rotated: bool, tex: Option<egui::TextureId>, has_photo: bool) {
    let clip = painter.with_clip_rect(avail.intersect(painter.clip_rect()));
    match tex {
        Some(id) => {
            let mut mesh = egui::Mesh::with_texture(id);
            // an unturned quad maps the texture straight; a turned one (a quarter clockwise) takes
            // the left edge to the top
            let uv: [Pos2; 4] = if rotated {
                [pos2(0.0, 1.0), pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0)]
            } else {
                [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)]
            };
            let corners = [shown.left_top(), shown.right_top(), shown.right_bottom(), shown.left_bottom()];
            for (pos, uv) in corners.into_iter().zip(uv) {
                mesh.vertices.push(egui::epaint::Vertex { pos, uv, color: Color32::WHITE });
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3]);
            clip.add(egui::Shape::mesh(mesh));
        }
        None => {
            // the page is paper in every theme (its colour is the print's, not the theme's), so
            // these stay fixed greys: a photo still to come, and an empty cell
            clip.rect_filled(shown, 0.0, if has_photo { Color32::from_gray(52) } else { Color32::from_gray(200) });
        }
    }
}

/// The folder the Folder selector was set to, and whether it was set at all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SaveFolder {
    /// Nothing picked yet: Save over an existing name keeps that template's folder.
    #[default]
    Unpicked,
    /// User Templates, picked: the template has no folder of its own.
    User,
    /// One of the user's folders, picked.
    Named(String),
}

impl SaveFolder {
    /// The folder a Save sends: `None` when nothing was picked (the engine then keeps a replaced template's folder, or
    /// makes a new one with none), a name when one was, and `Some(None)` for User Templates — the explicit clear.
    pub fn sent(&self) -> Option<Option<&str>> {
        match self {
            SaveFolder::Unpicked => None,
            SaveFolder::User => Some(None),
            SaveFolder::Named(name) => Some(Some(name.as_str())),
        }
    }
}
