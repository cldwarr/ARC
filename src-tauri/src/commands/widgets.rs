//! Phase 6 commands: ARC Widgets. Docks read widgets and send widget
//! commands (checked against the widget's permissions); ARC Studio shows,
//! hides, sizes and configures widgets.

use arc_contracts::{
    ArcConfig, ErrorCode, IpcError, WidgetCommand, WidgetInstanceConfig, WidgetSize,
    WidgetsSnapshot,
};
use arc_widgets::manager::{self, ManagerError};
use tauri::{AppHandle, State, WebviewWindow};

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
    require_dock(&window)?;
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
    require_studio(&window)?;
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
    require_studio(&window)?;
    let registry = service.registry().clone();
    edit_widgets(&app, &state, |list| {
        manager::set_setting(list, &registry, &instance, &key, &value)
    })
}
