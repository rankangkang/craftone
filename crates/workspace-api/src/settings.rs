//! Engine-free Settings data: tabs, search sections and preference snapshots.
//!
//! The workspace UI edits these values and returns typed actions. The runtime validates and adapts
//! those actions into host preferences or registered commands; filesystem access and service
//! callbacks stay in the host.

pub mod import;
pub mod map;
pub mod performance;
pub mod slideshow;

pub use import::*;
pub use map::*;
pub use performance::*;
pub use slideshow::*;

/// (id, English label) of the Settings tabs, in order.
pub const TABS: &[(&str, &str)] = &[
    ("general", "General"),
    ("import", "Import"),
    ("performance", "Performance"),
    ("display", "Display"),
    ("interface", "Interface"),
    ("slideshow", "Slideshow"),
    ("map", "Map"),
    ("faces", "Faces"),
    ("denoise", "AI Denoise"),
    ("aidefringe", "AI Defringe"),
    ("agents", "AI Agents"),
];

/// A Settings tab known to the workspace shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    General,
    Import,
    Performance,
    Display,
    Interface,
    Slideshow,
    Map,
    Faces,
    Denoise,
    AiDefringe,
    Agents,
}

impl SettingsTab {
    pub const ALL: [Self; 11] = [
        Self::General,
        Self::Import,
        Self::Performance,
        Self::Display,
        Self::Interface,
        Self::Slideshow,
        Self::Map,
        Self::Faces,
        Self::Denoise,
        Self::AiDefringe,
        Self::Agents,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Import => "import",
            Self::Performance => "performance",
            Self::Display => "display",
            Self::Interface => "interface",
            Self::Slideshow => "slideshow",
            Self::Map => "map",
            Self::Faces => "faces",
            Self::Denoise => "denoise",
            Self::AiDefringe => "aidefringe",
            Self::Agents => "agents",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Import => "Import",
            Self::Performance => "Performance",
            Self::Display => "Display",
            Self::Interface => "Interface",
            Self::Slideshow => "Slideshow",
            Self::Map => "Map",
            Self::Faces => "Faces",
            Self::Denoise => "AI Denoise",
            Self::AiDefringe => "AI Defringe",
            Self::Agents => "AI Agents",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.id() == id)
    }
}

/// One Settings section found by the filter: its tab, heading (empty above the first heading)
/// and every text drawn in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub tab: &'static str,
    /// The translated tab label at the time the page was read.
    pub tab_name: String,
    /// The heading's English name (the translation key); empty for text above the first heading.
    pub name: String,
    pub texts: Vec<String>,
}

impl Section {
    /// Whether the section, with the name of its tab, has every word of `words` (lower case).
    pub fn has(&self, words: &str) -> bool {
        let all = format!("{} {}", self.tab_name, self.texts.join(" ")).to_lowercase();
        words.split_whitespace().all(|word| all.contains(word))
    }

    /// What the section is called in the list of results: its tab, then its heading.
    pub fn title(&self, heading: &str) -> String {
        if self.name.is_empty() { self.tab_name.clone() } else { format!("{} › {heading}", self.tab_name) }
    }

    /// The first texts of the section that contain a word of the query.
    pub fn detail(&self, words: &str, heading: &str) -> String {
        self.texts
            .iter()
            .map(String::as_str)
            .filter(|text| *text != heading && words.split_whitespace().any(|word| text.to_lowercase().contains(word)))
            .take(2)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// The text and heading positions drawn for one tab during section indexing.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnPage {
    pub tab: &'static str,
    pub tab_name: String,
    pub headings: Vec<(f32, String)>,
    pub texts: Vec<(f32, String)>,
}

/// The language picker options; names are endonyms supplied by the host catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageOption {
    pub code: String,
    pub name: String,
}

/// Which view the app opens in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StartupView {
    #[default]
    Last,
    Grid,
    Detail,
}

/// What the desktop app opens at launch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LaunchLibrary {
    #[default]
    Last,
    Ask,
}

/// When grid cells show their rating, flag and edited badges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GridBadges {
    #[default]
    Auto,
    Always,
    Never,
}

/// How the Keywording box lays out the selection's keywords.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeywordChips {
    #[default]
    Paths,
    Grouped,
}

/// Where File ▸ Import Lightroom Catalog… puts a catalog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LightroomImport {
    #[default]
    Ask,
    AlwaysMerge,
}

