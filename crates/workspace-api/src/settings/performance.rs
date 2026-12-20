//! Performance settings read models and typed actions.
//!
//! Disk walks, GPU probing, folder pickers and the actual preference or command application stay
//! in the runtime and host; the workspace UI only lays out these values and emits actions.

/// Preview cache sizes offered (MB; 0 = automatic: room for every photo of the library).
pub const CACHE_SIZES: [u32; 8] = [512, 1024, 2048, 4096, 8192, 51_200, 204_800, 0];
/// Preview size limits offered in Settings › Performance (0 = Automatic).
pub const PREVIEW_LIMITS: [u32; 5] = [0, 1600, 2560, 3840, 5120];
/// Memory budgets offered in Settings › Performance (0 = Automatic).
pub const MEMORY_LIMITS_MB: [u32; 5] = [0, 512, 1024, 2048, 4096];
/// Hot pixel limits offered in Settings › Performance (percent of a raw's photosites).
pub const HOT_PIXEL_LIMITS: [f32; 5] = [0.05, 0.1, 0.2, 0.5, 1.0];
pub const HOT_PIXEL_LIMIT_DEFAULT: f32 = 0.2;
/// Days untouched Local photos may be kept before they are forgotten.
pub const FORGET_LOCAL_DAYS: [u32; 5] = [0, 7, 30, 90, 365];
/// Photos ahead offered for culling and library preparation.
pub const PREP_AHEAD_LIBRARY: [u8; 5] = [0, 3, 5, 10, 20];
/// Photos ahead offered for editing preparation.
pub const PREP_AHEAD_DEVELOP: [u8; 5] = [0, 1, 2, 3, 5];

/// The cache size limit saved in the settings, as an option of its own when the list doesn't offer
/// it (set through `library.preferences`, or by an older version): its value and label.
pub fn custom_cache_option(cur: u32) -> Option<(u32, String)> {
    if cur == 0 || CACHE_SIZES.contains(&cur) {
        return None;
    }
    let label = if cur.is_multiple_of(1024) { format!("{} GB", cur / 1024) } else { format!("{cur} MB") };
    Some((cur, label))
}

/// The preview cache subsection read model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewCacheSettings {
    pub cache_mb: u32,
    pub automatic_gb: u64,
    pub used_bytes: Option<u64>,
}

/// What happens to smart previews already built when their folder changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SmartPreviewExisting {
    #[default]
    Move,
    Leave,
    Discard,
}

impl SmartPreviewExisting {
    pub fn id(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Leave => "leave",
            Self::Discard => "discard",
        }
    }
}

/// The smart previews folder read model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmartPreviewLocation {
    pub path: String,
    pub available: bool,
    pub custom: bool,
    pub count: u64,
    pub bytes: u64,
    /// Host-translated summary line when the folder is available.
    pub summary: String,
    pub existing: SmartPreviewExisting,
    pub can_pick: bool,
}

/// Which photos a preparation mode readies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrepScope {
    #[default]
    All,
    Marked,
    OnScreen,
}

impl PrepScope {
    pub const ALL: [Self; 3] = [Self::All, Self::Marked, Self::OnScreen];

    pub fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Marked => "marked",
            Self::OnScreen => "onScreen",
        }
    }
}

/// The preparation modes on the Performance tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrepMode {
    Culling,
    Library,
}

impl PrepMode {
    pub fn key(self) -> &'static str {
        match self {
            Self::Culling => "culling",
            Self::Library => "library",
        }
    }
}

/// One browsing mode's background preparation settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModePrep {
    pub previews: bool,
    pub ahead: u8,
    /// Eye focus strip photos ahead (not shown in Settings, preserved across edits).
    pub eye_ahead: u8,
    pub scope: PrepScope,
}

impl Default for ModePrep {
    fn default() -> Self {
        Self { previews: true, ahead: 5, eye_ahead: 8, scope: PrepScope::All }
    }
}

/// Background preparation settings shown on the Performance tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrepSettings {
    pub culling: ModePrep,
    pub library: ModePrep,
    pub develop_ahead: u8,
    pub develop_scope: PrepScope,
}

impl Default for PrepSettings {
    fn default() -> Self {
        Self { culling: ModePrep::default(), library: ModePrep::default(), develop_ahead: 2, develop_scope: PrepScope::All }
    }
}

/// Where AI masks run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AiMaskRunOn {
    #[default]
    Auto,
    Cpu,
}

impl AiMaskRunOn {
    pub fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Cpu => "cpu",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        match id {
            "auto" => Some(Self::Auto),
            "cpu" => Some(Self::Cpu),
            _ => None,
        }
    }
}

/// The AI mask status lines (host-translated display strings).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiMasksSettings {
    pub run_on: AiMaskRunOn,
    pub device: String,
    pub last_photo: String,
}

/// Everything the Performance tab displays and edits.
#[derive(Clone, Debug, PartialEq)]
pub struct PerformanceSettings {
    /// The Windows DirectComposition preference; `None` off Windows.
    pub compose_window: Option<bool>,
    pub gpu_enabled: bool,
    /// The GPU device is still being created on another thread.
    pub gpu_starting: bool,
    /// The GPU status line, already translated for display.
    pub gpu_status: String,
    pub preview_limit: u32,
    pub memory_mb: u32,
    pub automatic_memory_mb: u64,
    pub hot_pixel_limit: f32,
    pub forget_local_days: u32,
    pub cache: PreviewCacheSettings,
    pub smart_previews: Option<SmartPreviewLocation>,
    pub prep: PrepSettings,
    pub prep_own: bool,
    pub prep_library_open: bool,
    pub ai_masks: Option<AiMasksSettings>,
}

/// A background preparation field changed by the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrepChange {
    Previews { mode: PrepMode, on: bool },
    Ahead { mode: PrepMode, ahead: u8 },
    Scope { mode: PrepMode, scope: PrepScope },
    DevelopAhead(u8),
    DevelopScope(PrepScope),
}

/// A typed Performance preference, command or host action.
#[derive(Clone, Debug, PartialEq)]
pub enum PerformanceAction {
    SetComposeWindow(bool),
    SetGpu(bool),
    SetPreviewLimit(u32),
    SetMemoryMb(u32),
    SetHotPixelLimit(f32),
    SetCacheMb(u32),
    ClearPreviewCache,
    SetForgetLocalDays(u32),
    SetSmartExisting(SmartPreviewExisting),
    ChooseSmartPreviewsFolder,
    ResetSmartPreviewsFolder,
    SetPrepOwn(bool),
    SetPrep(PrepChange),
    SetAiMasksRunOn(AiMaskRunOn),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_options_keep_an_unlisted_saved_size_visible() {
        assert_eq!(custom_cache_option(0), None);
        assert_eq!(custom_cache_option(51_200), None);
        assert_eq!(custom_cache_option(10_240), Some((10_240, "10 GB".to_string())));
        assert_eq!(custom_cache_option(3000), Some((3000, "3000 MB".to_string())));
    }

    #[test]
    fn option_ids_round_trip() {
        assert_eq!(AiMaskRunOn::parse("cpu"), Some(AiMaskRunOn::Cpu));
        assert_eq!(AiMaskRunOn::parse("other"), None);
        assert_eq!(PrepScope::OnScreen.id(), "onScreen");
        assert_eq!(SmartPreviewExisting::Discard.id(), "discard");
    }
}
