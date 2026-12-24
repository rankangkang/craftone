//! Immutable Light, HDR and SDR Rendition presentation data.
use crate::{PhotoRef, edit::Scalar};

pub const HDR_MAX_ROW: usize = 0;
pub const LIGHT_FIRST_ROW: usize = 1;
pub const LIGHT_COUNT: usize = 6;
pub const SDR_FIRST_ROW: usize = LIGHT_FIRST_ROW + LIGHT_COUNT;
pub const SDR_COUNT: usize = 6;

/// The Light group in panel order: HDR headroom, six Light controls and open SDR rows.
#[derive(Clone, Debug)]
pub struct Light {
    pub photo: PhotoRef,
    pub hdr: bool,
    pub hdr_visualize: bool,
    pub sdr_open: bool,
    pub rows: Vec<Scalar>,
}

impl Light {
    pub fn hdr_max(&self) -> Option<&Scalar> {
        self.rows.get(HDR_MAX_ROW)
    }

    pub fn light(&self) -> &[Scalar] {
        self.rows.get(LIGHT_FIRST_ROW..SDR_FIRST_ROW).unwrap_or(&[])
    }

    pub fn sdr(&self) -> &[Scalar] {
        self.rows.get(SDR_FIRST_ROW..SDR_FIRST_ROW + SDR_COUNT).unwrap_or(&[])
    }
}

/// UI-only Light state changes that still belong to the displayed photo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    SetHdrVisualize { photo: PhotoRef, on: bool },
    ToggleSdr { photo: PhotoRef },
}
