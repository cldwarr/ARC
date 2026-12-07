//! ARC Core.
//!
//! Platform-independent logic. This crate must not depend on Windows APIs,
//! Tauri or any UI code (ADR-0002), so everything here is unit-testable on
//! any operating system.

pub mod config;
pub mod guard;
pub mod layout;
pub mod os;
pub mod taskbar;
