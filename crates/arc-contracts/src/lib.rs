//! ARC contracts.
//!
//! Plain data types exchanged between ARC Core and the frontend. This crate is the
//! single source of truth: TypeScript definitions are generated from it with
//! `ts-rs` into `shared/contracts/generated/` (run `cargo test -p arc-contracts`).
//!
//! Rules (ADR-0003):
//! - no logic beyond trivial constructors and defaults;
//! - no Windows, Tauri or UI dependencies;
//! - every type crossing the IPC boundary derives `TS` and is exported.

mod app;
mod config;
mod dock;
mod error;
mod preview;
mod system;
mod taskbar;
mod widget;

pub use app::{AppInfo, LogLevel, OsFamily, OsInfo, RuntimePaths};
pub use config::{
    AppearanceConfig, ArcConfig, CONFIG_SCHEMA_VERSION, DockAlignment, DockConfig, DockDisplays,
    LaunchTarget, PinnedApp, ReplacementLevel, TaskbarConfig, ThemePreference,
};
pub use dock::{DockLayout, DockOverlay, DockPinnedItem, DockState, RectDip};
pub use error::{ErrorCode, IpcError};
pub use preview::{PreviewContent, PreviewLayout, PreviewRequest, PreviewSlot, PreviewWindow};
pub use system::{
    BatteryStatus, GuardStatus, NetworkConnectivity, NetworkKind, NetworkStatus, SystemStatus,
    SystemSurface, VolumeStatus,
};
pub use taskbar::{TaskbarDelta, TaskbarItem, TaskbarSnapshot, TaskbarWindow, WindowId};
pub use widget::{
    MediaPlayback, MediaSession, MediaState, ProviderHealth, SystemMetrics, WIDGET_SDK_VERSION,
    WhenHidden, WidgetCommand, WidgetData, WidgetInstance, WidgetInstanceConfig, WidgetManifest,
    WidgetPayload, WidgetPresentation, WidgetProviderId, WidgetSettingKind, WidgetSettingOption,
    WidgetSettingSpec, WidgetSize, WidgetUpdate, WidgetsSnapshot,
};

/// Names of backend → frontend events. Kept here so both sides agree on them.
pub mod events {
    /// Emitted after the configuration changed; payload: [`crate::ArcConfig`].
    pub const CONFIG_CHANGED: &str = "arc://config/changed";
    /// Emitted to ARC Dock when the taskbar changed; payload: [`crate::TaskbarDelta`].
    pub const TASKBAR_DELTA: &str = "arc://taskbar/delta";
    /// Emitted when ARC Guard's state changed; payload: [`crate::GuardStatus`].
    pub const GUARD_STATUS: &str = "arc://guard/status";
    /// Emitted to ARC Dock when volume, network or battery changed;
    /// payload: [`crate::SystemStatus`].
    pub const SYSTEM_STATUS: &str = "arc://system/status";
    /// Emitted to one ARC Dock window when Windows shows (`true`) or hides
    /// (`false`, full-screen app) it, so the Dock can animate in.
    pub const DOCK_VISIBILITY: &str = "arc://dock/visibility";
    /// Emitted to ARC Dock when a widget data provider published data or
    /// changed health; payload: [`crate::WidgetData`].
    pub const WIDGET_DATA: &str = "arc://widgets/data";
    /// Emitted when the set of widget instances changed; payload:
    /// `Vec<`[`crate::WidgetInstance`]`>`.
    pub const WIDGET_INSTANCES: &str = "arc://widgets/instances";
    /// Emitted to the preview window with what to show; payload:
    /// [`crate::PreviewContent`].
    pub const PREVIEW_CONTENT: &str = "arc://preview/content";
    /// Emitted to the preview window before ARC Core hides it.
    pub const PREVIEW_HIDDEN: &str = "arc://preview/hidden";
}
