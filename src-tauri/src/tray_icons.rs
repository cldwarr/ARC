//! ARC Tray, variant B (ADR-0017): ARC hosts the notification area and shows
//! app icons in ARC Dock and its own overflow panel.
//!
//! The host runs while `tray.host` is on and ARC Guard is not in Safe Mode.
//! Its thread answers messages the main thread sends (AppBar and tray calls
//! reach the first `Shell_TrayWnd`), so it must never wait for the main
//! thread or take a lock the main thread may hold: it only touches `icons`.
//! Explorer receives every tray message as well, so starting and stopping is
//! always safe: when the host stops, icons are simply back in Explorer's tray.

use std::sync::{Arc, Mutex, PoisonError};

use arc_contracts::{TrayConfig, TrayItem, TrayState, events};
use arc_platform_windows::tray_host::{TrayClick, TrayHost, TrayIcon};
use tauri::{AppHandle, Emitter, Manager};

use crate::guard::Guard;
use crate::state::AppState;

#[derive(Default)]
pub struct TrayIconsService {
    host: Mutex<Option<TrayHost>>,
    icons: Mutex<Vec<TrayIcon>>,
}

impl TrayIconsService {
    fn icons(&self) -> std::sync::MutexGuard<'_, Vec<TrayIcon>> {
        self.icons.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn hosting(&self) -> bool {
        self.host
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    pub fn state(&self, config: &TrayConfig) -> TrayState {
        if !self.hosting() {
            return TrayState::default();
        }
        TrayState {
            hosting: true,
            items: self.icons().iter().map(|i| item(i, config)).collect(),
        }
    }

    /// The PNG of an icon the host currently shows (for `arc-icon://tray/…`).
    pub fn png(&self, id: &str) -> Option<Arc<Vec<u8>>> {
        self.icons()
            .iter()
            .find(|i| id_of(i) == id)
            .and_then(|i| i.png.clone())
    }

    pub fn find(&self, id: &str) -> Option<TrayIcon> {
        self.icons().iter().find(|i| id_of(i) == id).cloned()
    }
}

fn id_of(icon: &TrayIcon) -> String {
    format!("{:016x}", icon.key)
}

fn item(icon: &TrayIcon, config: &TrayConfig) -> TrayItem {
    let id = id_of(icon);
    let pin_id = icon.pin_id();
    TrayItem {
        icon: icon
            .png
            .as_ref()
            .map(|_| format!("http://arc-icon.localhost/tray/{id}/32?v={}", icon.revision)),
        in_dock: icon.promoted || config.pinned.contains(&pin_id),
        app: icon
            .exe
            .as_deref()
            .and_then(|p| std::path::Path::new(p).file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        tooltip: icon.tooltip.clone(),
        pin_id,
        id,
    }
}

pub fn start(app: &AppHandle) {
    app.manage(TrayIconsService::default());
    sync(app);
}

/// Starts or stops the host to match the configuration and Safe Mode.
pub fn sync(app: &AppHandle) {
    let Some(service) = app.try_state::<TrayIconsService>() else {
        return;
    };
    let wanted = app.state::<AppState>().config().tray.host
        && !app
            .try_state::<Arc<Guard>>()
            .is_some_and(|guard| guard.safe_mode());
    let mut host = service.host.lock().unwrap_or_else(PoisonError::into_inner);
    if wanted == host.is_some() {
        drop(host);
        emit(app);
        return;
    }
    if wanted {
        let handle = app.clone();
        match TrayHost::start(move |icons| {
            if let Some(service) = handle.try_state::<TrayIconsService>() {
                *service.icons() = icons;
            }
            // Never take ARC locks on the host thread: the main thread may
            // hold them while it sends the tray window a message
            // (`SHAppBarMessage`, `Shell_NotifyIcon`), and would wait forever.
            let handle = handle.clone();
            tauri::async_runtime::spawn(async move { emit(&handle) });
        }) {
            Ok(started) => *host = Some(started),
            Err(err) => {
                tracing::warn!(error = %err, "ARC Tray could not host the notification area")
            }
        }
        // `emit` locks `host` again.
        drop(host);
    } else {
        // Dropping hands every icon back to Explorer.
        let stopped = host.take();
        drop(host);
        drop(stopped);
        service.icons().clear();
    }
    emit(app);
}

/// Stops hosting (ARC exits).
pub fn stop(app: &AppHandle) {
    if let Some(service) = app.try_state::<TrayIconsService>() {
        let stopped = service
            .host
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        drop(stopped);
    }
}

pub fn emit(app: &AppHandle) {
    let Some(service) = app.try_state::<TrayIconsService>() else {
        return;
    };
    let state = service.state(&app.state::<AppState>().config().tray);
    crate::dock::emit_to_docks(app, events::TRAY_STATE, &state);
    crate::panels::emit_to_panels(app, events::TRAY_STATE, &state);
    let _ = app.emit_to(crate::studio::LABEL, events::TRAY_STATE, state);
}

pub fn click(app: &AppHandle, id: &str, kind: TrayClick) -> bool {
    let Some(icon) = app.state::<TrayIconsService>().find(id) else {
        return false;
    };
    arc_platform_windows::tray_host::click(&icon, kind);
    true
}
