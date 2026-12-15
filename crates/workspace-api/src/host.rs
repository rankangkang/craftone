//! Information needed by browser storage. No catalog objects escape.
pub struct BackupRequest<'a> {
    pub unsaved: Option<(usize, &'a str)>,
    pub photos: usize,
    pub originals: Box<dyn Iterator<Item = (&'a str, &'a str)> + 'a>,
}
/// Hosts may include a count when they can report it at handoff.
pub struct BackupStarted {
    pub photos: Option<usize>,
}
