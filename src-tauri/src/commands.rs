//! Tauri commands. Thin adapters: validate input, call core, map errors to
//! [`IpcError`]. Each command must also be listed in `build.rs` and granted in
//! a capability file.

use std::time::Duration;

use arc_contracts::{
    AppInfo, ArcConfig, DockConfig, DockLayout, DockState, ErrorCode, IpcError, LaunchTarget,
    LogLevel, PinnedApp, TaskbarItem, TaskbarSnapshot, ThemePreference, events,
};
use arc_core::taskbar::{ClickAction, click_action};
use arc_platform_windows::shell::ShellTarget;
use arc_platform_windows::taskbar as win;
use arc_platform_windows::{input, shell};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

use crate::state::AppState;
use crate::taskbar::TaskbarService;
use crate::{dock, studio};

pub mod panels;
pub mod preview;
pub mod quick;
pub mod system;
pub mod tray;
pub mod widgets;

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
    if !dock::is_dock_label(window.label()) {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "only ARC Dock can set its layout",
        ));
    }
    arc_core::layout::validate_layout(&layout)
        .map_err(|e| IpcError::new(ErrorCode::InvalidInput, e.to_string()))?;
    dock::apply_layout(&app, window.label(), layout).map_err(|e| {
        tracing::error!(error = %e, "failed to apply ARC Dock layout");
        internal(e)
    })
}

