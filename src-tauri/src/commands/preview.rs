//! Window previews (ADR-0012): the Dock asks to show or hide them; the
//! preview window reports its layout and acts on the windows it shows.

use arc_contracts::{ErrorCode, IpcError, PreviewLayout, PreviewRequest, WindowId};
use arc_platform_windows::taskbar as win;
use tauri::{AppHandle, WebviewWindow};

use super::require_dock;
use crate::preview;

fn require_preview(window: &WebviewWindow) -> Result<(), IpcError> {
    if window.label() == preview::LABEL {
        Ok(())
    } else {
        Err(IpcError::new(
            ErrorCode::InvalidInput,
            "only the ARC Dock preview can do this",
        ))
    }
}

fn require_shown(app: &AppHandle, id: WindowId) -> Result<(), IpcError> {
    if preview::shows(app, id) {
        Ok(())
    } else {
        Err(IpcError::new(
            ErrorCode::InvalidInput,
            "the window is not in the preview",
        ))
    }
}

#[tauri::command]
pub fn preview_show(
    request: PreviewRequest,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<(), IpcError> {
    require_dock(&window)?;
    preview::show(&app, window.label(), request);
    Ok(())
}

/// The pointer left the running apps; the preview hides after a grace time
/// unless the pointer reaches it. `now` hides it at once.
#[tauri::command]
pub fn preview_leave(now: bool, window: WebviewWindow, app: AppHandle) -> Result<(), IpcError> {
    require_dock(&window)?;
    if now {
        preview::hide(&app);
    } else {
        preview::leave_dock(&app);
    }
    Ok(())
}

#[tauri::command]
pub fn preview_layout(
    layout: PreviewLayout,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<(), IpcError> {
    require_preview(&window)?;
    preview::layout(&app, layout);
    Ok(())
}

#[tauri::command]
pub fn preview_hover(inside: bool, window: WebviewWindow, app: AppHandle) -> Result<(), IpcError> {
    require_preview(&window)?;
    preview::hover(&app, inside);
    Ok(())
}

/// Brings the window to the front, like clicking its thumbnail on the
/// Windows taskbar.
#[tauri::command]
pub fn preview_activate(
    id: WindowId,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<(), IpcError> {
    require_preview(&window)?;
    require_shown(&app, id)?;
    preview::hide(&app);
    win::activate(win::from_window_id(id)).map_err(super::window_action_error)
}

/// Asks the window to close (the app may still ask to save).
#[tauri::command]
pub fn preview_close(id: WindowId, window: WebviewWindow, app: AppHandle) -> Result<(), IpcError> {
    require_preview(&window)?;
    require_shown(&app, id)?;
    preview::hide(&app);
    win::close(win::from_window_id(id)).map_err(super::window_action_error)
}
