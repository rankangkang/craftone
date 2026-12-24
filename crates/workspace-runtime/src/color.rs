//! Top-level Color adjustment snapshots.
use std::sync::Arc;

use lightcraft_engine::{Session, develop::DevelopSettings};
use lightcraft_workspace_api::{PhotoRef, color::Color};

const COLOR: [&str; 2] = ["color.vibrance", "color.saturation"];

struct Snapshot {
    photo: PhotoRef,
    settings: Arc<DevelopSettings>,
    view: Arc<Color>,
}

/// Bounded single-snapshot cache for the top-level Color section.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, photo: PhotoRef) -> Option<Arc<Color>> {
        let id = crate::photos::resolve(s, photo).ok()?;
        let settings = s.develop_of(id)?;
        if let Some(old) = &self.snapshot
            && old.photo == photo
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let view = Arc::new(build(photo, &settings));
        self.snapshot = Some(Snapshot { photo, settings, view: view.clone() });
        Some(view)
    }
}

/// Uncached read for adapters and tests that already hold a live session.
pub fn read(s: &Session, photo: PhotoRef) -> Option<Color> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    Some(build(photo, &settings))
}

fn build(photo: PhotoRef, d: &DevelopSettings) -> Color {
    let scalars = COLOR.iter().filter_map(|id| crate::edit::scalar(d, id, true)).collect();
    Color { photo, scalars }
}
