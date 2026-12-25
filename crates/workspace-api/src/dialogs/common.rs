//! Pure data, drafts and snapshots for the shared small dialogs.

/// About dialog tabs: (widget id suffix, label).
pub const ABOUT_TABS: &[(&str, &str)] = &[("about", "About"), ("contributors", "Contributors"), ("models", "Models")];

/// Help ▸ What's New (docs/whats-new.md).
pub const WHATS_NEW: &str = include_str!("../../../../docs/whats-new.md");

/// A translated line of What's New with the symbols the dialog shows. The notes are written like
/// the docs, with symbols Inter lacks (issue #1950): ▸ between menu items shows as → (as in the
/// translations), the activity stack's ✕ as ×, and the sidebar's full-width ＋, which only the CJK
/// faces have, as +.
pub fn whats_new_glyphs(text: &str) -> String {
    text.replace('▸', "→").replace('✕', "×").replace('＋', "+").replace('⋯', "More")
}

/// One block of the What's New text, as the dialog shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WhatsNewBlock {
    /// `## ` (a release).
    Release(String),
    /// `### ` (a change).
    Change(String),
    /// `- ` and the indented lines that continue it.
    Bullet(String),
    /// Other lines up to a blank line.
    Paragraph(String),
}

/// The blocks of `docs/whats-new.md`. Wrapped lines continue the block above; each line is
/// translated on its own, joined with a space, then loses its Markdown.
pub fn whats_new_blocks(text: &str, tr: impl Fn(&str) -> String) -> Vec<WhatsNewBlock> {
    let mut blocks = Vec::new();
    let mut open: Option<WhatsNewBlock> = None;
    let flush = |open: &mut Option<WhatsNewBlock>, blocks: &mut Vec<WhatsNewBlock>| {
        if let Some(block) = open.take() {
            blocks.push(block);
        }
    };
    for line in text.lines() {
        let l = line.trim_end();
        if let Some(h) = l.strip_prefix("### ") {
            flush(&mut open, &mut blocks);
            blocks.push(WhatsNewBlock::Change(plain_markdown(&tr(h))));
        } else if let Some(h) = l.strip_prefix("## ") {
            flush(&mut open, &mut blocks);
            blocks.push(WhatsNewBlock::Release(plain_markdown(&tr(h))));
        } else if l.starts_with("# ") || l.trim().is_empty() {
            flush(&mut open, &mut blocks);
        } else if let Some(b) = l.strip_prefix("- ") {
            flush(&mut open, &mut blocks);
            open = Some(WhatsNewBlock::Bullet(tr(b)));
        } else {
            let more = tr(l.trim());
            match &mut open {
                Some(WhatsNewBlock::Bullet(s) | WhatsNewBlock::Paragraph(s)) => {
                    s.push(' ');
                    s.push_str(&more);
                }
                _ => open = Some(WhatsNewBlock::Paragraph(more)),
            }
        }
    }
    flush(&mut open, &mut blocks);
    for block in &mut blocks {
        if let WhatsNewBlock::Bullet(s) | WhatsNewBlock::Paragraph(s) = block {
            *s = plain_markdown(s);
        }
    }
    blocks
}

/// `text` as it reads without its Markdown: code spans lose their ticks, links show their label,
/// and emphasis shows its text.
pub fn plain_markdown(text: &str) -> String {
    plain_markdown_within(text, 0)
}

const MARKDOWN_DEPTH: usize = 4;

