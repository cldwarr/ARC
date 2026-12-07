//! ARC's own notification-area icon: the always-available way to reach ARC
//! Studio, the logs and Exit, even when no ARC window is open.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::state::AppState;
use crate::studio;

const OPEN_STUDIO: &str = "open-studio";
const OPEN_LOGS: &str = "open-logs";
const QUIT: &str = "quit";

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, OPEN_STUDIO, "Открыть ARC Studio", true, None::<&str>)?,
            &MenuItem::with_id(app, OPEN_LOGS, "Папка логов", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, QUIT, "Выйти из ARC", true, None::<&str>)?,
        ],
    )?;

    let mut builder = TrayIconBuilder::with_id("arc")
        .tooltip("ARC")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN_STUDIO => studio::show(app),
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

fn open_logs(app: &AppHandle) {
    let dir = app.state::<AppState>().info.paths.log_dir.clone();
    // explorer.exe returns a non-zero exit code even on success, so only a
    // failure to spawn is treated as an error.
    if let Err(err) = std::process::Command::new("explorer.exe").arg(&dir).spawn() {
        tracing::warn!(error = %err, dir, "failed to open log folder");
    }
}
