//! ARC Widgets contracts (SDK v1, ADR-0007, ADR-0011).
//!
//! A widget type is described by a [`WidgetManifest`]; the user's Dock holds
//! [`WidgetInstanceConfig`]s. Data comes from Rust data providers
//! ([`WidgetProviderId`]) as typed [`WidgetPayload`]s; widgets never call
//! backend commands other than [`WidgetCommand`], each checked against the
//! manifest's permissions.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Version of the widget SDK this build of ARC implements (semver
/// `major.minor`). A manifest is accepted when its major version matches
/// and its minor version is not newer.
pub const WIDGET_SDK_VERSION: &str = "1.0";

/// Describes a widget type. Built-in manifests live in `arc-widgets`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetManifest {
    /// Stable unique id, `publisher.name` (e.g. `arc.clock`).
    pub id: String,
    /// SDK version the widget was written for (`major.minor`).
    pub sdk: String,
    /// The widget's own version (semver).
    pub version: String,
    pub name: String,
    pub description: String,
    pub publisher: String,
    /// Glyph name for built-in widgets (ARC Studio gallery).
    pub icon: String,
    pub presentations: Vec<WidgetPresentation>,
    pub sizes: Vec<WidgetSize>,
    pub default_size: WidgetSize,
    /// Capabilities the widget needs; anything else is refused.
    pub permissions: Vec<String>,
    /// Where the widget's data comes from; `None` for widgets that only use
    /// the frontend (e.g. a clock).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub provider: Option<WidgetProviderId>,
    pub update: WidgetUpdate,
    /// Per-instance settings, with defaults.
    pub settings: Vec<WidgetSettingSpec>,
    /// Largest persisted state per instance, in bytes (0 = none).
    pub state_max_bytes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WidgetPresentation {
    /// Small view inside ARC Dock.
    Compact,
    /// Larger panel (ARC Panels, Phase 7).
    Expanded,
}

/// Width of a compact widget in Dock cells (height is one cell):
/// 1×1, 2×1 or 3×1, chosen in the widget's menu in ARC Dock or in ARC Studio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WidgetSize {
    /// One Dock cell (1×1).
    S,
    /// Two Dock cells (2×1).
    M,
    /// Three Dock cells (3×1).
    L,
}

impl WidgetSize {
    /// How many Dock cells the widget is wide.
    pub fn cells(self) -> u8 {
        match self {
            Self::S => 1,
            Self::M => 2,
            Self::L => 3,
        }
    }
}

/// ARC Studio drags a widget from its gallery over ARC Dock. ARC Core reads
/// the cursor and sends every Dock where it is in that Dock window (CSS
/// pixels from its top-left corner, any monitor and DPI); the Dock under the
/// pointer shows where the widget would go.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetDrag {
    /// The widget type being dragged ([`WidgetManifest::id`]).
    pub widget: String,
    /// The size chosen in the gallery; the widget lands at it.
    pub size: WidgetSize,
    pub phase: WidgetDragPhase,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WidgetDragPhase {
    Move,
    /// The button was released: the Dock under the pointer adds the widget.
    Drop,
    Cancel,
}

