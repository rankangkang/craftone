//! Slideshow export settings model and option tables.

pub const SIZE_MIN: usize = 64;
pub const SIZE_MAX: usize = 8192;
pub const VIDEO_MIN: usize = 64;
pub const VIDEO_MAX: usize = 2160;
pub const FPS: [u32; 4] = [24, 25, 30, 60];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Format {
    #[default]
    Pdf,
    Jpeg,
    Video,
}

impl Format {
    pub fn id(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Jpeg => "jpeg",
            Self::Video => "video",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "pdf" => Some(Self::Pdf),
            "jpeg" | "jpg" => Some(Self::Jpeg),
            "video" => Some(Self::Video),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportSettings {
    pub format: Format,
    pub size: usize,
    pub quality: u8,
    pub fps: u32,
    pub container: String,
    pub full_screen: bool,
    pub speed: u8,
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self { format: Format::Pdf, size: 1920, quality: 90, fps: 30, container: "mp4".into(), full_screen: true, speed: 10 }
    }
}

impl ExportSettings {
    pub fn for_format(format: Format) -> Self {
        match format {
            Format::Video => Self { format, size: 720, quality: 75, ..Self::default() },
            _ => Self { format, ..Self::default() },
        }
    }

    pub fn extension(&self) -> Option<&'static str> {
        match self.format {
            Format::Pdf => Some("pdf"),
            Format::Jpeg => None,
            Format::Video => Some(if self.container == "webm" { "webm" } else { "mp4" }),
        }
    }
}

pub const FORMATS: [(Format, &str, &str); 3] = [(Format::Pdf, "PDF", "pdf"), (Format::Jpeg, "JPEG", "jpeg"), (Format::Video, "Video", "video")];
pub const IMAGE_SIZES: [(usize, &str); 3] = [(1024, "1024 px"), (1920, "1920 px"), (3840, "3840 px")];
pub const VIDEO_SIZES: [(usize, &str); 2] = [(720, "720p"), (1080, "1080p")];
pub const FRAME_RATES: [(u32, &str); 2] = [(24, "24 fps"), (30, "30 fps")];
pub const CONTAINERS: [(bool, &str); 2] = [(false, "MP4"), (true, "WebM")];