/// The format of the file Edit In hands to an external editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditFormat {
    Psd,
    #[default]
    Tiff,
}

/// The colour space of the file Edit In hands to an external editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditSpace {
    #[default]
    AdobeRgb,
    ProPhoto,
    DisplayP3,
    Srgb,
}

/// The file Photo ▸ Edit In renders for an editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditFile {
    pub format: EditFormat,
    pub color_space: EditSpace,
    pub bit_depth: u8,
}

impl Default for EditFile {
    fn default() -> Self {
        Self { format: EditFormat::Tiff, color_space: EditSpace::AdobeRgb, bit_depth: 16 }
    }
}

/// The General tab's library location and launch choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryLaunch {
    /// The open library's folder, or the translated in-memory explanation.
    pub location: String,
    pub can_pick_folder: bool,
    pub at_launch: LaunchLibrary,
}

/// The native lens database download status shown in General.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LensDatabase {
    pub status: String,
    pub can_download: bool,
    pub offer: bool,
}

/// Everything the General tab displays and edits.
#[derive(Clone, Debug, PartialEq)]
pub struct GeneralSettings {
    pub languages: Vec<LanguageOption>,
    pub language: String,
    pub library: LibraryLaunch,
    pub lightroom_import: LightroomImport,
    pub startup_view: StartupView,
    pub show_update_check: bool,
    pub check_for_updates_at_start: bool,
    pub auto_advance: bool,
    pub confirm_delete: bool,
    pub ask_before_move: bool,
    pub close_dialogs_outside: bool,
    pub photocraft_path: String,
    pub photocraft_file: EditFile,
    pub external_editor: String,
    pub external_file: EditFile,
    pub lens_database: Option<LensDatabase>,
}

/// A typed General preference or host action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GeneralAction {
    SetLanguage(String),
    OpenLibrary,
    NewLibrary,
    SetAtLaunch(LaunchLibrary),
    SetLightroomImport(LightroomImport),
    SetStartupView(StartupView),
    SetCheckForUpdatesAtStart(bool),
    SetAutoAdvance(bool),
    SetConfirmDelete(bool),
    SetAskBeforeMove(bool),
    SetCloseDialogsOutside(bool),
    SetPhotocraftPath(String),
    SetPhotocraftFile(EditFile),
    SetExternalEditor(String),
    SetExternalFile(EditFile),
    SetLensOffer(bool),
    DownloadLensDatabase,
}

/// Whether the interface follows the system theme or fixes dark/light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppearanceMode {
    Auto,
    #[default]
    Dark,
    Light,
}

/// The system's light/dark answer, when the host knows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SystemTheme {
    #[default]
    Unknown,
    Light,
    Dark,
}

/// The four interface themes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeId {
    #[default]
    Charcoal,
    Midnight,
    Silver,
    Paper,
}

impl ThemeId {
    pub const ALL: [Self; 4] = [Self::Charcoal, Self::Midnight, Self::Silver, Self::Paper];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Charcoal => "charcoal",
            Self::Midnight => "midnight",
            Self::Silver => "silver",
            Self::Paper => "paper",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Charcoal => "Charcoal",
            Self::Midnight => "Midnight",
            Self::Silver => "Silver",
            Self::Paper => "Paper",
        }
    }

    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Charcoal | Self::Midnight)
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.id() == id)
    }
}

/// Appearance mode and theme choices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppearanceSettings {
    pub mode: AppearanceMode,
    pub light_theme: ThemeId,
    pub dark_theme: ThemeId,
    pub favorites: Vec<String>,
    pub system: SystemTheme,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            mode: AppearanceMode::Dark,
            light_theme: ThemeId::Silver,
            dark_theme: ThemeId::Charcoal,
            favorites: Vec::new(),
            system: SystemTheme::Unknown,
        }
    }
}

impl AppearanceSettings {
    pub fn active_theme(&self) -> ThemeId {
        let light = match self.mode {
            AppearanceMode::Light => true,
            AppearanceMode::Dark => false,
            AppearanceMode::Auto => self.system == SystemTheme::Light,
        };
        if light { self.light_theme } else { self.dark_theme }
    }
}

/// A typed Appearance change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppearanceAction {
    SetMode(AppearanceMode),
    SetLightTheme(ThemeId),
    SetDarkTheme(ThemeId),
    ToggleFavorite(ThemeId),
}

