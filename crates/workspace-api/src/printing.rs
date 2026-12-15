//! Resolved print image in screen points, before clipping to the cell.
pub struct Image {
    pub size: [f32; 2],
    pub rotated: bool,
}

/// Folder order and original template indices are stable within this view.
#[derive(Debug)]
pub struct Templates {
    pub library: u64,
    pub folders: Vec<Option<String>>,
    pub rows: Vec<Vec<Template>>,
}
#[derive(Debug)]
pub struct Template {
    pub index: usize,
    pub name: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder<'a> {
    Keep,
    User,
    Named(&'a str),
}
#[derive(Clone, Copy, Debug)]
pub enum TemplateAction<'a> {
    Save { name: &'a str, folder: Folder<'a> },
    Apply(&'a str),
    Delete(&'a str),
    Move { name: &'a str, folder: Option<&'a str> },
    Import { path: &'a str, folder: Option<&'a str> },
    Export { name: &'a str, path: &'a str },
    CreateFolder(&'a str),
    RenameFolder { from: &'a str, to: &'a str },
    DeleteFolder(&'a str),
}
