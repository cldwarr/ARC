//! ARC Dock window previews (ARCHITECTURE §4): a separate `preview` window
//! draws the cards; DWM draws the live thumbnails into the slots the cards
//! report.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{RectDip, WindowId};

/// Sent by ARC Dock when the pointer rests on a running app. Coordinates are
/// CSS pixels of the Dock window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PreviewRequest {
    /// The taskbar item (`TaskbarItem::key`).
    pub key: String,
    /// The app's Dock tile.
    pub anchor: RectDip,
    /// Top edge of the Dock surface, above which the preview opens.
    pub dock_top: f64,
}

/// What the preview window shows. Coordinates are CSS pixels of the preview
/// window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PreviewContent {
    /// Grows with every change; slot reports for an older `seq` are ignored.
    pub seq: u32,
    pub key: String,
    pub app_name: String,
    /// `arc-icon://` path of the app icon.
    pub icon: String,
    pub icon_version: String,
    pub windows: Vec<PreviewWindow>,
    /// Horizontal centre of the Dock tile; the card is centred on it.
    pub anchor_x: f64,
    /// True when the preview was hidden before: the card plays its appear
    /// animation. False when it moves from another app: content swaps only.
    pub appear: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PreviewWindow {
    pub id: WindowId,
    pub title: String,
    pub minimized: bool,
    /// Source size in physical pixels, for the slot's aspect ratio; absent
    /// when Windows cannot tell (the slot then uses 16:10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub aspect: Option<f64>,
}

/// Sent by the preview window after laying out a [`PreviewContent`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PreviewLayout {
    pub seq: u32,
    /// The card: the only part of the window that is drawn and clickable.
    pub card: RectDip,
    pub radius: f64,
    pub slots: Vec<PreviewSlot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PreviewSlot {
    pub id: WindowId,
    pub rect: RectDip,
}
