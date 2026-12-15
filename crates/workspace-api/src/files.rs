//! Display rows for the export review. Paths are labels here, never write permissions.
#[derive(Debug, PartialEq, Eq)]
pub enum Placement {
    Write,
    Renumber,
    Replace,
    Skip,
    Error(String),
}
#[derive(Debug)]
pub struct CheckedFile {
    pub source_name: String,
    pub path: String,
    pub action: Placement,
}

pub struct NameExample {
    pub index: usize,
    pub source: String,
    pub destination: String,
}

pub enum OutputLine<'a> {
    Failure(Option<&'a str>, &'a str),
    Path(&'a str),
}
