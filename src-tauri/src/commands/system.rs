//! Phase 5 commands: ARC Guard, monitors, autostart and system indicators.

use std::sync::Arc;

use arc_contracts::{
    ArcConfig, DockDisplays, DockMagnify, ErrorCode, GuardStatus, IpcError, ReplacementLevel,
    SystemStatus, SystemSurface,
};
use arc_platform_windows::input::{self, WindowsSurface};
use arc_platform_windows::startup;
use tauri::{AppHandle, State, WebviewWindow};

use super::{broadcast_config, internal, persistence_error, require_dock};
use crate::guard::{self, Guard};
use crate::state::AppState;
use crate::system::SystemService;
use crate::{dock, studio};

/// Name of ARC's value in the per-user Run key.
const AUTOSTART_NAME: &str = "ARC";

fn require_studio(window: &WebviewWindow) -> Result<(), IpcError> {
    if window.label() == studio::LABEL {
        Ok(())
    } else {
        Err(IpcError::new(
            ErrorCode::InvalidInput,
            "only ARC Studio can change this setting",
        ))
    }
}

#[tauri::command]
pub fn get_guard_status(state: State<'_, AppState>, guard: State<'_, Arc<Guard>>) -> GuardStatus {
    guard.status(state.config().taskbar.replacement_level)
}

/// Level 2 (hiding the Windows taskbar) relies on undocumented behaviour and
/// needs the user's explicit consent from ARC Studio (ADR-0005).
#[tauri::command]
pub fn set_replacement_level(
    level: ReplacementLevel,
    consent: bool,
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
    guard: State<'_, Arc<Guard>>,
) -> Result<GuardStatus, IpcError> {
    require_studio(&window)?;
    if level == ReplacementLevel::Hidden && !consent {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "hiding the Windows taskbar needs the user's consent",
        ));
    }
    let updated = state
        .update_config(|c| c.taskbar.replacement_level = level)
        .map_err(persistence_error)?;
    tracing::info!(?level, "taskbar replacement level changed");
    guard::sync(&app);
    broadcast_config(&app, &updated);
    Ok(guard.status(level))
}

#[tauri::command]
pub fn set_safe_mode(
    enabled: bool,
    app: AppHandle,
    state: State<'_, AppState>,
    guard: State<'_, Arc<Guard>>,
) -> GuardStatus {
    let configured = state.config().taskbar.replacement_level;
    guard.set_safe_mode(enabled, configured);
    guard::sync(&app);
    guard.status(configured)
}

#[tauri::command]
pub fn restore_windows_taskbar(
    app: AppHandle,
    state: State<'_, AppState>,
    guard: State<'_, Arc<Guard>>,
) -> GuardStatus {
    guard::restore_standard_taskbar(&app);
    guard.status(state.config().taskbar.replacement_level)
}

#[tauri::command]
pub fn set_dock_displays(
    displays: DockDisplays,
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ArcConfig, IpcError> {
    require_studio(&window)?;
    let updated = state
        .update_config(|c| c.dock.displays = displays)
        .map_err(persistence_error)?;
    tracing::info!(?displays, "ARC Dock monitors changed");
    dock::sync(&app);
    broadcast_config(&app, &updated);
    Ok(updated)
}

#[tauri::command]
pub fn set_dock_reserve_space(
    enabled: bool,
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ArcConfig, IpcError> {
    require_studio(&window)?;
    let updated = state
        .update_config(|c| c.dock.reserve_space = enabled)
        .map_err(persistence_error)?;
    tracing::info!(enabled, "ARC Dock space reservation changed");
    dock::sync(&app);
    broadcast_config(&app, &updated);
    Ok(updated)
}

#[tauri::command]
pub fn set_dock_magnify(
    magnify: DockMagnify,
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ArcConfig, IpcError> {
    require_studio(&window)?;
    let updated = state
        .update_config(|c| c.dock.magnify = magnify)
        .map_err(persistence_error)?;
    tracing::info!(?magnify, "ARC Dock magnification changed");
    broadcast_config(&app, &updated);
    Ok(updated)
}

/// The first-run guide was finished or skipped; `false` shows it again.
#[tauri::command]
pub fn set_onboarded(
    done: bool,
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ArcConfig, IpcError> {
    require_studio(&window)?;
    let updated = state
        .update_config(|c| c.onboarded = done)
        .map_err(persistence_error)?;
    tracing::info!(done, "ARC Studio guide state changed");
    broadcast_config(&app, &updated);
    Ok(updated)
}

#[tauri::command]
pub fn get_autostart() -> Result<bool, IpcError> {
    startup::autostart_command(AUTOSTART_NAME)
        .map(|command| command.is_some())
        .map_err(internal)
}

/// Starts ARC with Windows (per-user Run key) or stops doing so.
#[tauri::command]
pub fn set_autostart(enabled: bool, window: WebviewWindow) -> Result<bool, IpcError> {
    require_studio(&window)?;
    let command = if enabled {
        let exe = std::env::current_exe().map_err(internal)?;
        Some(format!("\"{}\"", exe.display()))
    } else {
        None
    };
    startup::set_autostart(AUTOSTART_NAME, command.as_deref()).map_err(|err| {
        tracing::error!(error = %err, "could not change autostart");
        internal(err)
    })?;
    tracing::info!(enabled, "autostart changed");
    Ok(enabled)
}

#[tauri::command]
pub fn get_system_status(system: State<'_, SystemService>) -> SystemStatus {
    system.status()
}

#[tauri::command]
pub fn system_set_volume(
    percent: u8,
    window: WebviewWindow,
    system: State<'_, SystemService>,
) -> Result<(), IpcError> {
    require_dock(&window)?;
    system.set_volume(percent);
    Ok(())
}

#[tauri::command]
pub fn system_set_muted(
    muted: bool,
    window: WebviewWindow,
    system: State<'_, SystemService>,
) -> Result<(), IpcError> {
    require_dock(&window)?;
    system.set_muted(muted);
    Ok(())
}

#[tauri::command]
pub fn open_system_surface(
    surface: SystemSurface,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<(), IpcError> {
    require_dock(&window)?;
    let target = match surface {
        SystemSurface::QuickSettings => WindowsSurface::QuickSettings,
        SystemSurface::Notifications => WindowsSurface::Notifications,
        SystemSurface::Tray => {
            // UI Automation needs COM and may wait on Explorer: shell worker.
            let queued = state.shell.submit(|| {
                match arc_platform_windows::tray_overflow::open_hidden_icons() {
                    Ok(true) => return,
                    Ok(false) => tracing::debug!("no hidden-icons button; using Win+B"),
                    Err(err) => tracing::warn!(error = %err, "hidden icons via UIA failed"),
                }
                if let Err(err) = input::open(WindowsSurface::NotificationArea) {
                    tracing::warn!(error = %err, "could not focus the notification area");
                }
            });
            return queued.map_err(internal);
        }
    };
    input::open(target).map_err(|err| {
        tracing::warn!(error = %err, ?surface, "could not open a Windows surface");
        internal(err)
    })
}
