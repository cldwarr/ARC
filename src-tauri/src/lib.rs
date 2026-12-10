//! ARC application shell.
//!
//! Wires ARC Core and the Windows platform layer into a Tauri application.
//! Business logic does not live here (ADR-0002).

mod commands;
mod dock;
mod guard;
mod icons;
mod logging;
mod panels;
mod paths;
mod preview;
mod quick;
mod state;
mod studio;
mod system;
mod taskbar;
mod tray;
mod tray_icons;
mod webview;
mod widgets;

use arc_contracts::AppInfo;
use std::sync::Arc;

use arc_core::config::{ConfigStore, LoadSource};
use arc_core::guard::GuardFile;
use arc_platform_windows::worker::ShellWorker;
use tauri::{Manager, RunEvent};

use crate::guard::Guard;
use crate::state::AppState;

/// Command-line options. Unknown arguments are ignored.
#[derive(Debug, Default, Clone, Copy)]
struct LaunchOptions {
    /// Start without changing the standard Windows taskbar (ARC Guard).
    safe_mode: bool,
    /// Restore the standard Windows taskbar, switch the configuration back to
    /// Coexist and exit (Start menu recovery shortcut). Forwarded to a
    /// running ARC instead when one exists.
    restore_taskbar: bool,
}

const RESTORE_TASKBAR_ARG: &str = "--restore-taskbar";

impl LaunchOptions {
    fn parse(args: impl IntoIterator<Item = String>) -> Self {
        let mut options = Self::default();
        for arg in args {
            match arg.as_str() {
                "--safe-mode" => options.safe_mode = true,
                RESTORE_TASKBAR_ARG => options.restore_taskbar = true,
                _ => {}
            }
        }
        options
    }
}

pub fn run() {
    let started = std::time::Instant::now();
    let options = LaunchOptions::parse(std::env::args().skip(1));

    let paths = match paths::resolve() {
        Ok(paths) => paths,
        Err(err) => {
            // Logging is not available yet; this is the only place we can fail
            // before it, and it only happens if the shell cannot resolve %APPDATA%.
            eprintln!("ARC cannot resolve its data folders: {err}");
            std::process::exit(1);
        }
    };

    // Dropped on RunEvent::Exit to flush buffered log lines before the process ends.
    let mut log_guard = logging::init(&paths.log_dir);
    logging::install_panic_hook();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        safe_mode = options.safe_mode,
        "ARC starting"
    );

    let os = match arc_platform_windows::os_version::raw_version() {
        Ok((major, minor, build)) => arc_core::os::classify(major, minor, build),
        Err(err) => {
            tracing::error!(error = %err, "cannot read Windows version");
            arc_core::os::classify(0, 0, 0)
        }
    };
    if !os.supported {
        tracing::warn!(?os, "this Windows version is below ARC's supported minimum");
    }

    let info = AppInfo {
        name: "ARC".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        os,
        safe_mode: options.safe_mode,
        paths: paths.to_contract(),
    };

    let result = tauri::Builder::default()
        // Must be the first plugin: a second launch focuses the running ARC
        // instead of starting another taskbar. The second process exits inside
        // this plugin, before `setup`, so it never touches the configuration.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if LaunchOptions::parse(args.into_iter().skip(1)).restore_taskbar {
                tracing::info!("second launch with {RESTORE_TASKBAR_ARG}");
                guard::restore_standard_taskbar(app);
            } else {
                tracing::info!("second launch detected, focusing ARC Studio");
                studio::show(app);
            }
        }))
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::get_config,
            commands::set_theme,
            commands::set_dock_enabled,
            commands::get_dock_state,
            commands::dock_set_layout,
            commands::launch_pinned,
            commands::open_start_menu,
            commands::log_from_frontend,
            commands::get_taskbar_snapshot,
            commands::taskbar_click,
            commands::taskbar_launch,
            commands::taskbar_close,
            commands::taskbar_end_task,
            commands::panels::panel_toggle,
            commands::panels::panel_set_size,
            commands::panels::panel_set_pinned,
            commands::panels::panel_close,
            commands::panels::panels_dismiss,
            commands::panels::panel_hidden,
            commands::quick::quick_sound,
            commands::quick::quick_set_volume,
            commands::quick::quick_set_muted,
            commands::quick::quick_set_output,
            commands::quick::quick_set_app_volume,
            commands::quick::quick_network,
            commands::quick::quick_wifi_join,
            commands::quick::quick_wifi_disconnect,
            commands::quick::quick_wifi_forget,
            commands::quick::quick_set_radio,
            commands::quick::quick_open_settings,
            commands::tray::tray_state,
            commands::tray::tray_click,
            commands::tray::set_tray_config,
            commands::system::set_onboarded,
            commands::preview::preview_show,
            commands::preview::preview_leave,
            commands::preview::preview_layout,
            commands::preview::preview_hover,
            commands::preview::preview_activate,
            commands::preview::preview_close,
            commands::taskbar_pin,
            commands::dock_unpin,
            commands::dock_pin_paths,
            commands::open_studio,
            commands::dock_reorder_pins,
            commands::dock_menu_focus,
            commands::system::get_guard_status,
            commands::system::set_replacement_level,
            commands::system::set_safe_mode,
            commands::system::restore_windows_taskbar,
            commands::system::set_dock_displays,
            commands::system::set_dock_reserve_space,
            commands::system::set_dock_magnify,
            commands::system::get_autostart,
            commands::system::set_autostart,
            commands::system::get_system_status,
            commands::system::system_set_volume,
            commands::system::system_set_muted,
            commands::system::open_system_surface,
            commands::widgets::get_widgets,
            commands::widgets::widget_command,
            commands::widgets::set_widget_enabled,
            commands::widgets::set_widget_size,
            commands::widgets::set_widget_setting,
            commands::widgets::widget_add,
            commands::widgets::widget_move,
            commands::widgets::widget_remove,
            commands::widgets::widget_drag,
        ])
        .register_asynchronous_uri_scheme_protocol(icons::SCHEME, icons::handle)
        .setup(move |app| {
            // First thing: undo what a crashed session left on the taskbar.
            let guard = Guard::startup(GuardFile::new(&paths.guard_file), options.safe_mode);
            guard.install_panic_restore();
            app.manage(Arc::clone(&guard));

            let store = ConfigStore::new(&paths.config_file);
            let (config, first_run) = load_config(&store);
            let shell = ShellWorker::spawn()?;
            app.manage(AppState::new(info, started, config, store, shell));

            if options.restore_taskbar {
                // Nothing else is started: restore, remember, exit.
                guard::restore_standard_taskbar(app.handle());
                app.handle().exit(0);
                return Ok(());
            }

            app.manage(system::SystemService::start(app.handle().clone())?);
            app.manage(taskbar::TaskbarService::start(app.handle().clone())?);
            widgets::start(app.handle());
            preview::start(app.handle());
            panels::start(app.handle());
            quick::start(app.handle());
            tray::create(app.handle())?;
            tray_icons::start(app.handle());
            dock::sync(app.handle());
            guard::sync(app.handle());
            // ARC is a taskbar: it starts quietly. ARC Studio opens until its
            // first-run guide is done (E19), and on a second launch (plugin above).
            if first_run || !app.state::<AppState>().config().onboarded {
                studio::show(app.handle());
            }
            Ok(())
        })
        .build(tauri::generate_context!());

    let app = match result {
        Ok(app) => app,
        Err(err) => {
            tracing::error!(error = %err, "failed to build the Tauri application");
            std::process::exit(1);
        }
    };

    app.run(move |app, event| match event {
        // Closing the last window keeps ARC running in the tray; only an
        // explicit exit (tray menu, code = Some) terminates the process.
        RunEvent::ExitRequested {
            api, code: None, ..
        } => api.prevent_exit(),
        RunEvent::Exit => {
            tracing::info!("ARC exiting");
            // Icons go back to Explorer's tray before anything else stops.
            tray_icons::stop(app);
            // The standard taskbar comes back whenever ARC is not running.
            if let Some(guard) = app.try_state::<Arc<Guard>>() {
                guard.restore();
            }
            drop(log_guard.take());
        }
        _ => {}
    });
}

