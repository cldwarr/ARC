//! ARC Dock contracts.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// What the Dock window renders, resolved by ARC Core from the configuration
/// and the shell (display names, availability).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DockState {
    pub pinned: Vec<DockPinnedItem>,
    pub icon_size: u32,
    /// The DWM system backdrop (acrylic) is active behind the window. When
    /// false the frontend paints the opaque fallback material (design E2).
    pub system_backdrop: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DockPinnedItem {
    pub id: String,
    pub name: String,
    /// False when Windows cannot resolve the target (app uninstalled, path missing).
    pub available: bool,
    /// Changes when the pin's target changes; part of the icon URL so cached
    /// icons are never stale.
    pub icon_version: String,
}

/// A rectangle in CSS (device-independent) pixels relative to the Dock window.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RectDip {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Sent by the Dock window whenever its content geometry changes (never per
/// frame). ARC Core sizes and places the native window from it and makes only
/// the Dock and its overlays hit-testable; the rest of the window is
/// click-through and invisible (ADR-0008).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DockLayout {
    /// Size the window must have to contain the Dock and room for overlays.
    pub window_width: f64,
    pub window_height: f64,
    /// The Dock body inside the window. It is what alignment and the edge
    /// offset apply to.
    pub dock: RectDip,
    /// Corner radius of the Dock body.
    pub dock_radius: f64,
    /// Currently visible overlays (tooltips), each with its own radius.
    pub overlays: Vec<DockOverlay>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DockOverlay {
    pub rect: RectDip,
    pub radius: f64,
}

impl DockLayout {
    /// Upper bound for any window dimension, to reject absurd requests.
    pub const MAX_WINDOW_DIP: f64 = 8192.0;
    pub const MAX_OVERLAYS: usize = 4;
}
