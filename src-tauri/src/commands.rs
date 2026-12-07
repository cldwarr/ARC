//! Tauri commands. Thin adapters: validate input, call core, map errors to
//! [`IpcError`]. Each command must also be listed in `build.rs` and granted in
//! a capability file.

use std::time::Duration;

use arc_contracts::{
    AppInfo, ArcConfig, DockLayout, DockState, ErrorCode, IpcError, LogLevel, ThemePreference,
    events,
};
use arc_platform_windows::{input, shell};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

use crate::state::AppState;
use crate::{dock, studio};

/// Longest frontend log message accepted; longer ones are truncated.
const MAX_FRONTEND_LOG_CHARS: usize = 2_000;
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(15);

fn persistence_error(err: impl std::fmt::Display) -> IpcError {
    tracing::error!(error = %err, "failed to save configuration");
    IpcError::new(ErrorCode::Persistence, "Не удалось сохранить настройки")
}

fn internal(err: impl std::fmt::Display) -> IpcError {
    IpcError::new(ErrorCode::Internal, err.to_string())
}

fn broadcast_config(app: &AppHandle, config: &ArcConfig) {
    if let Err(err) = app.emit(events::CONFIG_CHANGED, config) {
        tracing::warn!(error = %err, "failed to emit config change");
    }
}

#[tauri::command]
pub fn get_app_info(state: State<'_, AppState>) -> AppInfo {
    state.info.clone()
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> ArcConfig {
    state.config().clone()
}

#[tauri::command]
pub fn set_theme(
    theme: ThemePreference,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ArcConfig, IpcError> {
    let before = state.config().appearance.theme;
    let updated = state
        .update_config(|c| c.appearance.theme = theme)
        .map_err(persistence_error)?;
    if before != theme {
        tracing::info!(?theme, "theme changed");
        studio::apply_theme(&app, theme);
        dock::apply_theme(&app, theme);
        broadcast_config(&app, &updated);
    }
    Ok(updated)
}

#[tauri::command]
pub fn set_dock_enabled(
    enabled: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ArcConfig, IpcError> {
    let updated = state
        .update_config(|c| c.dock.enabled = enabled)
        .map_err(persistence_error)?;
    tracing::info!(enabled, "ARC Dock visibility changed");
    dock::sync(&app);
    broadcast_config(&app, &updated);
    Ok(updated)
}

/// Resolving names touches the shell, so it runs off the main thread.
#[tauri::command]
pub async fn get_dock_state(app: AppHandle) -> Result<DockState, IpcError> {
    tauri::async_runtime::spawn_blocking(move || dock::resolve_state(&app.state::<AppState>()))
        .await
        .map_err(internal)
}

#[tauri::command]
pub fn dock_set_layout(
    layout: DockLayout,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<(), IpcError> {
    if window.label() != dock::LABEL {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "only ARC Dock can set its layout",
        ));
    }
    arc_core::layout::validate_layout(&layout)
        .map_err(|e| IpcError::new(ErrorCode::InvalidInput, e.to_string()))?;
    dock::apply_layout(&app, layout).map_err(|e| {
        tracing::error!(error = %e, "failed to apply ARC Dock layout");
        internal(e)
    })
}

#[tauri::command]
pub async fn launch_pinned(id: String, app: AppHandle) -> Result<(), IpcError> {
    let target = {
        let state = app.state::<AppState>();
        let config = state.config();
        config
            .dock
            .pinned
            .iter()
            .find(|p| p.id == id)
            .map(|p| dock::shell_target(&p.target))
    };
    let Some(target) = target else {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            format!("unknown pin {id:?}"),
        ));
    };

    tracing::info!(id, ?target, "launching pinned app");
    let worker = std::sync::Arc::clone(&app.state::<AppState>().shell);
    let result = tauri::async_runtime::spawn_blocking(move || {
        worker.call(LAUNCH_TIMEOUT, move || shell::launch(&target))
    })
    .await
    .map_err(internal)?;

    match result {
        Ok(Ok(())) => Ok(()),
        Ok(Err(err)) => {
            tracing::warn!(id, error = %err, "launch failed");
            Err(IpcError::new(
                ErrorCode::Internal,
                "Не удалось запустить приложение",
            ))
        }
        Err(err) => {
            tracing::warn!(id, error = %err, "launch did not complete");
            Err(internal(err))
        }
    }
}

#[tauri::command]
pub fn open_start_menu() -> Result<(), IpcError> {
    input::open_start_menu().map_err(|err| {
        tracing::warn!(error = %err, "could not open the Start menu");
        internal(err)
    })
}

#[tauri::command]
pub fn log_from_frontend(level: LogLevel, message: String, window: tauri::Window) {
    let message: String = message.chars().take(MAX_FRONTEND_LOG_CHARS).collect();
    let source = window.label();
    match level {
        LogLevel::Debug => tracing::debug!(target: "arc_frontend", source, "{message}"),
        LogLevel::Info => tracing::info!(target: "arc_frontend", source, "{message}"),
        LogLevel::Warn => tracing::warn!(target: "arc_frontend", source, "{message}"),
        LogLevel::Error => tracing::error!(target: "arc_frontend", source, "{message}"),
    }
}