fn plain_markdown_within(text: &str, depth: usize) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['`', '[', '*']) {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let prev = out.chars().next_back();
        let (shown, used) = markdown_span(from, prev, depth);
        out.push_str(&shown);
        rest = from.get(used..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

fn find_outside_code(text: &str, marker: &str) -> Option<usize> {
    let mut at = 0;
    loop {
        let rest = text.get(at..)?;
        let tick = rest.find('`');
        match rest.find(marker) {
            Some(m) if tick.is_none_or(|t| m < t) => return Some(at + m),
            _ => {}
        }
        let t = tick?;
        let after = at + t + 1;
        at = match text.get(after..).and_then(|r| r.find('`')) {
            Some(end) => after + end + 1,
            None => after,
        };
    }
}

fn markdown_span(from: &str, prev: Option<char>, depth: usize) -> (String, usize) {
    let bytes = from.as_bytes();
    let inner = |text: &str| if depth < MARKDOWN_DEPTH { plain_markdown_within(text, depth + 1) } else { text.to_string() };
    match bytes.first() {
        Some(b'`') => match from.get(1..).and_then(|s| s.find('`')) {
            Some(end) => (from.get(1..end + 1).unwrap_or_default().to_string(), end + 2),
            None => (String::new(), 1),
        },
        Some(b'[') => {
            let link = from.find("](").and_then(|mid| {
                let label = from.get(1..mid)?;
                let close = from.get(mid + 2..)?.find(')')? + mid + 2;
                (!label.contains(['[', ']'])).then_some((label, close))
            });
            match link {
                Some((label, close)) => (inner(label), close + 1),
                None => ("[".into(), 1),
            }
        }
        Some(b'*') => {
            let marker = if bytes.get(1) == Some(&b'*') { "**" } else { "*" };
            let inner_start = marker.len();
            let opens = prev.is_none_or(|c| !c.is_alphanumeric() && c != '*')
                && from.get(inner_start..).and_then(|s| s.chars().next()).is_some_and(|c| !c.is_whitespace() && c != '*');
            let close = from.get(inner_start..).and_then(|s| find_outside_code(s, marker)).map(|i| i + inner_start);
            match close {
                Some(end) if opens && end > inner_start => {
                    let text = from.get(inner_start..end).unwrap_or_default();
                    let after = from.get(end + marker.len()..).and_then(|s| s.chars().next());
                    if text.ends_with(char::is_whitespace) || after.is_some_and(char::is_alphanumeric) {
                        (marker.into(), marker.len())
                    } else {
                        (inner(text), end + marker.len())
                    }
                }
                _ => (marker.into(), marker.len()),
            }
        }
        _ => (from.chars().next().map(String::from).unwrap_or_default(), from.chars().next().map_or(1, char::len_utf8)),
    }
}

/// The tour's window title and the labels of its next and last-page buttons.
pub const WELCOME_TITLE: &str = "Welcome";
pub const WELCOME_NEXT: &str = "Next";
pub const WELCOME_START: &str = "Get Started";

/// The first-run tour's pages: (title, what it does, where to find it).
pub const WELCOME_PAGES: [(&str, &str, &str); 6] = [
    (
        "Welcome to Craftone",
        "A fast, non-destructive photo library and raw developer: your originals stay untouched, and every edit can be revisited or reset.",
        "Bring photos in with File › Import Photos…",
    ),
    (
        "Find and organize",
        "The Photo Grid lays the library out as justified rows: rate, flag and colour-label, filter, and gather photos into albums.",
        "View › Photo Grid.",
    ),
    (
        "Develop a photo",
        "Open a photo to develop it: exposure, colour, detail and masks, all non-destructive. Use View › Before/After Side by Side to compare before and after.",
        "View › Detail View.",
    ),
    (
        "Cull a shoot",
        "Assisted Culling scores focus and exposure, finds bursts, and flags blurry shots as rejects, so the keepers surface fast.",
        "Photo › Assisted Culling…",
    ),
    (
        "Share your work",
        "Export renders JPEG, PNG, TIFF, WebP and more, sized as you like; Print lays a photo out on a page as PDF.",
        "File › Export… · File › Print…",
    ),
    (
        "Put agents to work",
        "Everything in Craftone is a command, so AI agents can drive the running app over MCP: culling, editing, exporting on your word.",
        "Start the app with --control 7980 (or LIGHTCRAFT_CONTROL_PORT), then craftone-cli mcp --connect attaches one to it.",
    ),
];

/// The tour page that names the desktop-only launch flow.
pub const WELCOME_DESKTOP_ONLY_PAGE: usize = 5;

/// The tour page that names Print.
pub const WELCOME_PRINT_PAGE: usize = 4;

/// The tour's pages for the browser build against the desktop's.
pub fn welcome_pages(web_host: bool) -> &'static [(&'static str, &'static str, &'static str)] {
    if web_host { &WELCOME_PAGES[..WELCOME_DESKTOP_ONLY_PAGE] } else { &WELCOME_PAGES }
}

/// The command whose shortcut a tour page's opening line names.
pub fn welcome_page_command(page: usize) -> Option<&'static str> {
    match page {
        0 => Some("file.addPhotos"),
        2 => Some("view.detail"),
        4 => Some("dialog.print"),
        _ => None,
    }
}

/// Which translated opening line a tour page uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WelcomeOpeningKind {
    Literal,
    WebExport,
    ImportShortcut,
    DetailShortcut,
    PrintShortcut,
}

