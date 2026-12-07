//! Persisted user configuration (ADR-0004).
//!
//! Every struct uses `#[serde(default)]` so that a config written by an older
//! ARC build with fewer fields still loads. Structural changes that defaults
//! cannot express bump [`CONFIG_SCHEMA_VERSION`] and add a migration in
//! `arc-core::config::migrate`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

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
}

impl Default for ArcConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            appearance: AppearanceConfig::default(),
            dock: DockConfig::default(),
            taskbar: TaskbarConfig::default(),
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
    #[default]
    System,
    Light,
    Dark,
}

/// ARC Dock geometry, in device-independent pixels (design extension E7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct DockConfig {
    pub alignment: DockAlignment,
    /// Distance between the Dock and the bottom edge of the work area.
    pub edge_offset: u32,
    /// Application icon size inside a 44×44 hit target.
    pub icon_size: u32,
}

impl DockConfig {
    pub const EDGE_OFFSET_RANGE: std::ops::RangeInclusive<u32> = 0..=64;
    pub const ICON_SIZE_RANGE: std::ops::RangeInclusive<u32> = 24..=48;
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            alignment: DockAlignment::Center,
            edge_offset: 8,
            icon_size: 32,
        }
    }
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
}
