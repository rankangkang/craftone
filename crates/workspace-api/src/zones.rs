//! Immutable Exposure Zones presentation data, reusable by global and mask editing.
use crate::{PhotoRef, edit::Scalar};

#[derive(Clone, Debug)]
pub struct Zones {
    pub photo: PhotoRef,
    /// `None` for the global Light zones, or a mask id for local zones.
    pub mask: Option<u32>,
    pub open: bool,
    pub warning: bool,
    pub rows: Vec<Scalar>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Toggle { photo: PhotoRef, mask: Option<u32> },
    Reset { photo: PhotoRef, mask: Option<u32> },
}
