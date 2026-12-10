//! ARC Layout Engine — window geometry (ARCHITECTURE §9).
//!
//! Pure functions in physical pixels. The frontend owns the arrangement of
//! items inside the Dock; this module owns where the Dock window goes on a
//! monitor and which parts of it are hit-testable.

mod dock;
mod geometry;
mod panel;

pub use dock::{DockPlacement, LayoutError, RoundedRect, place_dock, validate_layout};
pub use geometry::{MonitorGeometry, RectPx};
pub use panel::{PanelPlacement, place_panel};
