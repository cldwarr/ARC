//! ARC Quick: ARC's own network and sound panels (ADR-0016). They open as
//! built-in ARC Panels (ADR-0013) from the Dock's system indicators.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{NetworkStatus, VolumeStatus};

/// Panel instance ids of the built-in quick panels. They never collide with
/// widget instance ids (those use `-`, never `_`).
pub const QUICK_NETWORK: &str = "quick_network";
pub const QUICK_SOUND: &str = "quick_sound";

/// A playback device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// One app in the volume mixer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AudioApp {
    /// Process id; 0 for Windows system sounds.
    pub pid: u32,
    pub name: String,
    /// `arc-icon` URL of the app's icon, if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub icon: Option<String>,
    pub percent: u8,
    pub muted: bool,
    /// Playing right now.
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SoundState {
    /// Master volume of the default device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub volume: Option<VolumeStatus>,
    pub devices: Vec<AudioDevice>,
    pub apps: Vec<AudioApp>,
}

/// A Wi‑Fi network in range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WifiNetwork {
    pub ssid: String,
    /// 0–100.
    pub signal: u8,
    pub secured: bool,
    /// Windows remembers it (no password needed).
    pub known: bool,
    pub connected: bool,
    /// ARC can join it (not an enterprise network).
    pub supported: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NetworkState {
    pub connection: NetworkStatus,
    /// A Wi‑Fi adapter exists.
    pub wifi_present: bool,
    /// Wi‑Fi radio on/off; absent when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub wifi_on: Option<bool>,
    /// Windows 11 24H2+: the network list needs the location permission.
    pub location_denied: bool,
    pub networks: Vec<WifiNetwork>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub bluetooth_on: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub airplane: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RadioSwitch {
    Wifi,
    Bluetooth,
    Airplane,
}

/// What happened to a Wi‑Fi join request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WifiJoin {
    /// Joining started; [`NetworkState`] shows when it is connected.
    Started,
    /// Joining started with a profile ARC created; forget it if it fails.
    StartedNew,
    NeedsPassword,
    BadPassword,
    /// Enterprise sign-in: only Windows Settings can join it.
    Unsupported,
    NotInRange,
}

/// Windows Settings pages the quick panels link to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SettingsPage {
    Network,
    Wifi,
    Bluetooth,
    Sound,
    VolumeMixer,
    Location,
}