/// How the Kelvin Temperature slider spreads its range.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TempScale {
    #[default]
    Standard,
    Logarithmic,
    Mired,
}

/// The rest of the Interface tab: presentation and motion preferences.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterfaceSettings {
    pub reduce_motion: bool,
    pub reduce_motion_override: bool,
    pub reduce_motion_system_available: bool,
    pub film_names: bool,
    pub film_badges: bool,
    pub grid_badges: GridBadges,
    pub show_filenames: bool,
    pub keyword_chips: KeywordChips,
    pub navigator: bool,
    pub info_overlay: InfoOverlay,
    pub temp_scale: TempScale,
}

/// A typed Interface preference change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterfaceAction {
    SetReduceMotion(bool),
    FollowSystemReduceMotion,
    SetFilmNames(bool),
    SetFilmBadges(bool),
    SetGridBadges(GridBadges),
    SetShowFilenames(bool),
    SetKeywordChips(KeywordChips),
    SetNavigator(bool),
    SetInfoOverlay(InfoOverlay),
    SetTempScale(TempScale),
}

/// The loupe's info overlay mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InfoOverlay {
    #[default]
    Off,
    Basic,
    Exposure,
}

/// One line of the loupe's info overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LoupeInfoField {
    #[default]
    None,
    FileName,
    CaptureDate,
    Dimensions,
    Exposure,
    Camera,
    Lens,
    CameraAndLens,
}

impl LoupeInfoField {
    pub const ALL: [Self; 8] =
        [Self::None, Self::FileName, Self::CaptureDate, Self::Dimensions, Self::Exposure, Self::Camera, Self::Lens, Self::CameraAndLens];

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::FileName => "File Name",
            Self::CaptureDate => "Capture Date",
            Self::Dimensions => "Dimensions",
            Self::Exposure => "Exposure",
            Self::Camera => "Camera",
            Self::Lens => "Lens",
            Self::CameraAndLens => "Camera & Lens",
        }
    }

    /// The camelCase key used by View Options automation and saved settings.
    pub const fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::FileName => "fileName",
            Self::CaptureDate => "captureDate",
            Self::Dimensions => "dimensions",
            Self::Exposure => "exposure",
            Self::Camera => "camera",
            Self::Lens => "lens",
            Self::CameraAndLens => "cameraAndLens",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.key() == key)
    }
}

/// The three lines each info mode shows and which shows briefly on photo changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoupeInfo {
    pub info1: [LoupeInfoField; 3],
    pub info2: [LoupeInfoField; 3],
    pub briefly: InfoOverlay,
}

impl LoupeInfo {
    pub const INFO1: [LoupeInfoField; 3] = [LoupeInfoField::FileName, LoupeInfoField::CaptureDate, LoupeInfoField::Dimensions];
    pub const INFO2: [LoupeInfoField; 3] = [LoupeInfoField::FileName, LoupeInfoField::Exposure, LoupeInfoField::CameraAndLens];
}

impl Default for LoupeInfo {
    fn default() -> Self {
        Self { info1: Self::INFO1, info2: Self::INFO2, briefly: InfoOverlay::Off }
    }
}

/// View Options' Loupe View settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoupeSettings {
    pub info_overlay: InfoOverlay,
    pub info: LoupeInfo,
    pub messages: bool,
}

/// A typed Loupe View change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoupeAction {
    SetInfoOverlay(InfoOverlay),
    SetInfo1([LoupeInfoField; 3]),
    SetInfo2([LoupeInfoField; 3]),
    SetBriefly(InfoOverlay),
    SetMessages(bool),
}

/// How a loaded monitor profile describes its display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayKind {
    MatrixTrc,
    Lut,
}

/// The monitor profile shown in Settings ▸ Display.
#[derive(Clone, Debug, PartialEq)]
pub struct DisplayProfileInfo {
    pub path: String,
    pub description: String,
    pub kind: DisplayKind,
    pub primaries: [[f64; 2]; 3],
    pub is_screen: bool,
}

/// Everything the Display tab displays.
#[derive(Clone, Debug, PartialEq)]
pub struct DisplaySettings {
    pub profile: Option<DisplayProfileInfo>,
    pub error: Option<String>,
    pub selected_profile: String,
    pub can_pick: bool,
    pub has_screen_profile: bool,
    pub linux_profile_hint: bool,
}