pub fn welcome_opening_kind(page: usize, has_keys: bool, web_host: bool) -> WelcomeOpeningKind {
    match (page, has_keys, web_host) {
        (WELCOME_PRINT_PAGE, _, true) => WelcomeOpeningKind::WebExport,
        (0, true, _) => WelcomeOpeningKind::ImportShortcut,
        (2, true, _) => WelcomeOpeningKind::DetailShortcut,
        (WELCOME_PRINT_PAGE, true, _) => WelcomeOpeningKind::PrintShortcut,
        _ => WelcomeOpeningKind::Literal,
    }
}

pub const ALBUM_EDITING_REASON: &str = "This is the album you're editing";
pub const ALBUM_CYCLE_REASON: &str = "It tests this album, so testing it back would loop";

pub const STALE_SYNC_WARNING: &str = "The selection changed. Reopen Synchronize Selected Photos.";
pub const STALE_PASTE_WARNING: &str = "The selection or copied settings changed. Reopen Paste Selected Settings.";

/// New Album / Create Folder draft.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewAlbumDraft {
    pub name: String,
    pub folder: bool,
    pub parent: Option<u64>,
    pub include_selected: bool,
    pub ids: Option<Vec<u64>>,
    pub selected: usize,
}

impl NewAlbumDraft {
    /// A pin's photos replace the selection, so the include checkbox would do nothing.
    pub fn include_selected_available(&self) -> bool {
        !self.folder && self.ids.is_none() && self.selected > 0
    }
}

/// Rename Album / one-field prompt draft.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextPromptDraft {
    pub value: String,
}

/// Create Preset draft; the settings groups are the same checklist Export uses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreatePresetDraft {
    pub name: String,
    pub group: String,
    pub groups: Vec<String>,
}

/// Copy Settings checklist draft.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CopySettingsDraft {
    pub groups: Vec<String>,
}

/// Paste Selected Settings / Synchronize draft.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectionSettingsDraft {
    pub groups: Vec<String>,
    pub selected: usize,
    pub replace_local_edits: bool,
}

/// Contact Sheet PDF draft (the engine options live in the app's engine).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactSheetDraft {
    pub paper: String,
    pub landscape: bool,
    pub columns: usize,
    pub rows: usize,
    pub captions: bool,
}

impl Default for ContactSheetDraft {
    fn default() -> Self {
        Self { paper: "a4".into(), landscape: false, columns: 3, rows: 4, captions: true }
    }
}

impl ContactSheetDraft {
    pub fn normalize(&mut self) {
        self.columns = self.columns.clamp(1, 8);
        self.rows = self.rows.clamp(1, 10);
    }

    pub fn pages(&self, selected: usize) -> usize {
        selected.div_ceil(self.columns.clamp(1, 8) * self.rows.clamp(1, 10))
    }
}

/// The active-photo preview line of Edit Capture Time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturePreview {
    pub name: String,
    pub current: String,
    pub after: Option<String>,
    pub unreadable: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptureMode {
    #[default]
    Set,
    Shift,
    Zone,
}

impl CaptureMode {
    pub fn parse(mode: &str) -> Self {
        match mode {
            "set" => Self::Set,
            "shift" => Self::Shift,
            _ => Self::Zone,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Set => "set",
            Self::Shift => "shift",
            Self::Zone => "zone",
        }
    }
}

/// Edit Capture Time draft.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureTimeDraft {
    pub mode: String,
    pub time: String,
    pub days: i32,
    pub hours: i32,
    pub minutes: i32,
    pub zone: f32,
    pub each: bool,
}

impl Default for CaptureTimeDraft {
    fn default() -> Self {
        Self { mode: "set".into(), time: String::new(), days: 0, hours: 0, minutes: 0, zone: 0.0, each: false }
    }
}

impl CaptureTimeDraft {
    pub fn mode(&self) -> CaptureMode {
        CaptureMode::parse(&self.mode)
    }

    pub fn shift_seconds(&self) -> i64 {
        i64::from(self.days) * 86_400 + i64::from(self.hours) * 3_600 + i64::from(self.minutes) * 60
    }
}

/// Engine-derived numbers and active-photo preview for Capture Time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CaptureTimeSnapshot {
    pub selected: usize,
    pub preview: Option<CapturePreview>,
}

/// Create / Edit Keyword Tag draft.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeywordTagDraft {
    pub editing: Option<String>,
    pub name: String,
    pub parent: Option<String>,
    pub inside: bool,
    pub synonyms: String,
    pub include_on_export: bool,
    pub export_containing: bool,
    pub export_synonyms: bool,
    pub person: bool,
    pub add_to_selected: bool,
    pub has_selection: bool,
}

