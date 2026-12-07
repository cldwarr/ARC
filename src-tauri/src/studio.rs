//! ARC Studio window. Created on demand and destroyed when closed, so it costs
//! no memory while hidden (ADR-0008).

use arc_contracts::ThemePreference;
use tauri::{AppHandle, Manager, Theme, WebviewUrl, WebviewWindowBuilder};

use crate::state::AppState;

pub const LABEL: &str = "studio";

fn native_theme(theme: ThemePreference) -> Option<Theme> {
    match theme {
        ThemePreference::System => None,
        ThemePreference::Light => Some(Theme::Light),
        ThemePreference::Dark => Some(Theme::Dark),
    }
}

/// Focuses ARC Studio, creating it if needed.
pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }

    let theme = app.state::<AppState>().config().appearance.theme;
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("studio.html".into()))
        .title("ARC Studio")
        .inner_size(880.0, 620.0)
        .min_inner_size(640.0, 480.0)
        .center()
        .theme(native_theme(theme))
        .additional_browser_args(crate::webview::browser_args())
        .build();

    if let Err(err) = built {
        tracing::error!(error = %err, "failed to open ARC Studio");
    }
}

/// Keeps the native title bar in sync with the chosen theme.
pub fn apply_theme(app: &AppHandle, theme: ThemePreference) {
    if let Some(window) = app.get_webview_window(LABEL) {
        if let Err(err) = window.set_theme(native_theme(theme)) {
            tracing::warn!(error = %err, "failed to apply native theme");
        }
    }
}
