//! Immutable Red Eye / Pet Eye models and typed actions.
use crate::{
    PhotoRef,
    edit::{EditPhase, Slider},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    PupilSize,
    Darken,
}

impl Field {
    pub const ALL: [Self; 2] = [Self::PupilSize, Self::Darken];

    pub const fn key(self) -> &'static str {
        match self {
            Self::PupilSize => "pupilSize",
            Self::Darken => "darken",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::PupilSize => "Pupil Size",
            Self::Darken => "Darken",
        }
    }

    pub const fn template_id(self) -> &'static str {
        match self {
            Self::PupilSize => "redEye.pupilSize",
            Self::Darken => "redEye.darken",
        }
    }

    pub fn control(self, index: usize) -> String {
        format!("redEye.{index}.{}", self.key())
    }
}

/// The photo, eye, eye count, eye geometry bits and kind the numeric values belong to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Owner {
    pub photo: PhotoRef,
    pub index: usize,
    pub count: usize,
    pub geometry: [u64; 4],
    pub pet: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Selected {
    pub owner: Owner,
    pub catchlight: bool,
    pub pupil: Slider,
    pub darken: Slider,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RedEye {
    pub photo: PhotoRef,
    pub revision: u64,
    pub active: bool,
    pub pet_mode: bool,
    pub count: usize,
    pub selected: Option<Selected>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edit {
    pub photo: PhotoRef,
    pub owner: Owner,
    pub field: Field,
    pub phase: EditPhase,
    pub value: f64,
    pub interaction: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    SetPet { photo: PhotoRef, pet: bool },
    Edit(Edit),
    SetCatchlight { photo: PhotoRef, index: usize, pet: bool, on: bool },
    Delete { photo: PhotoRef, index: usize },
    DeleteAll { photo: PhotoRef },
}

impl Action {
    pub fn photo(&self) -> PhotoRef {
        match self {
            Self::SetPet { photo, .. } | Self::SetCatchlight { photo, .. } | Self::Delete { photo, .. } | Self::DeleteAll { photo } => *photo,
            Self::Edit(edit) => edit.photo,
        }
    }
}