/// The five colour labels in engine order and their display colours.
pub const LABEL_COUNT: usize = 5;
pub const LABEL_NAMES: [&str; LABEL_COUNT] = ["Red", "Yellow", "Green", "Blue", "Purple"];
pub const LABEL_COLORS: [[u8; 3]; LABEL_COUNT] = [[222, 72, 72], [232, 196, 58], [88, 176, 92], [72, 130, 222], [158, 100, 210]];

/// Edit Color Label Names draft, normalized to the five labels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LabelNamesDraft {
    pub names: [String; LABEL_COUNT],
    pub save_as: String,
}

impl LabelNamesDraft {
    pub fn new(names: &[String], save_as: &str) -> Self {
        let mut normalized: [String; LABEL_COUNT] = std::array::from_fn(|_| String::new());
        for (slot, value) in normalized.iter_mut().zip(names) {
            slot.clone_from(value);
        }
        Self { names: normalized, save_as: save_as.to_owned() }
    }

    pub fn into_parts(self) -> (Vec<String>, String) {
        (self.names.into_iter().collect(), self.save_as)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelSetSnapshot {
    pub name: String,
    pub names: [String; LABEL_COUNT],
}

/// One EXIF or XMP metadata row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadataRow {
    pub group: String,
    pub name: String,
    pub value: String,
    /// Whether the selected photos don't all have this row with the same value.
    pub mixed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadataGroup {
    pub name: String,
    pub rows: Vec<(String, String)>,
}

/// All Metadata's read-only snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllMetadataSnapshot {
    pub title: String,
    pub exif: Vec<MetadataRow>,
    pub xmp: Vec<MetadataRow>,
    pub note: String,
    pub search: String,
    /// How many photos the snapshot covers: 0 or 1 for one photo, >1 for a selection.
    pub selected_count: usize,
}

impl AllMetadataSnapshot {
    /// The visible groups after applying the filter text to names, values and "Mixed".
    pub fn groups(&self, search: &str) -> Vec<MetadataGroup> {
        let q = search.trim().to_lowercase();
        let keep = |row: &MetadataRow| {
            q.is_empty() || row.name.to_lowercase().contains(&q) || row.value.to_lowercase().contains(&q) || (row.mixed && "mixed".contains(&q))
        };
        let mut groups: Vec<MetadataGroup> = Vec::new();
        for row in self.exif.iter().filter(|row| keep(row)) {
            match groups.iter_mut().find(|group| group.name == row.group) {
                Some(group) => group.rows.push((row.name.clone(), row.value.clone())),
                None => groups.push(MetadataGroup { name: row.group.clone(), rows: vec![(row.name.clone(), row.value.clone())] }),
            }
        }
        let xmp: Vec<(String, String)> = self.xmp.iter().filter(|row| keep(row)).map(|row| (row.name.clone(), row.value.clone())).collect();
        if !xmp.is_empty() {
            groups.push(MetadataGroup { name: "XMP".into(), rows: xmp });
        }
        groups
    }

    /// Whether `name` in the visible `group` is a Mixed row.
    pub fn is_mixed(&self, group: &str, name: &str) -> bool {
        if group == "XMP" {
            self.xmp.iter().any(|row| row.mixed && row.name == name)
        } else {
            self.exif.iter().any(|row| row.mixed && row.group == group && row.name == name)
        }
    }
}

/// First-run lens database download snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LensDatabaseSnapshot {
    pub size_mb: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LightroomImportMode {
    #[default]
    Ask,
    AlwaysMerge,
}

/// Lightroom Classic catalog offer snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightroomCatalogSnapshot {
    pub folder: String,
    pub catalog: Option<String>,
    pub asks_destination: bool,
}

/// Finished Lightroom catalog import summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightroomResultSnapshot {
    pub summary: String,
    pub library: Option<String>,
    pub details: Vec<String>,
    pub first: Option<u64>,
}

