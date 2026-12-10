//! ARC platform layer for Windows.
//!
//! This is the only crate allowed to use `unsafe` and to call Windows APIs
//! (ADR-0002). Every `unsafe` block carries a `SAFETY:` comment. Higher layers
//! receive plain Rust values and never see raw handles, except the opaque
//! [`RawHwnd`] used to address windows created by Tauri.
#![allow(unsafe_code)]

#[cfg(windows)]
pub mod appbar;
#[cfg(windows)]
pub mod audio_mixer;
#[cfg(windows)]
pub mod display;
#[cfg(windows)]
pub mod input;
#[cfg(windows)]
pub mod known_folders;
#[cfg(windows)]
pub mod media;
#[cfg(windows)]
pub mod metrics;
#[cfg(windows)]
pub mod mouse_watch;
#[cfg(windows)]
pub mod native_taskbar;
#[cfg(windows)]
pub mod os_version;
#[cfg(windows)]
pub mod radios;
#[cfg(windows)]
pub mod shell;
#[cfg(windows)]
pub mod shell_events;
#[cfg(windows)]
pub mod startup;
#[cfg(windows)]
pub mod system_status;
#[cfg(windows)]
pub mod taskbar;
#[cfg(windows)]
pub mod thumbnail;
#[cfg(windows)]
pub mod tray_host;
#[cfg(windows)]
pub mod tray_overflow;
#[cfg(windows)]
pub mod wifi;
#[cfg(windows)]
pub mod window;
#[cfg(windows)]
pub mod worker;

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("{api} failed: {message}")]
    Win32 { api: &'static str, message: String },
}

impl PlatformError {
    pub(crate) fn win32(api: &'static str, err: impl std::fmt::Display) -> Self {
        Self::Win32 {
            api,
            message: err.to_string(),
        }
    }
}

/// A native window handle passed between crates as an integer, so callers
/// do not depend on a particular `windows` crate version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RawHwnd(pub isize);

/// A rectangle in physical pixels (left/top inclusive, right/bottom exclusive).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PxRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PxRect {
    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }
}
