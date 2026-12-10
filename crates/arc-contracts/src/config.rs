//! Persisted user configuration (ADR-0004).
//!
//! Every struct uses `#[serde(default)]` so that a config written by an older
//! ARC build with fewer fields still loads. Structural changes that defaults
//! cannot express bump [`CONFIG_SCHEMA_VERSION`] and add a migration in
//! `arc-core::config::migrate`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::WidgetInstanceConfig;

/// Current on-disk configuration schema version.
pub const CONFIG_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ArcConfig {
    pub schema_version: u32,
    pub appearance: AppearanceConfig,
    pub dock: DockConfig,
    pub taskbar: TaskbarConfig,
    /// ARC Tray (ADR-0017).
    pub tray: TrayConfig,
    /// The first-run guide in ARC Studio was finished or skipped (E19).
    /// Absent in older configs: they see the guide once.
    pub onboarded: bool,
    /// Widgets in ARC Dock, in order (between the apps and the system area).
    pub widgets: Vec<WidgetInstanceConfig>,
}

impl Default for ArcConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            appearance: AppearanceConfig::default(),
            dock: DockConfig::default(),
            taskbar: TaskbarConfig::default(),
            tray: TrayConfig::default(),
            onboarded: false,
            widgets: WidgetInstanceConfig::defaults(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct AppearanceConfig {
    pub theme: ThemePreference,
    /// Honour the OS "reduce motion" setting in addition to this flag.
    pub reduce_motion: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ThemePreference {
    /// Light or Dark, following Windows.
    #[default]
    System,
    Light,
    Dark,
    /// Warm sand and paper (light).
    Beige,
    /// Cool, icy blue-white (light).
    Frost,
    /// Neutral grey, no blue (dark).
    Graphite,
    /// True black for OLED screens (dark).
    Oled,
    /// Violet dusk (dark).
    Dusk,
}

impl ThemePreference {
    /// Whether the theme is dark; `None` for [`ThemePreference::System`].
    pub const fn is_dark(self) -> Option<bool> {
        match self {
            Self::System => None,
            Self::Light | Self::Beige | Self::Frost => Some(false),
            Self::Dark | Self::Graphite | Self::Oled | Self::Dusk => Some(true),
        }
    }
}

/// ARC Dock geometry, in device-independent pixels (design extension E7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct DockConfig {
    /// Show ARC Dock. When false the Dock window is destroyed (no memory cost).
    pub enabled: bool,
    pub alignment: DockAlignment,
    /// Distance between the Dock and the bottom edge of the work area.
    pub edge_offset: u32,
    /// Application icon size inside a 44×44 hit target.
    pub icon_size: u32,
    /// Pinned applications, in Dock order.
    pub pinned: Vec<PinnedApp>,
    /// Monitors that show ARC Dock.
    pub displays: DockDisplays,
    /// Reserve screen space for the Dock (documented app bar), so maximized
    /// windows end above it instead of underneath.
    pub reserve_space: bool,
    /// Icons grow under the pointer (design extension E15).
    pub magnify: DockMagnify,
}

/// Hover magnification of ARC Dock icons, like an arc (E15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct DockMagnify {
    pub enabled: bool,
    /// How large the icon under the pointer grows.
    pub size: MagnifySize,
    /// How many neighbours grow with it (the width of the arc).
    pub width: MagnifyWidth,
    /// The Dock body rises under the magnified icons, like water.
    pub water: bool,
}

impl Default for DockMagnify {
    fn default() -> Self {
        Self {
            enabled: true,
            size: MagnifySize::Medium,
            width: MagnifyWidth::Normal,
            water: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MagnifySize {
    /// 1.3×
    Small,
    /// 1.6×
    #[default]
    Medium,
    /// 1.9×
    Large,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MagnifyWidth {
    /// The icon and its closest neighbours.
    Narrow,
    #[default]
    Normal,
    /// A long, gentle arc.
    Wide,
}

impl DockConfig {
    pub const EDGE_OFFSET_RANGE: std::ops::RangeInclusive<u32> = 0..=64;
    pub const ICON_SIZE_RANGE: std::ops::RangeInclusive<u32> = 24..=40;
    pub const MAX_PINNED: usize = 64;
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            alignment: DockAlignment::Center,
            edge_offset: 8,
            icon_size: 32,
            pinned: PinnedApp::defaults(),
            displays: DockDisplays::Primary,
            reserve_space: false,
            magnify: DockMagnify::default(),
        }
    }
}

/// An application pinned to ARC Dock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PinnedApp {
    /// Stable identifier, unique within the Dock (used in icon URLs).
    pub id: String,
    /// Display name override. `None` uses the name Windows shows for the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub name: Option<String>,
    pub target: LaunchTarget,
}

impl PinnedApp {
    pub const MAX_ID_LEN: usize = 64;
    pub const MAX_TARGET_LEN: usize = 1024;