/// Rust data providers available to widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WidgetProviderId {
    /// CPU, memory and GPU load (polling; Windows has no event for it).
    SystemMetrics,
    /// The current media session (WinRT events).
    Media,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetUpdate {
    /// What the widget's provider does while no Dock is on screen.
    pub when_hidden: WhenHidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WhenHidden {
    /// Stop updating (polling providers): no cost while hidden.
    Pause,
    /// Keep listening (event providers are free while idle).
    Continue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetSettingSpec {
    pub key: String,
    pub label: String,
    pub kind: WidgetSettingKind,
    pub default: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum WidgetSettingKind {
    /// One of a fixed list of values.
    #[serde(rename_all = "camelCase")]
    Choice { options: Vec<WidgetSettingOption> },
    /// Free text up to `max_len` characters.
    #[serde(rename_all = "camelCase")]
    Text { max_len: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetSettingOption {
    pub value: String,
    pub label: String,
}

/// A widget placed in ARC Dock, as stored in `config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetInstanceConfig {
    /// Unique within the configuration; same character set as pin ids.
    pub id: String,
    /// The widget type ([`WidgetManifest::id`]).
    pub widget: String,
    /// `None` uses the manifest's default size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub size: Option<WidgetSize>,
    /// Values for the manifest's settings; missing keys use defaults.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<String, String>,
}

impl WidgetInstanceConfig {
    pub const MAX_INSTANCES: usize = 16;

    pub fn new(id: &str, widget: &str) -> Self {
        Self {
            id: id.into(),
            widget: widget.into(),
            size: None,
            settings: BTreeMap::new(),
        }
    }

    /// Widgets in a new configuration: the media widget (shown only while
    /// something plays) and System Monitor.
    pub fn defaults() -> Vec<Self> {
        vec![
            Self::new("media", "arc.media"),
            Self::new("system-monitor", "arc.system-monitor"),
        ]
    }
}

/// A widget instance resolved against its manifest: size and every setting
/// are known and valid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetInstance {
    pub id: String,
    pub widget: String,
    pub size: WidgetSize,
    pub settings: BTreeMap<String, String>,
}

/// Everything a widget host needs at start-up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetsSnapshot {
    pub sdk: String,
    pub catalog: Vec<WidgetManifest>,
    pub instances: Vec<WidgetInstance>,
    /// Latest data of every running provider.
    pub data: Vec<WidgetData>,
}

/// Data or health of one provider (`arc://widgets/data`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetData {
    pub provider: WidgetProviderId,
    /// Increases with every message of this provider.
    pub rev: u32,
    pub health: ProviderHealth,
    /// The latest payload; kept while the provider restarts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub payload: Option<WidgetPayload>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "state", rename_all = "camelCase")]
#[ts(export)]
pub enum ProviderHealth {
    Running,
    /// No Dock is on screen and the provider pauses meanwhile.
    Paused,
    /// The provider failed and starts again after a delay.
    #[serde(rename_all = "camelCase")]
    Restarting {
        attempt: u32,
        retry_in_ms: u32,
    },
    /// The provider failed too often and was stopped until ARC restarts.
    #[serde(rename_all = "camelCase")]
    Failed {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum WidgetPayload {
    SystemMetrics(SystemMetrics),
    Media(MediaState),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SystemMetrics {
    /// 0–100, all logical processors.
    pub cpu_percent: f32,
    /// 0–100, physical memory in use.
    pub memory_percent: f32,
    pub memory_used_mb: u32,
    pub memory_total_mb: u32,
    /// 0–100, busiest GPU engine; `None` when Windows reports no GPU counters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub gpu_percent: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MediaState {
    /// The session Windows considers current; `None` when nothing plays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub session: Option<MediaSession>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MediaSession {
    pub title: String,
    pub artist: String,
    /// AppUserModelID of the playing app.
    pub source_app: String,
    /// Display name of the playing app, when Windows knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub source_name: Option<String>,
    pub playback: MediaPlayback,
    pub can_play_pause: bool,
    pub can_next: bool,
    pub can_previous: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MediaPlayback {
    Playing,
    Paused,
    Stopped,
    /// Opening, changing or closed.
    Other,
}

/// The only actions a widget can ask ARC Core for. Each needs a permission
/// in the widget's manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum WidgetCommand {
    MediaPlayPause,
    MediaNext,
    MediaPrevious,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_is_tagged_by_kind() {
        let json =
            serde_json::to_value(WidgetPayload::Media(MediaState::default())).expect("serialize");
        assert_eq!(json, serde_json::json!({ "kind": "media" }));
        let health = serde_json::to_value(ProviderHealth::Restarting {
            attempt: 2,
            retry_in_ms: 1000,
        })
        .expect("serialize");
        assert_eq!(
            health,
            serde_json::json!({ "state": "restarting", "attempt": 2, "retryInMs": 1000 })
        );
    }

    #[test]
    fn instance_config_omits_defaults() {
        let json = serde_json::to_value(WidgetInstanceConfig::new("clock", "arc.clock"))
            .expect("serialize");
        assert_eq!(
            json,
            serde_json::json!({ "id": "clock", "widget": "arc.clock" })
        );
        let back: WidgetInstanceConfig = serde_json::from_value(
            serde_json::json!({ "id": "c", "widget": "arc.clock", "size": "m" }),
        )
        .expect("deserialize");
        assert_eq!(back.size, Some(WidgetSize::M));
    }

    #[test]
    fn command_is_tagged() {
        let cmd: WidgetCommand =
            serde_json::from_value(serde_json::json!({ "kind": "mediaNext" })).expect("parse");
        assert_eq!(cmd, WidgetCommand::MediaNext);
        assert!(
            serde_json::from_value::<WidgetCommand>(serde_json::json!({ "kind": "rm" })).is_err()
        );
    }
}
