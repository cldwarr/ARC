use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::ReplacementLevel;

/// ARC Guard's view of the standard Windows taskbar (ADR-0005), shown in
/// ARC Studio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GuardStatus {
    /// The level chosen in the configuration.
    pub configured: ReplacementLevel,
    /// The level whose changes are applied right now.
    pub applied: ReplacementLevel,
    /// Safe Mode: no taskbar changes this session (`--safe-mode`, the tray
    /// menu, or automatic after a session that did not restore the taskbar).
    pub safe_mode: bool,
    /// ARC restored the taskbar at start-up because the previous session
    /// ended without doing so (crash, killed process).
    pub recovered: bool,
    /// The recovery hotkey; `None` when another app owns it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub recovery_hotkey: Option<String>,
    /// The Start menu shortcut that restores the taskbar, once created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub recovery_shortcut: Option<String>,
    /// Why the configured level could not be applied, if it could not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
}

/// Status for ARC's own system indicators in ARC Dock.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SystemStatus {
    /// `None` when there is no playback device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub volume: Option<VolumeStatus>,
    pub network: NetworkStatus,
    /// `None` on machines without a battery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub battery: Option<BatteryStatus>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VolumeStatus {
    /// 0–100, as the Windows volume slider.
    pub percent: u8,
    pub muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NetworkStatus {
    pub connectivity: NetworkConnectivity,
    /// The adapter of the default route; `None` when offline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind: Option<NetworkKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum NetworkConnectivity {
    #[default]
    None,
    Local,
    Internet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum NetworkKind {
    Ethernet,
    Wifi,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BatteryStatus {
    /// 0–100; `None` when Windows does not know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub percent: Option<u8>,
    pub charging: bool,
    pub on_ac: bool,
}

/// What a click on a Dock system control opens. Each maps to the Windows
/// surface the standard taskbar opens for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SystemSurface {
    /// Quick settings (network, volume, battery): Win+A.
    QuickSettings,
    /// Notification center and calendar: Win+N.
    Notifications,
    /// The notification area (hidden tray icons): Win+B.
    Tray,
}
