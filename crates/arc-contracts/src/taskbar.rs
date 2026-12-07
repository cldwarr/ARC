//! Taskbar contracts: what ARC Dock shows for pinned and running apps
//! (ARCHITECTURE §5: snapshot + delta with a revision number).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Opaque window identifier. Window handles have 32 significant bits on
/// 64-bit Windows, so they fit a JSON number exactly.
pub type WindowId = u32;

/// Full taskbar state. The Dock requests it at start and whenever it misses
/// a revision.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TaskbarSnapshot {
    pub rev: u32,
    /// Dock order: pinned apps in configuration order, then running apps in
    /// the order they first appeared.
    pub items: Vec<TaskbarItem>,
    /// The taskbar window that is (or owns) the foreground window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub foreground: Option<WindowId>,
}

/// A pinned app, a running app, or both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TaskbarItem {
    /// Stable key: `pin:<id>` for pinned apps, `app:<identity>` otherwise.
    pub key: String,
    /// Set when the app is pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pin_id: Option<String>,
    pub name: String,
    /// Path under `arc-icon://`, e.g. `pinned/explorer` or `app/1f2e…`.
    pub icon: String,
    /// Changes when the icon source changes (cache busting).
    pub icon_version: String,
    /// False for a pinned app Windows cannot resolve.
    pub available: bool,
    /// Open windows, in the order they appeared.
    pub windows: Vec<TaskbarWindow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TaskbarWindow {
    pub id: WindowId,
    pub title: String,
    pub minimized: bool,
    /// The window asked for attention (`FlashWindowEx`); cleared on activation.
    pub flashing: bool,
}

/// Changes since `base_rev`. If `base_rev` is not the revision the Dock
/// holds, the Dock requests a new snapshot instead of applying the delta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TaskbarDelta {
    pub base_rev: u32,
    pub rev: u32,
    /// Items that are new or changed, in full.
    pub upserted: Vec<TaskbarItem>,
    /// Keys of items that are gone.
    pub removed: Vec<String>,
    /// The complete item order after this delta.
    pub order: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub foreground: Option<WindowId>,
}
