//! ARC Tray, variant B commands (ADR-0017).

use arc_contracts::{
    ArcConfig, ErrorCode, IpcError, TRAY_OVERFLOW, TrayClickKind, TrayConfig, TrayState,
};
use arc_platform_windows::tray_host::TrayClick;
use tauri::{AppHandle, State, WebviewWindow};

use super::{broadcast_config, persistence_error};
use crate::state::AppState;
use crate::tray_icons::{self, TrayIconsService};
use crate::{dock, panels, studio};

fn denied(what: &str) -> IpcError {
    IpcError::new(ErrorCode::InvalidInput, format!("only {what} can do this"))
}

fn is_overflow(window: &WebviewWindow) -> bool {
    panels::instance_for_label(window.label()) == Some(TRAY_OVERFLOW)
}

/// Dock, the overflow panel and Studio read the icons.
#[tauri::command]
pub fn tray_state(
    window: WebviewWindow,
    state: State<'_, AppState>,
    tray: State<'_, TrayIconsService>,
) -> Result<TrayState, IpcError> {
    let label = window.label();
    if !(dock::is_dock_label(label) || is_overflow(&window) || label == studio::LABEL) {
        return Err(denied("ARC Dock, ARC Tray or ARC Studio"));
    }
    Ok(tray.state(&state.config().tray))
}

/// Passes a click in ARC on to the icon's app, as Explorer would.
#[tauri::command]
pub fn tray_click(
    id: String,
    kind: TrayClickKind,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<(), IpcError> {
    if !(dock::is_dock_label(window.label()) || is_overflow(&window)) {
        return Err(denied("ARC Dock or ARC Tray"));
    }
    let kind = match kind {
        TrayClickKind::Left => TrayClick::Left,
        TrayClickKind::Right => TrayClick::Right,
        TrayClickKind::Double => TrayClick::Double,
        TrayClickKind::Middle => TrayClick::Middle,
        TrayClickKind::Hover => TrayClick::Hover,
        TrayClickKind::Key => TrayClick::Key,
    };
    if tray_icons::click(&app, &id, kind) {
        Ok(())
    } else {
        Err(IpcError::new(
            ErrorCode::InvalidInput,
            "the tray icon is gone",
        ))
    }
}

/// Studio: switch ARC Tray (variant B) on or off, and choose icons for the Dock.
#[tauri::command]
pub fn set_tray_config(
    tray: TrayConfig,
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ArcConfig, IpcError> {
    if window.label() != studio::LABEL {
        return Err(denied("ARC Studio"));
    }
    let updated = state
        .update_config(|c| c.tray = tray)
        .map_err(persistence_error)?;
    tracing::info!(
        host = updated.tray.host,
        pinned = updated.tray.pinned.len(),
        "ARC Tray settings changed"
    );
    broadcast_config(&app, &updated);
    tray_icons::sync(&app);
    Ok(updated)
}