/// A typed Display profile action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayAction {
    ChooseProfile,
    ClearProfile,
}

/// One recently opened library row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentLibrary {
    pub path: String,
    pub name: String,
    pub exists: Option<bool>,
    pub checking: bool,
    pub open: bool,
    pub last_opened: Option<String>,
}

/// Actions available in the library management views and commands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryAction {
    Open,
    OpenPath(String),
    New,
    SetAtLaunch(LaunchLibrary),
    Remember(String),
    Forget(String),
    ClearRecent,
    Backup,
    Restore,
    Archive,
}

/// What blocks switching libraries while work is pending.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SwitchBlockers {
    pub lightroom_import: bool,
    pub import_or_scan: bool,
    pub moving_folder: bool,
    pub waiting_import: bool,
}

/// What the CLI does with an agent call while the app is closed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WhenAppClosed {
    #[default]
    Launch,
    Headless,
    Error,
}

impl WhenAppClosed {
    pub const ALL: [Self; 3] = [Self::Launch, Self::Headless, Self::Error];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Launch => "launch",
            Self::Headless => "headless",
            Self::Error => "error",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.key() == key)
    }
}

/// The editable agent settings, mirroring `agent-settings.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentSettings {
    pub allow_agent_control: bool,
    pub control_port: u32,
    pub read_root: String,
    pub write_root: String,
    pub when_app_closed: WhenAppClosed,
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            allow_agent_control: true,
            control_port: 0,
            read_root: String::new(),
            write_root: String::new(),
            when_app_closed: WhenAppClosed::Launch,
        }
    }
}

/// The agent link status shown above the controls.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentStatus {
    pub mcp_flag: bool,
    pub allowed: bool,
    pub launch_flags: bool,
    pub port: Option<u16>,
    pub problem: Option<String>,
}

/// Everything the AI Agents tab displays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentsSettings {
    pub supported: bool,
    pub status: AgentStatus,
    pub settings: AgentSettings,
    /// Whether agents may receive rendered photo previews and window screenshots (default on).
    pub preview_sharing: bool,
    /// The ready-to-use `craftone-cli mcp` command for the configured folders and mode.
    pub mcp_snippet: String,
}

impl Default for AgentsSettings {
    fn default() -> Self {
        Self {
            supported: false,
            status: AgentStatus::default(),
            settings: AgentSettings::default(),
            preview_sharing: true,
            mcp_snippet: String::new(),
        }
    }
}

/// A typed AI Agents change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentAction {
    SetAllowAgentControl(bool),
    SetControlPort(u32),
    SetReadRoot(String),
    SetWriteRoot(String),
    SetWhenAppClosed(WhenAppClosed),
}

/// A typed AI Agents change stored with the app's UI settings instead of `agent-settings.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentsAction {
    SetPreviewSharing(bool),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_table_and_enum_describe_the_same_tabs() {
        assert_eq!(SettingsTab::ALL.len(), TABS.len());
        for (tab, (id, label)) in SettingsTab::ALL.into_iter().zip(TABS) {
            assert_eq!(tab.id(), *id);
            assert_eq!(tab.label(), *label);
            assert_eq!(SettingsTab::parse(id), Some(tab));
        }
    }

    #[test]
    fn section_matching_and_detail_use_all_query_words() {
        let section = Section {
            tab: "import",
            tab_name: "Import".into(),
            name: "XMP sidecars".into(),
            texts: vec!["XMP sidecars".into(), "Write sidecar files beside each original raw".into()],
        };
        assert!(section.has("sidecar raw"));
        assert!(!section.has("sidecar zebra"));
        assert_eq!(section.title("XMP sidecars"), "Import › XMP sidecars");
        assert_eq!(section.detail("sidecar", "XMP sidecars"), "Write sidecar files beside each original raw");
    }

    #[test]
    fn loupe_keys_cover_every_field_in_order() {
        for field in LoupeInfoField::ALL {
            assert_eq!(LoupeInfoField::parse(field.key()), Some(field));
        }
        assert!(WhenAppClosed::ALL.iter().all(|choice| WhenAppClosed::parse(choice.key()) == Some(*choice)));
    }

    #[test]
    fn agents_settings_share_previews_by_default() {
        let settings = AgentsSettings::default();
        assert!(settings.preview_sharing, "previews stay enabled for old or default settings");
        assert!(settings.mcp_snippet.is_empty(), "the host fills the connection snippet");
    }
}
