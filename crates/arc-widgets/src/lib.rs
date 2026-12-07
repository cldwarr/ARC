//! ARC Widgets engine (ARCHITECTURE §8, ADR-0007, ADR-0011).
//!
//! - [`registry`]: widget types and manifest validation;
//! - [`permissions`]: the capability vocabulary and checks;
//! - [`manager`]: instances from the configuration, resolved and corrected;
//! - [`runtime`]: data providers on supervised threads (panic containment,
//!   restart with backoff, payload limits, pause while hidden);
//! - [`builtin`]: manifests of the widgets that ship with ARC.
//!
//! The engine knows nothing about Windows, Tauri or the Dock: providers are
//! plugged in by ARC (`arc-app`), presentations live in the frontend.

pub mod builtin;
pub mod manager;
pub mod permissions;
pub mod registry;
pub mod runtime;
