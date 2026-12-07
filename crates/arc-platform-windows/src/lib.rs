//! ARC platform layer for Windows.
//!
//! This is the only crate allowed to use `unsafe` and to call Windows APIs
//! (ADR-0002). Every `unsafe` block carries a `SAFETY:` comment. Higher layers
//! receive plain Rust values and never see raw handles.
#![allow(unsafe_code)]

#[cfg(windows)]
pub mod known_folders;
#[cfg(windows)]
pub mod os_version;

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("{api} failed: {message}")]
    Win32 { api: &'static str, message: String },
}
