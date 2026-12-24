//! Engine-free notice and quit/exit prompt models.

use crate::host::{NoticeKind, Space};

pub const SETTINGS_FILE_PROBLEM: &str = "Settings file problem";
pub const SETTINGS_NOT_SAVED: &str = "Settings not saved";
pub const LIBRARY_UPGRADED: &str = "Library upgraded";
pub const LIBRARY_NOT_LOCKED: &str = "Library not locked";
pub const LIBRARY_NOT_OPENED: &str = "Library not opened";
pub const NOT_IMPORTED: &str = "Not imported";
pub const DRIVE_ALMOST_FULL: &str = "Drive almost full";
pub const GRAPHICS_PROBLEM: &str = "Graphics problem";
pub const CLOSED_UNEXPECTEDLY: &str = "LightCraft closed unexpectedly";
pub const CRASH_REPORTING_UNAVAILABLE: &str = "Crash reporting unavailable";
pub const MAP_SOURCE_UNAVAILABLE: &str = "Map source unavailable";
pub const XMP_SIDECARS_NOT_WRITTEN: &str = "XMP sidecars not written";

pub const DISK_NOTICE_KEY: &str = "The drive with this library's previews is almost full: {free} free of {total}. The preview cache takes {cache} and grows as the library does. To keep it smaller, set a size limit in Settings → Performance.";
pub const GPU_NOTICE_KEY: &str = "No graphics processor found: Craftone renders on the CPU, which is much slower. Details in Help → System Info.";
pub const GPU_NOTICE_NIXOS_KEY: &str = "On NixOS, start it from `nix develop`.";

pub const QUIT_TASKS_TITLE: &str = "Quit while tasks are running?";
pub const QUIT_UNSAVED_TITLE: &str = "Quit with unsaved changes?";
pub const QUIT_TASKS_ONE_KEY: &str = "1 task is still running: {names}. Quitting stops it.";
pub const QUIT_TASKS_MANY_KEY: &str = "{n} tasks are still running: {names}. Quitting stops them.";
pub const QUIT_UNSAVED_KEY: &str = "{n} change{} couldn't be written to disk: {e}\nIf you quit now, {} lost.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub heading: &'static str,
    pub text: String,
}

impl Notice {
    pub fn new(heading: &'static str, text: impl Into<String>) -> Self {
        Self { heading, text: text.into() }
    }
}

/// Whether the active prompt or queued notice owns pointer and keyboard input.
pub fn blocks_input(quit_prompt: bool, notice_queued: bool) -> bool {
    quit_prompt || notice_queued
}

pub fn heading(kind: NoticeKind) -> &'static str {
    match kind {
        NoticeKind::Upgraded => LIBRARY_UPGRADED,
        NoticeKind::Unlocked => LIBRARY_NOT_LOCKED,
        NoticeKind::Settings => SETTINGS_FILE_PROBLEM,
        NoticeKind::MapSource => MAP_SOURCE_UNAVAILABLE,
        NoticeKind::Sidecars => XMP_SIDECARS_NOT_WRITTEN,
    }
}

