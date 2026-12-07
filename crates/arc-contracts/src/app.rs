use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Static information about the running ARC instance, shown in diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub os: OsInfo,
    /// True when ARC was started with `--safe-mode`: no taskbar changes are applied.
    pub safe_mode: bool,
    pub paths: RuntimePaths,
}

/// Windows version as detected at runtime from the build number (ADR-0010).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OsInfo {
    pub family: OsFamily,
    pub major: u32,
    pub minor: u32,
    pub build: u32,
    /// True when the build meets ARC's minimum for its family.
    pub supported: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum OsFamily {
    Windows10,
    Windows11,
    Unknown,
}

/// Locations ARC reads and writes. Shown to the user for transparency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RuntimePaths {
    pub config_file: String,
    pub log_dir: String,
}

/// Severity of a log line forwarded from the frontend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}