    fn aumid(id: &str, aumid: &str) -> Self {
        Self {
            id: id.into(),
            name: None,
            target: LaunchTarget::AppUserModelId { id: aumid.into() },
        }
    }

    /// Applications present on a standard Windows 11 installation. A default
    /// that is missing on a given machine is shown as unavailable, never faked.
    pub fn defaults() -> Vec<Self> {
        vec![
            Self::aumid("explorer", "Microsoft.Windows.Explorer"),
            Self::aumid("terminal", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"),
            Self::aumid("notepad", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"),
            Self::aumid(
                "settings",
                "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
            ),
        ]
    }
}

/// What launching a pinned application opens.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum LaunchTarget {
    /// An executable, shortcut or document path. Environment variables such
    /// as `%WINDIR%` are expanded.
    #[serde(rename_all = "camelCase")]
    Path { path: String },
    /// An AppUserModelID (packaged apps and apps registered in Start).
    #[serde(rename_all = "camelCase")]
    AppUserModelId { id: String },
}

impl LaunchTarget {
    pub fn value(&self) -> &str {
        match self {
            Self::Path { path } => path,
            Self::AppUserModelId { id } => id,
        }
    }
}

/// Which monitors show ARC Dock. Every Dock shows the same apps, like the
/// Windows option "show taskbar apps on all taskbars".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DockDisplays {
    /// Only the primary monitor (the default; one WebView2 window).
    #[default]
    Primary,
    /// Every monitor (one Dock window, and one WebView2 renderer, per monitor).
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DockAlignment {
    Start,
    #[default]
    Center,
    End,
}

/// How ARC treats the standard Windows taskbar (ADR-0005).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct TaskbarConfig {
    pub replacement_level: ReplacementLevel,
}

/// ARC Tray, variant B: ARC hosts the notification area (ADR-0017).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct TrayConfig {
    /// ARC receives app icons and shows them in ARC Dock. Explorer still gets
    /// every message, so switching off (or ARC stopping) loses nothing.
    pub host: bool,
    /// Icons the user chose to show in ARC Dock (`TrayItem::pin_id`), in
    /// addition to those Windows shows on the taskbar.
    pub pinned: Vec<String>,
}

impl TrayConfig {
    pub const MAX_PINNED: usize = 64;
    pub const MAX_PIN_LEN: usize = 300;
}

impl Default for TrayConfig {
    fn default() -> Self {
        Self {
            host: true,
            pinned: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ReplacementLevel {
    /// Level 0: ARC runs alongside the standard taskbar.
    #[default]
    Coexist,
    /// Level 1: standard taskbar set to auto-hide (documented API).
    AutoHide,
    /// Level 2: standard taskbar hidden (undocumented behaviour, opt-in).
    Hidden,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_round_trips_through_json() {
        let config = ArcConfig::default();
        let json = serde_json::to_string(&config).expect("serialize");
        let back: ArcConfig = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(config, back);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let config: ArcConfig =
            serde_json::from_str(r#"{"schemaVersion":1,"appearance":{"theme":"dark"}}"#)
                .expect("deserialize partial config");
        assert_eq!(config.appearance.theme, ThemePreference::Dark);
        assert_eq!(config.dock, DockConfig::default());
        assert_eq!(config.taskbar.replacement_level, ReplacementLevel::Coexist);
    }

    #[test]
    fn json_uses_camel_case() {
        let json = serde_json::to_value(ArcConfig::default()).expect("serialize");
        assert!(json.get("schemaVersion").is_some());
        assert_eq!(json["dock"]["edgeOffset"], 8);
        assert_eq!(json["taskbar"]["replacementLevel"], "coexist");
    }

    #[test]
    fn launch_target_is_tagged_by_kind() {
        let path = serde_json::to_value(LaunchTarget::Path {
            path: "C:/a.exe".into(),
        })
        .expect("serialize");
        assert_eq!(
            path,
            serde_json::json!({ "kind": "path", "path": "C:/a.exe" })
        );
        let aumid = serde_json::to_value(LaunchTarget::AppUserModelId { id: "X!App".into() })
            .expect("serialize");
        assert_eq!(
            aumid,
            serde_json::json!({ "kind": "appUserModelId", "id": "X!App" })
        );
    }

    #[test]
    fn config_without_pins_gets_default_pins() {
        let config: ArcConfig =
            serde_json::from_str(r#"{"schemaVersion":1,"dock":{"iconSize":30}}"#)
                .expect("deserialize");
        assert_eq!(config.dock.icon_size, 30);
        assert_eq!(config.dock.pinned, PinnedApp::defaults());
        assert!(config.dock.enabled);
    }

    #[test]
    fn explicitly_empty_pins_stay_empty() {
        let config: ArcConfig = serde_json::from_str(r#"{"schemaVersion":1,"dock":{"pinned":[]}}"#)
            .expect("deserialize");
        assert!(config.dock.pinned.is_empty());
    }
}
