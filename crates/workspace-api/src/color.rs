//! Immutable top-level Color adjustment presentation data.
use crate::{PhotoRef, edit::Scalar};

#[derive(Clone, Debug)]
pub struct Color {
    pub photo: PhotoRef,
    pub scalars: Vec<Scalar>,
}