#[tauri::command]
pub async fn launch_pinned(id: String, app: AppHandle) -> Result<(), IpcError> {
    let target = pin_target(&app, &id)
        .ok_or_else(|| IpcError::new(ErrorCode::InvalidInput, format!("unknown pin {id:?}")))?;
    launch_target(&app, target).await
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

// ---- taskbar (Phase 4) ---------------------------------------------------

pub(crate) fn require_dock(window: &WebviewWindow) -> Result<(), IpcError> {
    if dock::is_dock_label(window.label()) {
        Ok(())
    } else {
        Err(IpcError::new(
            ErrorCode::InvalidInput,
            "only ARC Dock can control the taskbar",
        ))
    }
}

fn unknown_item(key: &str) -> IpcError {
    IpcError::new(
        ErrorCode::InvalidInput,
        format!("unknown taskbar item {key:?}"),
    )
}

fn find_item(taskbar: &TaskbarService, key: &str) -> Result<TaskbarItem, IpcError> {
    taskbar
        .snapshot()
        .items
        .into_iter()
        .find(|i| i.key == key)
        .ok_or_else(|| unknown_item(key))
}

/// Starts `target` on the shell worker.
async fn launch_target(app: &AppHandle, target: ShellTarget) -> Result<(), IpcError> {
    tracing::info!(?target, "launching");
    let worker = std::sync::Arc::clone(&app.state::<AppState>().shell);
    let result = tauri::async_runtime::spawn_blocking(move || {
        worker.call(LAUNCH_TIMEOUT, move || shell::launch(&target))
    })
    .await
    .map_err(internal)?;
    match result {
        Ok(Ok(())) => Ok(()),
        Ok(Err(err)) => {
            tracing::warn!(error = %err, "launch failed");
            Err(IpcError::new(
                ErrorCode::Internal,
                "Не удалось запустить приложение",
            ))
        }
        Err(err) => {
            tracing::warn!(error = %err, "launch did not complete");
            Err(internal(err))
        }
    }
}

fn pin_target(app: &AppHandle, pin_id: &str) -> Option<ShellTarget> {
    app.state::<AppState>()
        .config()
        .dock
        .pinned
        .iter()
        .find(|p| p.id == pin_id)
        .map(|p| dock::shell_target(&p.target))
}

pub(crate) fn window_action_error(err: impl std::fmt::Display) -> IpcError {
    tracing::warn!(error = %err, "window action failed");
    IpcError::new(ErrorCode::Internal, "Окно не ответило")
}

/// Saves a pin change, then tells every window and the taskbar.
fn commit_pins(
    app: &AppHandle,
    change: impl FnOnce(&mut Vec<PinnedApp>),
) -> Result<ArcConfig, IpcError> {
    let updated = app
        .state::<AppState>()
        .update_config(|c| change(&mut c.dock.pinned))
        .map_err(persistence_error)?;
    app.state::<TaskbarService>().refresh();
    broadcast_config(app, &updated);
    Ok(updated)
}

#[tauri::command]
pub fn get_taskbar_snapshot(taskbar: State<'_, TaskbarService>) -> TaskbarSnapshot {
    taskbar.snapshot()
}

/// Left click on a Dock item: launch, activate, cycle or minimize
/// (`arc_core::taskbar::click_action`).
#[tauri::command]
pub async fn taskbar_click(
    key: String,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<(), IpcError> {
    require_dock(&window)?;
    let taskbar = app.state::<TaskbarService>();
    let snapshot = taskbar.snapshot();
    let item = snapshot
        .items
        .iter()
        .find(|i| i.key == key)
        .ok_or_else(|| unknown_item(&key))?;
    let action = click_action(item, snapshot.foreground, |id| taskbar.recency(id));
    tracing::debug!(key, ?action, "taskbar click");
    match action {
        ClickAction::Launch => {
            let pin = item.pin_id.as_deref().ok_or_else(|| unknown_item(&key))?;
            let target = pin_target(&app, pin).ok_or_else(|| unknown_item(&key))?;
            launch_target(&app, target).await
        }
        ClickAction::Activate(id) => {
            win::activate(win::from_window_id(id)).map_err(window_action_error)
        }
        ClickAction::Minimize(id) => {
            win::minimize(win::from_window_id(id)).map_err(window_action_error)
        }
        ClickAction::Nothing => Ok(()),
    }
}

/// "New window": starts another instance of the item's app.
#[tauri::command]
pub async fn taskbar_launch(
    key: String,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<(), IpcError> {
    require_dock(&window)?;
    let item = find_item(&app.state::<TaskbarService>(), &key)?;
    let target = match &item.pin_id {
        Some(pin) => pin_target(&app, pin),
        None => app.state::<TaskbarService>().launch_target(&key),
    }
    .ok_or_else(|| unknown_item(&key))?;
    launch_target(&app, target).await
}

/// Asks every window of the item to close (the apps may still ask to save).
#[tauri::command]
pub fn taskbar_close(
    key: String,
    app: AppHandle,
    window: WebviewWindow,
    taskbar: State<'_, TaskbarService>,
) -> Result<(), IpcError> {
    require_dock(&window)?;
    let item = find_item(&taskbar, &key)?;
    tracing::info!(key, windows = item.windows.len(), "closing windows");
    // Called from the Dock menu: hand the focus back before anything closes,
    // so Windows passes activation on from the closed window as usual
    // instead of leaving it on the Dock.
    dock::release_focus(&app, true);
    for w in &item.windows {
        win::close(win::from_window_id(w.id)).map_err(window_action_error)?;
    }
    Ok(())
}

/// "End task": terminates the processes behind the item's windows, like the
/// Windows taskbar's End task. Unsaved work is lost. The platform layer
/// refuses ARC, Explorer, shell and system processes.
#[tauri::command]
pub fn taskbar_end_task(
    key: String,
    app: AppHandle,
    window: WebviewWindow,
    taskbar: State<'_, TaskbarService>,
) -> Result<(), IpcError> {
    require_dock(&window)?;
    let item = find_item(&taskbar, &key)?;
    let mut pids: Vec<u32> = item
        .windows
        .iter()
        .filter_map(|w| win::app_process_id(win::from_window_id(w.id)))
        .collect();
    pids.sort_unstable();
    pids.dedup();
    if pids.is_empty() {
        return Err(unknown_item(&key));
    }
    tracing::info!(key, ?pids, "end task");
    dock::release_focus(&app, true);
    let mut failed = None;
    for pid in pids {
        if let Err(err) = win::end_task(pid) {
            tracing::warn!(pid, error = %err, "end task failed");
            failed = Some(err);
        }
    }
    match failed {
        None => Ok(()),
        Some(_) => Err(IpcError::new(
            ErrorCode::Internal,
            "Не удалось завершить задачу",
        )),
    }
}

/// A pin id derived from the app name: ASCII letters/digits and dashes,
/// unique within the Dock.
fn new_pin_id(name: &str, existing: &[PinnedApp]) -> String {
    let mut base = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            base.push(c);
        } else if !base.ends_with('-') && !base.is_empty() {
            base.push('-');
        }
        if base.len() >= 32 {
            break;
        }
    }
    let base = base.trim_matches('-').to_owned();
    let base = if base.is_empty() {
        "app".to_owned()
    } else {
        base
    };
    let taken = |id: &str| existing.iter().any(|p| p.id == id);
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !taken(id))
        .unwrap_or(base)
}

