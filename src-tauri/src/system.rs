//! System indicators for ARC Dock: volume, network, battery
//! (`arc-platform-windows::system_status`), published to every Dock window.

use std::sync::{Arc, Mutex};

use arc_contracts::{
    BatteryStatus, NetworkConnectivity, NetworkKind, NetworkStatus, SystemStatus, VolumeStatus,
    events,
};
use arc_platform_windows::system_status::{self as platform, SystemStatusMonitor};
use tauri::AppHandle;

use crate::dock;

#[derive(Debug)]
pub struct SystemService {
    status: Arc<Mutex<SystemStatus>>,
    monitor: SystemStatusMonitor,
}

impl SystemService {
    pub fn start(app: AppHandle) -> std::io::Result<Self> {
        let status = Arc::new(Mutex::new(SystemStatus::default()));
        let shared = Arc::clone(&status);
        let monitor = SystemStatusMonitor::start(move |raw| {
            let next = convert(raw);
            *shared
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = next.clone();
            dock::emit_to_docks(&app, events::SYSTEM_STATUS, &next);
            crate::panels::emit_to_panels(&app, events::SYSTEM_STATUS, &next);
        })?;
        Ok(Self { status, monitor })
    }

    pub fn status(&self) -> SystemStatus {
        self.status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Re-reads everything (power notifications).
    pub fn refresh(&self) {
        self.monitor.refresh();
    }

    pub fn set_volume(&self, percent: u8) {
        self.monitor.set_volume(f32::from(percent.min(100)) / 100.0);
    }

    pub fn set_muted(&self, muted: bool) {
        self.monitor.set_muted(muted);
    }
}

fn convert(raw: platform::SystemStatus) -> SystemStatus {
    SystemStatus {
        volume: raw.volume.map(|v| VolumeStatus {
            // The slider shows whole percent; round like Windows does.
            percent: (v.level.clamp(0.0, 1.0) * 100.0).round() as u8,
            muted: v.muted,
        }),
        network: NetworkStatus {
            connectivity: match raw.network.connectivity {
                platform::Connectivity::None => NetworkConnectivity::None,
                platform::Connectivity::Local => NetworkConnectivity::Local,
                platform::Connectivity::Internet => NetworkConnectivity::Internet,
            },
            kind: raw.network.kind.map(|k| match k {
                platform::NetworkKind::Ethernet => NetworkKind::Ethernet,
                platform::NetworkKind::Wifi => NetworkKind::Wifi,
                platform::NetworkKind::Other => NetworkKind::Other,
            }),
        },
        battery: raw.battery.map(|b| BatteryStatus {
            percent: b.percent,
            charging: b.charging,
            on_ac: b.on_ac,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_is_rounded_to_whole_percent() {
        let raw = platform::SystemStatus {
            volume: Some(platform::Volume {
                level: 0.456,
                muted: true,
            }),
            network: platform::Network {
                connectivity: platform::Connectivity::Internet,
                kind: Some(platform::NetworkKind::Wifi),
            },
            battery: None,
        };
        let s = convert(raw);
        assert_eq!(
            s.volume,
            Some(VolumeStatus {
                percent: 46,
                muted: true
            })
        );
        assert_eq!(s.network.kind, Some(NetworkKind::Wifi));
        assert_eq!(s.battery, None);
    }
}
