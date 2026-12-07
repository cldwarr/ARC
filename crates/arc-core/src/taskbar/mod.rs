//! ARC Core taskbar logic (Phase 4): which windows belong to which Dock
//! item, item order, revisions and click behaviour.
//!
//! Pure and Windows-free: the platform layer observes windows and resolves
//! identities; this module only decides. Everything here is unit-tested with
//! hand-made windows instead of a live desktop.

mod click;
mod delta;
mod model;

pub use click::{ClickAction, click_action};
pub use delta::diff;
pub use model::{
    AppIdentity, AppPresentation, ObservedWindow, PinnedEntry, TaskbarModel, normalize_aumid,
    normalize_path,
};
