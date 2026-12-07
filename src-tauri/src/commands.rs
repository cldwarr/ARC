//! Tauri commands. Thin adapters: validate input, call core, map errors to
//! [`IpcError`]. Each command must also be listed in `build.rs` and granted in
//! a capability file.

use arc_contracts::{AppInfo, ArcConfig, ErrorCode, IpcError, LogLevel, ThemePreference, events};
use tauri::{AppHandle, Emitter, State};

use crate::state::AppState;
use crate::studio;

/// Longest frontend log message accepted; longer ones are truncated.
const MAX_FRONTEND_LOG_CHARS: usize = 2_000;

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
    let updated = {
        let mut config = state.config();
        if config.appearance.theme == theme {
            return Ok(config.clone());
        }
        let mut next = config.clone();
        next.appearance.theme = theme;
        state.store().save(&next).map_err(|err| {
            tracing::error!(error = %err, "failed to save configuration");
            IpcError::new(ErrorCode::Persistence, "Не удалось сохранить настройки")
        })?;
        *config = next.clone();
        next
    };

    tracing::info!(?theme, "theme changed");
    studio::apply_theme(&app, theme);
    if let Err(err) = app.emit(events::CONFIG_CHANGED, &updated) {
        tracing::warn!(error = %err, "failed to emit config change");
    }
    Ok(updated)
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
