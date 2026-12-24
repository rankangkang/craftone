//! Engine-free library filter snapshots, patches and responsive layout policy.

pub const HEIGHT: f32 = 40.0;
/// Bar width (points) below which the classic controls take two rows.
pub const WIDE: f32 = 1240.0;
/// Workspace property controls fold earlier so their second row stays readable.
pub const NARROW_W: f32 = 742.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RatingOp {
    #[default]
    AtLeast,
    Exactly,
    AtMost,
}

impl RatingOp {
    pub const ALL: [Self; 3] = [Self::AtLeast, Self::Exactly, Self::AtMost];

    pub const fn id(self) -> &'static str {
        match self {
            Self::AtLeast => "atLeast",
            Self::Exactly => "exactly",
            Self::AtMost => "atMost",
        }
    }

    pub const fn symbol(self) -> &'static str {
        match self {
            Self::AtLeast => "≥",
            Self::Exactly => "=",
            Self::AtMost => "≤",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Flag {
    #[default]
    None,
    Pick,
    Reject,
}

impl Flag {
    /// The classic bar's button order.
    pub const BAR: [Self; 3] = [Self::Pick, Self::Reject, Self::None];
    /// The workspace bank's button order.
    pub const BANK: [Self; 3] = [Self::Pick, Self::None, Self::Reject];

    pub const fn id(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Pick => "pick",
            Self::Reject => "reject",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::None => "Unflagged",
            Self::Pick => "Picked",
            Self::Reject => "Rejected",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ColorLabel {
    Red,
    Yellow,
    Green,
    Blue,
    Purple,
}

impl ColorLabel {
    pub const ALL: [Self; 5] = [Self::Red, Self::Yellow, Self::Green, Self::Blue, Self::Purple];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Purple => "purple",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MediaKind {
    #[default]
    Image,
    Raw,
    Video,
}

impl MediaKind {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Raw => "raw",
            Self::Video => "video",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KindChoice {
    All,
    Image,
    Raw,
    Video,
    Hdr,
    Panorama,
    HdrPanorama,
}

impl KindChoice {
    pub const ALL: [Self; 7] = [Self::All, Self::Image, Self::Raw, Self::Video, Self::Hdr, Self::Panorama, Self::HdrPanorama];

    pub const fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Image => "image",
            Self::Raw => "raw",
            Self::Video => "video",
            Self::Hdr => "hdr",
            Self::Panorama => "panorama",
            Self::HdrPanorama => "hdrPanorama",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::All => "All types",
            Self::Image => "Photos",
            Self::Raw => "Raw",
            Self::Video => "Videos",
            Self::Hdr => "HDR",
            Self::Panorama => "Panoramas",
            Self::HdrPanorama => "HDR Panoramas",
        }
    }

    pub fn patch(self) -> FilterPatch {
        match self {
            Self::All => FilterPatch::default().set(FilterField::Kind, FilterValue::Null).set(FilterField::Merged, FilterValue::Null),
            Self::Image => FilterPatch::kind(Some(MediaKind::Image)),
            Self::Raw => FilterPatch::kind(Some(MediaKind::Raw)),
            Self::Video => FilterPatch::kind(Some(MediaKind::Video)),
            Self::Hdr => FilterPatch::merged(Some("hdr")),
            Self::Panorama => FilterPatch::merged(Some("panorama")),
            Self::HdrPanorama => FilterPatch::merged(Some("hdrPanorama")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamedField {
    Camera,
    Lens,
    Keyword,
}

impl NamedField {
    pub const ALL: [Self; 3] = [Self::Camera, Self::Lens, Self::Keyword];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Camera => "camera",
            Self::Lens => "lens",
            Self::Keyword => "keyword",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Camera => "Camera",
            Self::Lens => "Lens",
            Self::Keyword => "Keyword",
        }
    }

    pub const fn any_key(self) -> &'static str {
        match self {
            Self::Camera => "Any camera",
            Self::Lens => "Any lens",
            Self::Keyword => "Any keyword",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterField {
    Text,
    Rating,
    RatingOp,
    Flag,
    Flags,
    Label,
    Labels,
    Unlabeled,
    Kind,
    Merged,
    Edited,
    VirtualCopy,
    Camera,
    Lens,
    Keyword,
    Person,
    Date,
    LibraryFolder,
    Imported,
    DateFrom,
    DateTo,
    RuleSet,
    Only,
    OnlyNone,
}

impl FilterField {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Rating => "rating",
            Self::RatingOp => "ratingOp",
            Self::Flag => "flag",
            Self::Flags => "flags",
            Self::Label => "label",
            Self::Labels => "labels",
            Self::Unlabeled => "unlabeled",
            Self::Kind => "kind",
            Self::Merged => "merged",
            Self::Edited => "edited",
            Self::VirtualCopy => "virtualCopy",
            Self::Camera => "camera",
            Self::Lens => "lens",
            Self::Keyword => "keyword",
            Self::Person => "person",
            Self::Date => "date",
            Self::LibraryFolder => "libraryFolder",
            Self::Imported => "imported",
            Self::DateFrom => "dateFrom",
            Self::DateTo => "dateTo",
            Self::RuleSet => "ruleSet",
            Self::Only => "only",
            Self::OnlyNone => "onlyNone",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterValue {
    Null,
    Bool(bool),
    Count(u8),
    Text(String),
    Strings(Vec<String>),
    Flags(Vec<Flag>),
    Labels(Vec<ColorLabel>),
    Kind(MediaKind),
    RatingOp(RatingOp),
    PhotoIds(Vec<u64>),
}

/// A partial `library.filter` update. Fields absent from the list stay unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilterPatch {
    entries: Vec<(FilterField, FilterValue)>,
}

impl FilterPatch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(mut self, field: FilterField, value: FilterValue) -> Self {
        if let Some((_, old)) = self.entries.iter_mut().find(|(old, _)| *old == field) {
            *old = value;
        } else {
            self.entries.push((field, value));
        }
        self
    }

    pub fn clear(self, field: FilterField) -> Self {
        self.set(field, FilterValue::Null)
    }

    pub fn entries(&self) -> &[(FilterField, FilterValue)] {
        &self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clears_text(&self) -> bool {
        self.entries.iter().any(|(field, value)| *field == FilterField::Text && matches!(value, FilterValue::Text(text) if text.is_empty()))
    }

    pub fn text(text: impl Into<String>) -> Self {
        Self::default().set(FilterField::Text, FilterValue::Text(text.into()))
    }

    pub fn rating(rating: u8) -> Self {
        Self::default().set(FilterField::Rating, FilterValue::Count(rating))
    }

    pub fn rating_op(op: RatingOp) -> Self {
        Self::default().set(FilterField::RatingOp, FilterValue::RatingOp(op))
    }

    /// Multi-select flags replace both the legacy single flag and the flags list.
    pub fn flags(flags: &[Flag]) -> Self {
        Self::default().set(FilterField::Flag, FilterValue::Null).set(FilterField::Flags, FilterValue::Flags(flags.to_vec()))
    }

    /// Multi-select labels replace the legacy single label and carry the unlabeled choice.
    pub fn labels(labels: &[ColorLabel], unlabeled: bool) -> Self {
        Self::default()
            .set(FilterField::Label, FilterValue::Null)
            .set(FilterField::Labels, FilterValue::Labels(labels.to_vec()))
            .set(FilterField::Unlabeled, FilterValue::Bool(unlabeled))
    }

    pub fn kind(kind: Option<MediaKind>) -> Self {
        let patch = Self::default().set(FilterField::Kind, kind.map_or(FilterValue::Null, FilterValue::Kind));
        patch.set(FilterField::Merged, FilterValue::Null)
    }

    pub fn merged(merged: Option<&str>) -> Self {
        let patch = Self::default().set(FilterField::Merged, merged.map_or(FilterValue::Null, |value| FilterValue::Text(value.to_owned())));
        patch.set(FilterField::Kind, FilterValue::Null)
    }

    pub fn edited(edited: Option<bool>) -> Self {
        Self::default().set(FilterField::Edited, edited.map_or(FilterValue::Null, FilterValue::Bool))
    }

    pub fn virtual_copy(copy: Option<bool>) -> Self {
        Self::default().set(FilterField::VirtualCopy, copy.map_or(FilterValue::Null, FilterValue::Bool))
    }

    pub fn named(field: NamedField, value: Option<&str>) -> Self {
        let key = match field {
            NamedField::Camera => FilterField::Camera,
            NamedField::Lens => FilterField::Lens,
            NamedField::Keyword => FilterField::Keyword,
        };
        Self::default().set(key, value.map_or(FilterValue::Null, |value| FilterValue::Text(value.to_owned())))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Properties,
    Metadata,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presentation {
    Classic,
    Workspace(Option<Page>),
}

impl Presentation {
    pub const fn workspace(self) -> bool {
        matches!(self, Self::Workspace(_))
    }

    pub const fn page(self) -> Option<Page> {
        match self {
            Self::Classic => None,
            Self::Workspace(page) => page,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarLayout {
    pub two_rows: bool,
    pub narrow: bool,
}

pub fn layout(available_width: f32, presentation: Presentation) -> BarLayout {
    let narrow = presentation.page() == Some(Page::Properties) && available_width < NARROW_W;
    let two_rows = narrow || (presentation.page().is_none() && available_width < WIDE);
    BarLayout { two_rows, narrow }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub library: u64,
    pub rating: u8,
    pub rating_op: RatingOp,
    /// Effective flags shown, in the bar's order.
    pub flags: Vec<Flag>,
    /// Effective labels shown.
    pub labels: Vec<ColorLabel>,
    pub unlabeled: bool,
    pub kind: Option<MediaKind>,
    pub merged: Option<String>,
    pub edited: Option<bool>,
    pub virtual_copy: Option<bool>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub keyword: Option<String>,
    pub cameras: Vec<String>,
    pub lenses: Vec<String>,
    pub keywords: Vec<String>,
    pub presets: Vec<String>,
    pub filtering: bool,
    /// Display names for [`ColorLabel::ALL`], in that order.
    pub label_names: Vec<String>,
    pub presentation: Presentation,
}

impl Snapshot {
    pub fn bar_layout(&self, available_width: f32) -> BarLayout {
        layout(available_width, self.presentation)
    }

    pub fn rating_op_key(&self) -> &'static str {
        match self.rating_op {
            RatingOp::AtLeast => "≥  at least",
            RatingOp::Exactly => "=  exactly",
            RatingOp::AtMost => "≤  at most",
        }
    }

    pub fn kind_choice(&self) -> KindChoice {
        if let Some(merged) = self.merged.as_deref() {
            return match merged {
                "hdr" => KindChoice::Hdr,
                "panorama" => KindChoice::Panorama,
                "hdrPanorama" => KindChoice::HdrPanorama,
                _ => KindChoice::All,
            };
        }
        match self.kind {
            None => KindChoice::All,
            Some(MediaKind::Image) => KindChoice::Image,
            Some(MediaKind::Raw) => KindChoice::Raw,
            Some(MediaKind::Video) => KindChoice::Video,
        }
    }

    pub fn kind_label_key(&self) -> &'static str {
        if let Some(merged) = self.merged.as_deref() {
            return match merged {
                "hdr" => "HDR",
                "panorama" => "Panoramas",
                "hdrPanorama" => "HDR Panoramas",
                _ => "Merged",
            };
        }
        self.kind_choice().label_key()
    }

    pub fn edited_label_key(&self) -> &'static str {
        match self.edited {
            None => "Edited or not",
            Some(true) => "Edited",
            Some(false) => "Unedited",
        }
    }

    pub fn virtual_copy_label_key(&self) -> &'static str {
        match self.virtual_copy {
            None => "Originals and copies",
            Some(false) => "Originals",
            Some(true) => "Virtual copies",
        }
    }

    pub fn named_current(&self, field: NamedField) -> Option<&str> {
        match field {
            NamedField::Camera => self.camera.as_deref(),
            NamedField::Lens => self.lens.as_deref(),
            NamedField::Keyword => self.keyword.as_deref(),
        }
    }

    pub fn named_options(&self, field: NamedField) -> &[String] {
        match field {
            NamedField::Camera => &self.cameras,
            NamedField::Lens => &self.lenses,
            NamedField::Keyword => &self.keywords,
        }
    }

    pub fn toggle_flag(&self, flag: Flag) -> FilterPatch {
        let mut chosen = self.flags.clone();
        if let Some(at) = chosen.iter().position(|value| *value == flag) {
            chosen.remove(at);
        } else {
            chosen.push(flag);
        }
        chosen.sort_by_key(flag_rank);
        FilterPatch::flags(&chosen)
    }

    pub fn toggle_label(&self, label: ColorLabel) -> FilterPatch {
        let mut next = self.labels.clone();
        if let Some(at) = next.iter().position(|value| *value == label) {
            next.remove(at);
        } else {
            next.push(label);
        }
        next.sort();
        FilterPatch::labels(&next, self.unlabeled)
    }

    pub fn toggle_unlabeled(&self) -> FilterPatch {
        FilterPatch::labels(&self.labels, !self.unlabeled)
    }

    pub fn set_edited(&self, value: Option<bool>) -> FilterPatch {
        FilterPatch::edited(value)
    }

    pub fn set_virtual_copy(&self, value: Option<bool>) -> FilterPatch {
        FilterPatch::virtual_copy(value)
    }

    pub fn set_named(&self, field: NamedField, value: Option<&str>) -> FilterPatch {
        FilterPatch::named(field, value)
    }
}

fn flag_rank(flag: &Flag) -> u8 {
    match flag {
        Flag::Pick => 0,
        Flag::Reject => 1,
        Flag::None => 2,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    Filter(FilterPatch),
    SaveSmartAlbum,
    Clear,
    ApplyPreset(String),
    DeletePreset(String),
    SavePreset,
}

pub fn abbreviate(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        value.to_owned()
    } else {
        let keep = max_chars.saturating_sub(1);
        format!("{}…", value.chars().take(keep).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_and_toggles_follow_the_existing_bar_order() {
        assert!(layout(1239.0, Presentation::Classic).two_rows);
        assert!(!layout(1240.0, Presentation::Classic).two_rows);
        assert!(layout(741.0, Presentation::Workspace(Some(Page::Properties))).narrow);
        assert!(!layout(742.0, Presentation::Workspace(Some(Page::Metadata))).two_rows);

        let snapshot = Snapshot {
            library: 1,
            rating: 0,
            rating_op: RatingOp::AtLeast,
            flags: vec![Flag::Reject],
            labels: vec![],
            unlabeled: false,
            kind: None,
            merged: None,
            edited: None,
            virtual_copy: None,
            camera: None,
            lens: None,
            keyword: None,
            cameras: vec![],
            lenses: vec![],
            keywords: vec![],
            presets: vec![],
            filtering: false,
            label_names: vec![],
            presentation: Presentation::Classic,
        };
        assert_eq!(
            snapshot.toggle_flag(Flag::Pick).entries(),
            &[(FilterField::Flag, FilterValue::Null), (FilterField::Flags, FilterValue::Flags(vec![Flag::Pick, Flag::Reject])),]
        );
        assert_eq!(
            snapshot.toggle_label(ColorLabel::Red).entries(),
            &[
                (FilterField::Label, FilterValue::Null),
                (FilterField::Labels, FilterValue::Labels(vec![ColorLabel::Red])),
                (FilterField::Unlabeled, FilterValue::Bool(false)),
            ]
        );
    }
}
