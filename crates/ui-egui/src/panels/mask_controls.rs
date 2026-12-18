//! Compatibility path for the shared Masking hit primitive.
//!
//! The implementation lives in `lightcraft-workspace-ui::mask_hit`; existing Masking callers
//! continue to reach it through `panels::masking::controls`.
pub(in crate::panels) use lightcraft_workspace_ui::mask_hit::{Fill, Hit, measuring};
