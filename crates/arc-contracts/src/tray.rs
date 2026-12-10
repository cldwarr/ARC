//! ARC Tray, variant B: ARC hosts the notification area (ADR-0017). App icons
//! are drawn in ARC Dock; the rest open in ARC's own overflow panel.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Panel instance id of the overflow ("hidden icons") panel.
pub const TRAY_OVERFLOW: &str = "tray_overflow";

/// One notification-area icon of an app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TrayItem {
    /// Stable while the icon exists; used for clicks.
    pub id: String,
    /// Stable across restarts (`<exe>|<uid>` or `guid:<hex>`): pins use it.
    pub pin_id: String,
    /// The app's tooltip (may be empty).
    pub tooltip: String,
    /// The executable's file name, for labels when there is no tooltip.
    pub app: String,
    /// `arc-icon` URL of the image; absent until the app sent one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub icon: Option<String>,
    /// Shown in ARC Dock (Windows "show on taskbar" or pinned in ARC);
    /// otherwise in the overflow panel.
    pub in_dock: bool,
}

/// What ARC Tray currently shows.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TrayState {
    /// ARC hosts the tray right now (switched on and not in Safe Mode).
    pub hosting: bool,
    pub items: Vec<TrayItem>,
}

/// How the user activated an icon in ARC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TrayClickKind {
    Left,
    Right,
    Double,
    Middle,
    Hover,
    /// Enter or Space on a focused icon.
    Key,
}
