//! ARC Panels (ADR-0013): the Dock opens and closes them; a panel window
//! reports its size and pin state and asks to close.

use arc_contracts::{ErrorCode, IpcError, PanelRequest, PanelSize};
use tauri::{AppHandle, WebviewWindow};

use super::require_dock;
use crate::panels;

fn require_panel(window: &WebviewWindow) -> Result<(), IpcError> {
    if panels::is_panel_label(window.label()) {
        Ok(())
    } else {
        Err(IpcError::new(
            ErrorCode::InvalidInput,
            "only an ARC Panel window can do this",
        ))
    }
}

/// Opens the widget's panel, or closes it if it is open.
///
/// Async on purpose: a synchronous command runs on the main thread, and
/// building a WebView there deadlocks on Windows (wry#583). The panel window
/// is created here, on a worker; opening and closing run on the main thread.
#[tauri::command]
pub async fn panel_toggle(
    request: PanelRequest,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<(), IpcError> {
    require_dock(&window)?;
    panels::ensure_window(&app, &request.instance).map_err(|err| {
        tracing::warn!(error = %err, "panel window was not created");
        IpcError::new(ErrorCode::Internal, "Панель не открылась")
    })?;
    let dock_label = window.label().to_owned();
    let handle = app.clone();
    handle
        .run_on_main_thread(move || {
            if let Err(err) = panels::toggle(&app, &dock_label, request) {
                tracing::warn!(error = %err, "panel did not open");
            }
        })
        .map_err(|err| {
            tracing::warn!(error = %err, "panel toggle not dispatched");
            IpcError::new(ErrorCode::Internal, "Панель не открылась")
        })
}

/// A click on the Dock outside the parts that open panels: unpinned panels close.
#[tauri::command]
pub fn panels_dismiss(window: WebviewWindow, app: AppHandle) -> Result<(), IpcError> {
    require_dock(&window)?;
    panels::close_unpinned(&app);
    Ok(())
}

#[tauri::command]
pub fn panel_set_size(
    size: PanelSize,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<(), IpcError> {
    require_panel(&window)?;
    let finite = [size.width, size.height, size.radius]
        .iter()
        .all(|v| v.is_finite() && *v >= 0.0 && *v <= 10_000.0);
    if !finite {
        return Err(IpcError::new(ErrorCode::InvalidInput, "bad panel size"));
    }
    panels::set_size(&app, window.label(), size);
    Ok(())
}

#[tauri::command]
pub fn panel_set_pinned(
    pinned: bool,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<(), IpcError> {
    require_panel(&window)?;
    panels::set_pinned(&app, window.label(), pinned);
    Ok(())
}

/// Esc or the close button.
#[tauri::command]
pub fn panel_close(window: WebviewWindow, app: AppHandle) -> Result<(), IpcError> {
    require_panel(&window)?;
    panels::close_from_page(&app, window.label());
    Ok(())
}

/// The closing animation ended; the window can hide.
#[tauri::command]
pub fn panel_hidden(window: WebviewWindow, app: AppHandle) -> Result<(), IpcError> {
    require_panel(&window)?;
    panels::hidden(&app, window.label());
    Ok(())
}