/// Pins a running app to ARC Dock (appended after the existing pins).
#[tauri::command]
pub fn taskbar_pin(
    key: String,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<ArcConfig, IpcError> {
    require_dock(&window)?;
    let taskbar = app.state::<TaskbarService>();
    let item = find_item(&taskbar, &key)?;
    if item.pin_id.is_some() {
        return Ok(app.state::<AppState>().config().clone());
    }
    let target = match taskbar
        .launch_target(&key)
        .ok_or_else(|| unknown_item(&key))?
    {
        ShellTarget::AppUserModelId(id) => LaunchTarget::AppUserModelId { id },
        ShellTarget::Path(path) => LaunchTarget::Path { path },
    };
    commit_pins(&app, |pins| {
        if pins.len() >= DockConfig::MAX_PINNED || pins.iter().any(|p| p.target == target) {
            return;
        }
        let id = new_pin_id(&item.name, pins);
        tracing::info!(id, ?target, "pinning app");
        pins.push(PinnedApp {
            id,
            name: None,
            target,
        });
    })
}

/// What a file dropped on ARC Dock pins, or why it cannot be pinned.
fn pin_target_for_file(path: &std::path::Path) -> Result<(LaunchTarget, Option<String>), IpcError> {
    let refuse = || {
        IpcError::new(
            ErrorCode::InvalidInput,
            "Закрепить можно программу (.exe) или ярлык",
        )
    };
    if !path.is_absolute() || !path.is_file() {
        return Err(refuse());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .ok_or_else(refuse)?;
    let stem = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned);
    let as_path = |p: &std::path::Path| LaunchTarget::Path {
        path: p.to_string_lossy().into_owned(),
    };
    match ext.as_str() {
        "exe" => Ok((as_path(path), None)),
        // A plain shortcut to a program pins the program, so it matches the
        // app's running windows; one with arguments or without a file
        // (Store apps) pins the shortcut itself. Its name is the shortcut's.
        "lnk" => {
            let target = arc_platform_windows::startup::read_shortcut(path).ok();
            let program = target.filter(|t| {
                t.arguments.trim().is_empty() && t.path.to_ascii_lowercase().ends_with(".exe")
            });
            match program {
                Some(t) => Ok((
                    LaunchTarget::Path {
                        path: t.path.clone(),
                    },
                    stem,
                )),
                None => Ok((as_path(path), stem)),
            }
        }
        "url" | "appref-ms" => Ok((as_path(path), stem)),
        _ => Err(refuse()),
    }
}

/// ARC Dock opens ARC Studio, on `page` if given (a widget's menu sends
/// "widgets"). Async: a WebView must not be built on the main thread while
/// the event loop runs (wry#583).
#[tauri::command]
pub async fn open_studio(
    page: Option<String>,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<(), IpcError> {
    require_dock(&window)?;
    studio::show(&app);
    if let Some(page) = page.filter(|p| studio::PAGES.contains(&p.as_str())) {
        // A Studio that is already open switches; a new one reads the page
        // the Dock left in local storage.
        if let Err(err) = app.emit_to(studio::LABEL, events::STUDIO_NAVIGATE, page) {
            tracing::debug!(error = %err, "studio navigate not delivered");
        }
    }
    Ok(())
}

/// Pins programs or shortcuts dropped on ARC Dock, at `index` among the
/// pins (`None` = after them). Already pinned ones are skipped.
#[tauri::command]
pub async fn dock_pin_paths(
    paths: Vec<String>,
    index: Option<usize>,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<ArcConfig, IpcError> {
    require_dock(&window)?;
    if paths.is_empty() || paths.len() > DockConfig::MAX_PINNED {
        return Err(IpcError::new(ErrorCode::InvalidInput, "nothing to pin"));
    }
    // Reading shortcuts uses COM and the disk: off the main thread.
    let resolved = tauri::async_runtime::spawn_blocking(move || {
        paths
            .iter()
            .map(|p| pin_target_for_file(std::path::Path::new(p)))
            .collect::<Vec<_>>()
    })
    .await
    .map_err(internal)?;
    let mut targets = Vec::new();
    let mut first_error = None;
    for item in resolved {
        match item {
            Ok(t) => targets.push(t),
            Err(e) => first_error = first_error.or(Some(e)),
        }
    }
    if targets.is_empty() {
        return Err(
            first_error.unwrap_or_else(|| IpcError::new(ErrorCode::InvalidInput, "nothing to pin"))
        );
    }
    commit_pins(&app, |pins| {
        let mut at = index.unwrap_or(pins.len()).min(pins.len());
        for (target, name) in targets {
            if pins.len() >= DockConfig::MAX_PINNED || pins.iter().any(|p| p.target == target) {
                continue;
            }
            let label = name.clone().unwrap_or_else(|| match &target {
                LaunchTarget::Path { path } => std::path::Path::new(path)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                LaunchTarget::AppUserModelId { id } => id.clone(),
            });
            let id = new_pin_id(&label, pins);
            tracing::info!(id, ?target, "pinning a dropped file");
            pins.insert(at, PinnedApp { id, name, target });
            at += 1;
        }
    })
}

#[tauri::command]
pub fn dock_unpin(id: String, app: AppHandle) -> Result<ArcConfig, IpcError> {
    tracing::info!(id, "unpinning app");
    commit_pins(&app, |pins| pins.retain(|p| p.id != id))
}

/// Reorders pins; `ids` must list every current pin exactly once.
#[tauri::command]
pub fn dock_reorder_pins(ids: Vec<String>, app: AppHandle) -> Result<ArcConfig, IpcError> {
    {
        let state = app.state::<AppState>();
        let config = state.config();
        let current = &config.dock.pinned;
        let mut sorted_new = ids.clone();
        sorted_new.sort();
        let mut sorted_old: Vec<String> = current.iter().map(|p| p.id.clone()).collect();
        sorted_old.sort();
        if sorted_new != sorted_old {
            return Err(IpcError::new(
                ErrorCode::InvalidInput,
                "the new order must contain every pin exactly once",
            ));
        }
    }
    commit_pins(&app, |pins| {
        pins.sort_by_key(|p| ids.iter().position(|id| *id == p.id).unwrap_or(usize::MAX));
    })
}

/// While a Dock menu is open the Dock takes keyboard focus; afterwards the
/// previous window may get it back.
#[tauri::command]
pub fn dock_menu_focus(
    open: bool,
    restore: bool,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<(), IpcError> {
    require_dock(&window)?;
    if open {
        dock::take_focus(&app, window.label()).map_err(|e| {
            tracing::warn!(error = %e, "ARC Dock could not take focus for its menu");
            internal(e)
        })
    } else {
        dock::release_focus(&app, restore);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(id: &str) -> PinnedApp {
        PinnedApp {
            id: id.into(),
            name: None,
            target: LaunchTarget::Path { path: "x".into() },
        }
    }

    #[test]
    fn pin_ids_are_slugs_and_unique() {
        assert_eq!(new_pin_id("Google Chrome", &[]), "google-chrome");
        assert_eq!(new_pin_id("Яндекс Музыка", &[]), "app");
        assert_eq!(
            new_pin_id("Telegram Desktop", &[pin("telegram-desktop")]),
            "telegram-desktop-2"
        );
        assert_eq!(new_pin_id("  --Notepad++-- ", &[]), "notepad");
        assert!(arc_core::config::is_valid_pin_id(&new_pin_id(
            "A/B\\C:D",
            &[]
        )));
    }
}