/// Loads the configuration; never fails (ADR-0004). The flag is true on the
/// very first run (no configuration existed and nothing was quarantined).
fn load_config(store: &ConfigStore) -> (arc_contracts::ArcConfig, bool) {
    match store.load() {
        Ok(outcome) => {
            match outcome.source {
                LoadSource::Primary => {
                    tracing::info!(migrated = outcome.migrated, "configuration loaded");
                }
                LoadSource::Backup => tracing::warn!(
                    quarantined = ?outcome.quarantined,
                    reason = ?outcome.primary_error,
                    "configuration restored from backup"
                ),
                LoadSource::Defaults => tracing::info!(
                    quarantined = ?outcome.quarantined,
                    reason = ?outcome.primary_error,
                    "using default configuration"
                ),
            }
            let first_run = outcome.source == LoadSource::Defaults
                && outcome.quarantined.is_none()
                && outcome.primary_error.is_none();
            (outcome.config, first_run)
        }
        Err(err) => {
            tracing::error!(
                error = %err,
                "configuration could not be persisted; running with defaults in memory"
            );
            (arc_contracts::ArcConfig::default(), false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::LaunchOptions;

    #[test]
    fn safe_mode_flag_is_parsed() {
        assert!(LaunchOptions::parse(["--safe-mode".to_string()]).safe_mode);
        assert!(!LaunchOptions::parse(["--other".to_string()]).safe_mode);
        assert!(!LaunchOptions::parse(Vec::<String>::new()).safe_mode);
    }

    #[test]
    fn restore_taskbar_flag_is_parsed() {
        let options = LaunchOptions::parse(["--restore-taskbar".to_string()]);
        assert!(options.restore_taskbar);
        assert!(!options.safe_mode);
        assert!(!LaunchOptions::parse(["--safe-mode".to_string()]).restore_taskbar);
    }
}
