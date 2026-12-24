//! Small local-edit views. Image samples and vector paths stay with the renderer.
use crate::PhotoRef;

#[derive(Clone, Copy, Debug)]
pub struct Layer<'a> {
    pub id: u32,
    pub name: &'a str,
    pub visible: bool,
    pub inverted: bool,
    pub selected: bool,
    pub count: usize,
}

#[derive(Clone, Copy, Debug)]
pub enum Local<'a> {
    Select(u32),
    Visible(u32),
    Invert(u32),
    Rename(u32, &'a str),
    RenameComponent(u32, usize, &'a str),
    PickSpot(usize),
    RefreshSpot(usize),
    DeleteSpot(usize),
    Catchlight(usize, bool),
    DeleteEye(usize),
}
#[derive(Clone, Copy, Debug)]
pub struct LocalRequest<'a> {
    pub photo: PhotoRef,
    pub action: Local<'a>,
}
#[derive(Clone, Copy, Debug)]
pub struct Repair {
    pub index: usize,
    pub kind: &'static str,
    pub position: [f32; 2],
}
