//! ARC Panels: Expanded widget views in their own windows above the Dock
//! (ADR-0013).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::RectDip;

/// Sent by ARC Dock when a compact widget is clicked. Coordinates are CSS
/// pixels of the Dock window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PanelRequest {
    /// Widget instance id.
    pub instance: String,
    /// The compact widget.
    pub anchor: RectDip,
    /// Top edge of the Dock surface.
    pub dock_top: f64,
}

/// Sent to a panel window when it opens, closes or changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PanelState {
    pub open: bool,
    pub pinned: bool,
    /// Tallest the panel may be (CSS pixels); taller content scrolls.
    pub max_height: f64,
}

/// Sent by a panel window whenever its natural size changes (CSS pixels).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PanelSize {
    pub width: f64,
    pub height: f64,
    pub radius: f64,
}
