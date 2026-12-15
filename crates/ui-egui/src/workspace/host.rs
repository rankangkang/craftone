//! One composition path. Platform services remain in the executable that
//! owns the device, browser storage or the snapshot output directory.
use crate::{LightcraftApp, Services};
use lightcraft_engine::Session;

pub enum Host {
    Desktop { native_menu: bool, precision: bool, hdr_disabled: bool },
    Browser { chinese_font: Vec<u8> },
    Snapshot,
}
impl Host {
    pub fn attach(self, mut session: Session, services: Services) -> LightcraftApp {
        if matches!(self, Self::Browser { .. }) {
            session.media.preview_capacity = 3;
        }
        let mut app = LightcraftApp::new_workspace(session, services);
        match self {
            Self::Desktop { native_menu, precision, hdr_disabled } => {
                app.native_menu = native_menu;
                app.integrated_titlebar = cfg!(target_os = "macos");
                app.precision.available = precision;
                app.precision.hdr_disabled = hdr_disabled;
                app.gpu_notice = true;
                app.disk_space_notice = true;
            }
            Self::Browser { chinese_font } => app = app.with_chinese_font(chinese_font),
            Self::Snapshot => {
                app.ui.settings.gpu = false;
                crate::panels::empty_library::open_on_empty_library(&mut app);
            }
        }
        app
    }
}
