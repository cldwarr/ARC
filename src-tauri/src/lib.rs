//! ARC application shell.
//!
//! Wires ARC Core and the Windows platform layer into a Tauri application.
//! Business logic does not live here (ADR-0002).

mod commands;
mod logging;
mod paths;
mod state;
mod studio;
mod tray;

use arc_contracts::AppInfo;
use arc_core::config::{ConfigStore, LoadSource};
use tauri::{Manager, RunEvent};

use crate::state::AppState;

/// Command-line options. Unknown arguments are ignored.
#[derive(Debug, Default, Clone, Copy)]
struct LaunchOptions {
    /// Start without changing the standard Windows taskbar (ARC Guard).
    safe_mode: bool,
}

impl LaunchOptions {
    fn parse(args: impl IntoIterator<Item = String>) -> Self {
        let mut options = Self::default();
        for arg in args {
            if arg == "--safe-mode" {
                options.safe_mode = true;
            }
        }
        options
    }
}

pub fn run() {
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
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tracing::info!("second launch detected, focusing ARC Studio");
            studio::show(app);
        }))
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::get_config,
            commands::set_theme,
            commands::log_from_frontend,
        ])
        .setup(move |app| {
            let store = ConfigStore::new(&paths.config_file);
            let config = load_config(&store);
            app.manage(AppState::new(info, config, store));
            tray::create(app.handle())?;
            studio::show(app.handle());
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

    app.run(move |_app, event| match event {
        // Closing the last window keeps ARC running in the tray; only an
        // explicit exit (tray menu, code = Some) terminates the process.
        RunEvent::ExitRequested {
            api, code: None, ..
        } => api.prevent_exit(),
        RunEvent::Exit => {
            tracing::info!("ARC exiting");
            drop(log_guard.take());
        }
        _ => {}
    });
}

/// Loads the configuration; never fails (ADR-0004).
fn load_config(store: &ConfigStore) -> arc_contracts::ArcConfig {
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
            outcome.config
        }
        Err(err) => {
            tracing::error!(
                error = %err,
                "configuration could not be persisted; running with defaults in memory"
            );
            arc_contracts::ArcConfig::default()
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
}
