//! ARC's own notification-area icon: the always-available way to reach ARC
//! Studio, ARC Guard (Safe Mode, the standard taskbar), the logs and Exit,
//! even when no ARC window is open.

use std::sync::Arc;

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::guard::{self, Guard};
use crate::state::AppState;
use crate::studio;

const OPEN_STUDIO: &str = "open-studio";
const RESTORE_TASKBAR: &str = "restore-taskbar";
const SAFE_MODE: &str = "safe-mode";
const OPEN_LOGS: &str = "open-logs";
const QUIT: &str = "quit";

/// Menu items whose state follows ARC Guard.
pub struct TrayItems {
    safe_mode: CheckMenuItem<Wry>,
}

impl TrayItems {
    pub fn set_safe_mode(&self, on: bool) {
        if let Err(err) = self.safe_mode.set_checked(on) {
            tracing::debug!(error = %err, "tray menu not updated");
        }
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let safe_mode_on = app.state::<Arc<Guard>>().safe_mode();
    let safe_mode = CheckMenuItem::with_id(
        app,
        SAFE_MODE,
        "Безопасный режим (не менять панель задач)",
        true,
        safe_mode_on,
        None::<&str>,
    )?;
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, OPEN_STUDIO, "Открыть ARC Studio", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(
                app,
                RESTORE_TASKBAR,
                "Вернуть панель задач Windows",
                true,
                None::<&str>,
            )?,
            &safe_mode,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, OPEN_LOGS, "Папка логов", true, None::<&str>)?,
            &MenuItem::with_id(app, QUIT, "Выйти из ARC", true, None::<&str>)?,
        ],
    )?;
    app.manage(TrayItems { safe_mode });

    let mut builder = TrayIconBuilder::with_id("arc")
        .tooltip("ARC")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN_STUDIO => studio::show(app),
            RESTORE_TASKBAR => guard::restore_standard_taskbar(app),
            SAFE_MODE => toggle_safe_mode(app),
            OPEN_LOGS => open_logs(app),
            QUIT => {
                tracing::info!("exit requested from tray");
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                studio::show(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn toggle_safe_mode(app: &AppHandle) {
    let configured = app.state::<AppState>().config().taskbar.replacement_level;
    let guard = app.state::<Arc<Guard>>();
    guard.set_safe_mode(!guard.safe_mode(), configured);
    crate::tray_icons::sync(app);
    guard::emit_status(app);
}

fn open_logs(app: &AppHandle) {
    let dir = app.state::<AppState>().info.paths.log_dir.clone();
    // explorer.exe returns a non-zero exit code even on success, so only a
    // failure to spawn is treated as an error.
    if let Err(err) = std::process::Command::new("explorer.exe").arg(&dir).spawn() {
        tracing::warn!(error = %err, dir, "failed to open log folder");
    }
}
