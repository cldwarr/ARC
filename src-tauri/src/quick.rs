//! ARC Quick (ADR-0016): data and actions behind ARC's own network and
//! sound panels. The panels themselves are built-in ARC Panels
//! (`panels.rs`, instance ids [`QUICK_NETWORK`] and [`QUICK_SOUND`]).
//!
//! Every platform call blocks (Core Audio, wlanapi, WinRT radios) and runs on
//! a blocking worker with COM in the multithreaded apartment, never on the
//! main thread.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use arc_contracts::{
    AudioApp, AudioDevice, NetworkState, QUICK_NETWORK, QUICK_SOUND, SoundState, WifiNetwork,
};
use arc_platform_windows::worker::ComApartment;
use arc_platform_windows::{audio_mixer, radios, taskbar as win, wifi};
use tauri::{AppHandle, Manager};

use crate::system::SystemService;

/// Icon size the mixer asks for (CSS px × 2 for high-DPI screens).
const APP_ICON_PX: u32 = 40;

#[derive(Debug, Default)]
pub struct QuickService {
    /// Executables of apps in the mixer, by process id: the only processes
    /// whose icons `arc-icon://audio/<pid>` serves.
    audio_paths: Mutex<HashMap<u32, String>>,
    /// Display names by executable (the shell lookup is slow).
    names: Mutex<HashMap<String, String>>,
}

impl QuickService {
    pub fn audio_icon_path(&self, pid: u32) -> Option<String> {
        self.audio_paths
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&pid)
            .cloned()
    }

    fn app_name(&self, path: &str) -> String {
        if let Some(name) = self
            .names
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(path)
        {
            return name.clone();
        }
        let name = win::file_description(path).unwrap_or_else(|| {
            Path::new(path)
                .file_stem()
                .map_or_else(|| path.to_owned(), |s| s.to_string_lossy().into_owned())
        });
        self.names
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(path.to_owned(), name.clone());
        name
    }
}

pub fn start(app: &AppHandle) {
    app.manage(QuickService::default());
}

/// Built-in panels (ARC Quick and the ARC Tray overflow), not widget panels.
pub fn is_quick(instance: &str) -> bool {
    instance == QUICK_NETWORK || instance == QUICK_SOUND || instance == arc_contracts::TRAY_OVERFLOW
}

/// Runs `job` on a blocking worker with COM (MTA).
pub async fn blocking<R: Send + 'static>(
    job: impl FnOnce() -> R + Send + 'static,
) -> anyhow::Result<R> {
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let _com = ComApartment::enter_mta();
        job()
    })
    .await?)
}

fn percent(level: f32) -> u8 {
    (level.clamp(0.0, 1.0) * 100.0).round() as u8
}

/// Devices and mixer. Blocking; COM must be initialized.
pub fn sound(app: &AppHandle) -> SoundState {
    let quick = app.state::<QuickService>();
    let devices = audio_mixer::output_devices()
        .inspect_err(|e| tracing::debug!(error = %e, "audio devices unavailable"))
        .unwrap_or_default()
        .into_iter()
        .map(|d| AudioDevice {
            id: d.id,
            name: d.name,
            is_default: d.is_default,
        })
        .collect();
    let raw = audio_mixer::app_volumes()
        .inspect_err(|e| tracing::debug!(error = %e, "volume mixer unavailable"))
        .unwrap_or_default();
    let mut paths = HashMap::new();
    let mut apps: Vec<AudioApp> = raw
        .into_iter()
        .map(|a| {
            let name = if a.system {
                "Системные звуки".to_owned()
            } else {
                a.path
                    .as_deref()
                    .map_or_else(|| format!("Процесс {}", a.pid), |p| quick.app_name(p))
            };
            let icon = a.path.as_ref().map(|p| {
                paths.insert(a.pid, p.clone());
                format!("http://arc-icon.localhost/audio/{}/{APP_ICON_PX}", a.pid)
            });
            AudioApp {
                pid: a.pid,
                name,
                icon,
                percent: percent(a.level),
                muted: a.muted,
                active: a.active,
            }
        })
        .collect();
    // System sounds last, playing apps first, then by name.
    apps.sort_by(|a, b| {
        (a.pid == 0)
            .cmp(&(b.pid == 0))
            .then(b.active.cmp(&a.active))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    *quick
        .audio_paths
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = paths;
    SoundState {
        volume: app.state::<SystemService>().status().volume,
        devices,
        apps,
    }
}

/// Wi‑Fi, radios and the connection. Blocking; COM must be initialized.
pub fn network(app: &AppHandle, scan: bool) -> NetworkState {
    let list = wifi::networks(scan)
        .inspect_err(|e| tracing::debug!(error = %e, "Wi-Fi list unavailable"))
        .unwrap_or_default();
    let radios = radios::read();
    NetworkState {
        connection: app.state::<SystemService>().status().network,
        wifi_present: list.present,
        wifi_on: radios.wifi,
        location_denied: list.denied,
        // A radio that is off lists stale networks.
        networks: if radios.wifi == Some(false) {
            Vec::new()
        } else {
            list.networks
                .into_iter()
                .map(|n| WifiNetwork {
                    ssid: n.ssid,
                    signal: n.signal,
                    secured: n.secured,
                    known: n.known,
                    connected: n.connected,
                    supported: n.supported,
                })
                .collect()
        },
        bluetooth_on: radios.bluetooth,
        airplane: radios.airplane,
    }
}
