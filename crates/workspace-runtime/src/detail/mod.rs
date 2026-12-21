//! Session adapters for Detail canvas snapshots and registered commands.

pub mod crop;
pub mod info;
pub mod point_pick;

pub use crop::Cache as CropCache;
pub use point_pick::PointPick;