/// Bytes in plain words: "12.3 GB", "850 MB" (binary units, as the cache size choices).
pub fn size_words(bytes: u64) -> String {
    const GB: f64 = (1u64 << 30) as f64;
    const MB: f64 = (1u64 << 20) as f64;
    let b = bytes as f64;
    if b >= 100.0 * GB {
        format!("{:.0} GB", b / GB)
    } else if b >= GB {
        format!("{:.1} GB", b / GB)
    } else {
        format!("{:.0} MB", b / MB)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskSpaceNotice {
    pub free: String,
    pub total: String,
    pub cache: String,
}

impl DiskSpaceNotice {
    pub fn from_space(space: &Space) -> Self {
        Self { free: size_words(space.available), total: size_words(space.total), cache: size_words(space.cache) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuNotice {
    pub nixos: bool,
}

impl GpuNotice {
    /// Only a missing adapter at startup is worth a notice; preference-disabled, software-skipped
    /// and later failures remain in Settings/System Info.
    pub fn from_reason(reason: Option<&str>, enabled: bool) -> Option<Self> {
        if !enabled || !reason?.starts_with("no GPU adapter") {
            return None;
        }
        Some(Self { nixos: cfg!(target_os = "linux") })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptKind {
    QuitTasks,
    QuitUnsaved,
    Notice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptAction {
    Dismiss,
    SaveAndQuit,
    QuitAnyway,
    Cancel,
    OpenSettings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PromptButton {
    pub id: &'static str,
    pub label_key: &'static str,
    pub action: PromptAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptModel {
    pub id: &'static str,
    pub title_key: &'static str,
    pub text: String,
    pub buttons: Vec<PromptButton>,
    pub cancel_index: usize,
    pub kind: PromptKind,
}

impl PromptModel {
    pub fn tasks(text: impl Into<String>) -> Self {
        Self {
            id: "quit-tasks",
            title_key: QUIT_TASKS_TITLE,
            text: text.into(),
            buttons: vec![
                PromptButton { id: "quitAnyway", label_key: "Quit Anyway", action: PromptAction::QuitAnyway },
                PromptButton { id: "quitCancel", label_key: "Cancel", action: PromptAction::Cancel },
            ],
            cancel_index: 1,
            kind: PromptKind::QuitTasks,
        }
    }

    pub fn unsaved(text: impl Into<String>) -> Self {
        Self {
            id: "quit-unsaved",
            title_key: QUIT_UNSAVED_TITLE,
            text: text.into(),
            buttons: vec![
                PromptButton { id: "quitRetry", label_key: "Try Saving Again", action: PromptAction::SaveAndQuit },
                PromptButton { id: "quitAnyway", label_key: "Quit Anyway", action: PromptAction::QuitAnyway },
                PromptButton { id: "quitCancel", label_key: "Cancel", action: PromptAction::Cancel },
            ],
            cancel_index: 2,
            kind: PromptKind::QuitUnsaved,
        }
    }

    pub fn notice(title_key: &'static str, text: impl Into<String>) -> Self {
        Self {
            id: "settings-notice",
            title_key,
            text: text.into(),
            buttons: vec![PromptButton { id: "noticeOk", label_key: "OK", action: PromptAction::Dismiss }],
            cancel_index: 0,
            kind: PromptKind::Notice,
        }
    }

    pub fn disk_notice(title_key: &'static str, text: impl Into<String>) -> Self {
        Self {
            id: "settings-notice",
            title_key,
            text: text.into(),
            buttons: vec![
                PromptButton { id: "noticeSettings", label_key: "Open Performance Settings", action: PromptAction::OpenSettings },
                PromptButton { id: "noticeOk", label_key: "OK", action: PromptAction::Dismiss },
            ],
            cancel_index: 1,
            kind: PromptKind::Notice,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_prompt_buttons_keep_the_safe_choice() {
        assert_eq!(size_words(1 << 30), "1.0 GB");
        assert_eq!(size_words(500 << 30), "500 GB");
        assert_eq!(size_words(1 << 20), "1 MB");
        let unsaved = PromptModel::unsaved("couldn't save");
        assert_eq!(unsaved.buttons[unsaved.cancel_index].action, PromptAction::Cancel);
        let disk = PromptModel::disk_notice(DRIVE_ALMOST_FULL, "low");
        assert_eq!(disk.buttons[disk.cancel_index].action, PromptAction::Dismiss);
        assert!(GpuNotice::from_reason(Some("no GPU adapter among Vulkan"), true).is_some());
        assert!(GpuNotice::from_reason(Some("disabled by LIGHTCRAFT_GPU=0"), true).is_none());
        assert!(blocks_input(false, true));
        assert!(!blocks_input(false, false));
    }
}
