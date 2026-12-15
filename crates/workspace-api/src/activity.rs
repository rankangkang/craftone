//! An activity snapshot is valid in one open library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Count,
    Bytes,
    Percent,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: u64,
    pub label: String,
    pub detail: String,
    pub done: u64,
    pub total: u64,
    pub unit: Unit,
    pub waiting: bool,
    pub age_ms: u64,
    pub cancellable: bool,
    pub cancelling: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cancel {
    pub library: u64,
    pub id: u64,
}
