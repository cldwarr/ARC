//! ARC Widgets commands. Docks read widgets and send widget commands
//! (checked against the widget's permissions). ARC Studio and ARC Dock both
//! arrange widgets: add, move, size, configure and remove them (the Dock
//! through drag and drop and the widget's own menu). Only ARC Studio turns
//! widget types on and off and drags widgets from its gallery.

use arc_contracts::{
    ArcConfig, ErrorCode, IpcError, WidgetCommand, WidgetDrag, WidgetDragPhase,
    WidgetInstanceConfig, WidgetSize, WidgetsSnapshot, events,
};
use arc_widgets::manager::{self, ManagerError};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

use super::{broadcast_config, persistence_error, require_dock};
use crate::state::AppState;
use crate::studio;
use crate::widgets::{self, WidgetsService};

fn require_studio(window: &WebviewWindow) -> Result<(), IpcError> {
    if window.label() == studio::LABEL {
        Ok(())
    } else {
        Err(IpcError::new(
            ErrorCode::InvalidInput,
            "only ARC Studio can change widgets",
        ))
    }
}

/// ARC Studio or an ARC Dock window.
fn require_studio_or_dock(window: &WebviewWindow) -> Result<(), IpcError> {
    if window.label() == studio::LABEL {
        Ok(())
    } else {
        require_dock(window)
    }
}

fn invalid(err: ManagerError) -> IpcError {
    IpcError::new(ErrorCode::InvalidInput, err.to_string())
}

/// Validates `edit` on a copy of the widget list, then persists and applies it.
fn edit_widgets(
    app: &AppHandle,
    state: &AppState,
    edit: impl FnOnce(&mut Vec<WidgetInstanceConfig>) -> Result<(), ManagerError>,
) -> Result<ArcConfig, IpcError> {
    let mut list = state.config().widgets.clone();
    edit(&mut list).map_err(invalid)?;
    let updated = state
        .update_config(|c| c.widgets = list)
        .map_err(persistence_error)?;
    widgets::sync(app);
    broadcast_config(app, &updated);
    Ok(updated)
}

#[tauri::command]
pub fn get_widgets(service: State<'_, WidgetsService>) -> WidgetsSnapshot {
    service.snapshot()
}

#[tauri::command]
pub fn widget_command(
    instance: String,
    command: WidgetCommand,
    window: WebviewWindow,
    service: State<'_, WidgetsService>,
) -> Result<(), IpcError> {
    // The Dock may act for any instance; a panel only for its own.
    match crate::panels::instance_for_label(window.label()) {
        Some(own) if own == instance => {}
        Some(_) => {
            return Err(IpcError::new(
                ErrorCode::InvalidInput,
                "a panel may act only for its own widget",
            ));
        }
        None => require_dock(&window)?,
    }
    service.command(&instance, command)
}

#[tauri::command]
pub fn set_widget_enabled(
    widget: String,
    enabled: bool,
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
    service: State<'_, WidgetsService>,
) -> Result<ArcConfig, IpcError> {
    require_studio(&window)?;
    let registry = service.registry().clone();
    let updated = edit_widgets(&app, &state, |list| {
        manager::set_enabled(list, &registry, &widget, enabled)
    })?;
    tracing::info!(widget, enabled, "widget shown or hidden");
    Ok(updated)
}

#[tauri::command]
pub fn set_widget_size(
    instance: String,
    size: WidgetSize,
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
    service: State<'_, WidgetsService>,
) -> Result<ArcConfig, IpcError> {
    require_studio_or_dock(&window)?;
    let registry = service.registry().clone();
    edit_widgets(&app, &state, |list| {
        manager::set_size(list, &registry, &instance, size)
    })
}

#[tauri::command]
pub fn set_widget_setting(
    instance: String,
    key: String,
    value: String,
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
    service: State<'_, WidgetsService>,
) -> Result<ArcConfig, IpcError> {
    require_studio_or_dock(&window)?;
    let registry = service.registry().clone();
    edit_widgets(&app, &state, |list| {
        manager::set_setting(list, &registry, &instance, &key, &value)
    })
}

/// Adds a widget at `index` (`None` = the end): dropped on ARC Dock.
#[tauri::command]
pub fn widget_add(
    widget: String,
    index: Option<usize>,
    size: Option<WidgetSize>,
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
    service: State<'_, WidgetsService>,
) -> Result<ArcConfig, IpcError> {
    require_studio_or_dock(&window)?;
    let registry = service.registry().clone();
    let updated = edit_widgets(&app, &state, |list| {
        manager::insert(list, &registry, &widget, index, size).map(|_| ())
    })?;
    tracing::info!(widget, ?index, "widget added");
    Ok(updated)
}

/// Moves a widget along the Dock.
#[tauri::command]
pub fn widget_move(
    instance: String,
    index: usize,
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ArcConfig, IpcError> {
    require_studio_or_dock(&window)?;
    edit_widgets(&app, &state, |list| {
        manager::move_to(list, &instance, index)
    })
}

/// «Убрать из Dock».
#[tauri::command]
pub fn widget_remove(
    instance: String,
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ArcConfig, IpcError> {
    require_studio_or_dock(&window)?;
    let updated = edit_widgets(&app, &state, |list| manager::remove(list, &instance))?;
    tracing::info!(instance, "widget removed");
    Ok(updated)
}

/// ARC Studio drags a widget from its gallery: every Dock hears where the
/// pointer is in its own window, and the one under it shows (and on drop
/// takes) the widget. The cursor is read here, so Studio's own coordinates
/// (another monitor, another DPI) never matter.
#[tauri::command]
pub fn widget_drag(
    widget: String,
    size: WidgetSize,
    phase: WidgetDragPhase,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<(), IpcError> {
    require_studio(&window)?;
    if widget.is_empty() || widget.len() > 128 {
        return Err(IpcError::new(ErrorCode::InvalidInput, "bad widget drag"));
    }
    let cursor = app.cursor_position().ok();
    for label in crate::dock::labels(&app) {
        let Some(dock) = app.get_webview_window(&label) else {
            continue;
        };
        // Far outside every window when the cursor is unknown: Docks clear.
        let (x, y) = match (cursor, dock.inner_position(), dock.scale_factor()) {
            (Some(c), Ok(origin), Ok(scale)) if scale > 0.0 => (
                (c.x - f64::from(origin.x)) / scale,
                (c.y - f64::from(origin.y)) / scale,
            ),
            _ => (-1e6, -1e6),
        };
        let drag = WidgetDrag {
            widget: widget.clone(),
            size,
            phase,
            x,
            y,
        };
        if let Err(err) = app.emit_to(label.as_str(), events::WIDGET_DRAG, drag) {
            tracing::debug!(error = %err, label, "widget drag not delivered to a Dock");
        }
    }
    Ok(())
}