/// One photo listed in the rejected-photo confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RejectedPhoto {
    pub file_name: String,
    pub copy_name: Option<String>,
    pub collapsed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfirmRejectedSnapshot {
    pub count: usize,
    pub hidden: usize,
    pub photos: Vec<RejectedPhoto>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmptyRecentlyDeletedSnapshot {
    pub photos: usize,
    pub files: usize,
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveKeywordSnapshot {
    pub keyword: String,
    pub parent: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteKeywordSnapshot {
    pub keyword: String,
    pub count: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeleteEffectsSnapshot {
    pub names: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletePresetGroupSnapshot {
    pub name: String,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovePhotosDraft {
    pub name: String,
    pub files: usize,
    pub dont_ask: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoveFolderSnapshot {
    pub name: String,
    pub count: usize,
    pub path: String,
    pub disk: bool,
}

/// What a one-field prompt's confirm button says, by the command it runs.
pub fn prompt_verb(command: &str) -> &'static str {
    match command {
        "photo.renameCopy" | "album.rename" | "folder.rename" | "version.rename" | "preset.rename" | "mask.renameEffect" | "preset.renameGroup" => {
            "Rename"
        }
        "folder.create" | "mask.setEffectGroup" | "app.newLibrary" | "preset.createGroup" => "Create",
        "preset.move" => "Move",
        "keyword.saveSet" | "filter.savePreset" | "curve.savePreset" | "metadata.savePreset" => "Save",
        "photo.tagFromTracklog" => "Add Locations",
        _ => "OK",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whats_new_blocks_join_wraps_strip_markdown_and_translate_each_line() {
        let text = "# What's new\n\n## Unreleased\n\n### Flatpak updates\n- Help can now update Flatpak bundles.\n  This repair must arrive first. Flatpaks\n  keep their version.\n- Second `cmd` item.\n\nA paragraph that\nwraps here.\n\n### Grain\n- Grain is new. See [film grain](grain.md).\n";
        let blocks = whats_new_blocks(text, str::to_string);
        assert_eq!(
            blocks,
            [
                WhatsNewBlock::Release("Unreleased".into()),
                WhatsNewBlock::Change("Flatpak updates".into()),
                WhatsNewBlock::Bullet("Help can now update Flatpak bundles. This repair must arrive first. Flatpaks keep their version.".into()),
                WhatsNewBlock::Bullet("Second cmd item.".into()),
                WhatsNewBlock::Paragraph("A paragraph that wraps here.".into()),
                WhatsNewBlock::Change("Grain".into()),
                WhatsNewBlock::Bullet("Grain is new. See film grain.".into()),
            ]
        );
        assert_eq!(plain_markdown("**View ▸ Show** and `*.jpg`"), "View ▸ Show and *.jpg");
        assert_eq!(whats_new_glyphs("A ▸ B ✕ C ＋ D ⋯"), "A → B × C + D More");
    }

    #[test]
    fn welcome_pages_and_metadata_filter_are_pure() {
        assert_eq!(welcome_pages(false), &WELCOME_PAGES);
        assert_eq!(welcome_pages(true).len(), WELCOME_PAGES.len() - 1);
        assert_eq!(welcome_page_command(4), Some("dialog.print"));

        let snapshot = AllMetadataSnapshot {
            title: "Camera".into(),
            exif: vec![
                MetadataRow { group: "Camera".into(), name: "Model".into(), value: "X100".into(), mixed: false },
                MetadataRow { group: "Exposure".into(), name: "ISO".into(), value: "200".into(), mixed: false },
            ],
            xmp: vec![MetadataRow { group: "XMP".into(), name: "Creator".into(), value: "Ada".into(), mixed: false }],
            note: "No metadata found".into(),
            search: String::new(),
            selected_count: 0,
        };
        assert_eq!(snapshot.groups("").len(), 3);
        let filtered = snapshot.groups("x100");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].rows[0].0, "Model");
    }

    #[test]
    fn metadata_groups_filter_and_mark_mixed_rows() {
        let snapshot = AllMetadataSnapshot {
            title: "2 selected photos".into(),
            exif: vec![
                MetadataRow { group: "Camera".into(), name: "Model".into(), value: "X100".into(), mixed: false },
                MetadataRow { group: "Exposure".into(), name: "ISO".into(), value: String::new(), mixed: true },
            ],
            xmp: vec![MetadataRow { group: "XMP".into(), name: "dc:description".into(), value: String::new(), mixed: true }],
            note: "No metadata found".into(),
            search: String::new(),
            selected_count: 2,
        };
        assert_eq!(snapshot.selected_count, 2);
        assert!(snapshot.is_mixed("Exposure", "ISO"));
        assert!(snapshot.is_mixed("XMP", "dc:description"));
        assert!(!snapshot.is_mixed("Camera", "Model"));
        let mixed = snapshot.groups("Mixed");
        assert_eq!(mixed.iter().map(|group| group.name.as_str()).collect::<Vec<_>>(), ["Exposure", "XMP"]);
        assert_eq!(mixed[0].rows, [("ISO".into(), String::new())]);
        assert_eq!(snapshot.groups("mix").len(), 2, "the Mixed label matches case-insensitively");
        assert_eq!(snapshot.groups("Model").len(), 1, "a row name still filters");
    }
}
