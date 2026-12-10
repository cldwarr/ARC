//! ARC Quick (ADR-0016): ARC's own network and sound panels. Only the two
//! quick panel windows may call these.

use arc_contracts::{
    ErrorCode, IpcError, NetworkState, QUICK_NETWORK, QUICK_SOUND, RadioSwitch, SettingsPage,
    SoundState, WifiJoin,
};
use arc_platform_windows::shell::{self, ShellTarget};
use arc_platform_windows::wifi::{self, ConnectError};
use arc_platform_windows::{audio_mixer, radios};
use tauri::{AppHandle, State, WebviewWindow};

use crate::panels;
use crate::quick;
use crate::system::SystemService;

fn require_quick(window: &WebviewWindow, instance: &str) -> Result<(), IpcError> {
    if panels::instance_for_label(window.label()) == Some(instance) {
        Ok(())
    } else {
        Err(IpcError::new(
            ErrorCode::InvalidInput,
            "only the ARC Quick panel can do this",
        ))
    }
}

fn failed(what: &'static str) -> impl Fn(anyhow::Error) -> IpcError {
    move |err| {
        tracing::warn!(error = %err, what, "ARC Quick action failed");
        IpcError::new(ErrorCode::Internal, what)
    }
}

// ---- sound ---------------------------------------------------------------

#[tauri::command]
pub async fn quick_sound(window: WebviewWindow, app: AppHandle) -> Result<SoundState, IpcError> {
    require_quick(&window, QUICK_SOUND)?;
    let handle = app.clone();
    quick::blocking(move || quick::sound(&handle))
        .await
        .map_err(failed("Не удалось прочитать звук"))
}

#[tauri::command]
pub fn quick_set_volume(
    percent: u8,
    window: WebviewWindow,
    system: State<'_, SystemService>,
) -> Result<(), IpcError> {
    require_quick(&window, QUICK_SOUND)?;
    system.set_volume(percent.min(100));
    Ok(())
}

#[tauri::command]
pub fn quick_set_muted(
    muted: bool,
    window: WebviewWindow,
    system: State<'_, SystemService>,
) -> Result<(), IpcError> {
    require_quick(&window, QUICK_SOUND)?;
    system.set_muted(muted);
    Ok(())
}

#[tauri::command]
pub async fn quick_set_output(id: String, window: WebviewWindow) -> Result<(), IpcError> {
    require_quick(&window, QUICK_SOUND)?;
    if id.is_empty() || id.len() > 512 {
        return Err(IpcError::new(ErrorCode::InvalidInput, "bad device id"));
    }
    quick::blocking(move || audio_mixer::set_default_output(&id))
        .await
        .map_err(failed("Не удалось сменить устройство"))?
        .map_err(|err| {
            tracing::warn!(error = %err, "default output not changed");
            IpcError::new(ErrorCode::Internal, "Не удалось сменить устройство")
        })?;
    tracing::info!("default playback device changed");
    Ok(())
}

#[tauri::command]
pub async fn quick_set_app_volume(
    pid: u32,
    percent: Option<u8>,
    muted: Option<bool>,
    window: WebviewWindow,
) -> Result<(), IpcError> {
    require_quick(&window, QUICK_SOUND)?;
    let level = percent.map(|p| f32::from(p.min(100)) / 100.0);
    quick::blocking(move || audio_mixer::set_app_volume(pid, level, muted))
        .await
        .map_err(failed("Не удалось изменить громкость"))?
        .map_err(|err| {
            tracing::debug!(error = %err, pid, "app volume not changed");
            IpcError::new(ErrorCode::Internal, "Не удалось изменить громкость")
        })
}

// ---- network -------------------------------------------------------------

#[tauri::command]
pub async fn quick_network(
    scan: bool,
    window: WebviewWindow,
    app: AppHandle,
) -> Result<NetworkState, IpcError> {
    require_quick(&window, QUICK_NETWORK)?;
    let handle = app.clone();
    quick::blocking(move || quick::network(&handle, scan))
        .await
        .map_err(failed("Не удалось прочитать сети"))
}

#[tauri::command]
pub async fn quick_wifi_join(
    ssid: String,
    password: Option<String>,
    window: WebviewWindow,
) -> Result<WifiJoin, IpcError> {
    require_quick(&window, QUICK_NETWORK)?;
    if ssid.is_empty() || ssid.len() > 32 {
        return Err(IpcError::new(ErrorCode::InvalidInput, "bad network name"));
    }
    if password.as_ref().is_some_and(|p| p.len() > 128) {
        return Err(IpcError::new(ErrorCode::InvalidInput, "bad password"));
    }
    // The password is never logged.
    let result = quick::blocking(move || wifi::connect(&ssid, password.as_deref()))
        .await
        .map_err(failed("Не удалось подключиться"))?;
    match result {
        Ok(created) => {
            tracing::info!(new_profile = created, "Wi-Fi join started");
            Ok(if created {
                WifiJoin::StartedNew
            } else {
                WifiJoin::Started
            })
        }
        Err(ConnectError::NeedsPassword) => Ok(WifiJoin::NeedsPassword),
        Err(ConnectError::BadPassword) => Ok(WifiJoin::BadPassword),
        Err(ConnectError::Unsupported) => Ok(WifiJoin::Unsupported),
        Err(ConnectError::NotInRange | ConnectError::NoAdapter) => Ok(WifiJoin::NotInRange),
        Err(ConnectError::Platform(err)) => {
            tracing::warn!(error = %err, "Wi-Fi join failed");
            Err(IpcError::new(
                ErrorCode::Internal,
                "Не удалось подключиться",
            ))
        }
    }
}

#[tauri::command]
pub async fn quick_wifi_disconnect(window: WebviewWindow) -> Result<(), IpcError> {
    require_quick(&window, QUICK_NETWORK)?;
    quick::blocking(wifi::disconnect)
        .await
        .map_err(failed("Не удалось отключиться"))?
        .map_err(|err| {
            tracing::warn!(error = %err, "Wi-Fi disconnect failed");
            IpcError::new(ErrorCode::Internal, "Не удалось отключиться")
        })
}

/// Removes a profile ARC created for a join that did not succeed.
#[tauri::command]
pub async fn quick_wifi_forget(ssid: String, window: WebviewWindow) -> Result<(), IpcError> {
    require_quick(&window, QUICK_NETWORK)?;
    if ssid.is_empty() || ssid.len() > 32 {
        return Err(IpcError::new(ErrorCode::InvalidInput, "bad network name"));
    }
    quick::blocking(move || wifi::forget(&ssid))
        .await
        .map_err(failed("Не удалось забыть сеть"))?
        .map_err(|err| {
            tracing::debug!(error = %err, "Wi-Fi profile not removed");
            IpcError::new(ErrorCode::Internal, "Не удалось забыть сеть")
        })
}

#[tauri::command]
pub async fn quick_set_radio(
    radio: RadioSwitch,
    on: bool,
    window: WebviewWindow,
) -> Result<(), IpcError> {
    require_quick(&window, QUICK_NETWORK)?;
    let result = quick::blocking(move || match radio {
        RadioSwitch::Wifi => radios::set(radios::RadioTarget::WiFi, on),
        RadioSwitch::Bluetooth => radios::set(radios::RadioTarget::Bluetooth, on),
        RadioSwitch::Airplane => radios::set_airplane(on),
    })
    .await
    .map_err(failed("Не удалось переключить"))?;
    result.map_err(|err| {
        tracing::warn!(error = %err, ?radio, on, "radio not switched");
        IpcError::new(ErrorCode::Internal, "Не удалось переключить")
    })?;
    tracing::info!(?radio, on, "radio switched");
    Ok(())
}

// ---- Windows Settings ----------------------------------------------------

#[tauri::command]
pub fn quick_open_settings(page: SettingsPage, window: WebviewWindow) -> Result<(), IpcError> {
    let allowed = matches!(
        panels::instance_for_label(window.label()),
        Some(QUICK_NETWORK | QUICK_SOUND)
    );
    if !allowed {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "only the ARC Quick panel can do this",
        ));
    }
    let uri = match page {
        SettingsPage::Network => "ms-settings:network-status",
        SettingsPage::Wifi => "ms-settings:network-wifi",
        SettingsPage::Bluetooth => "ms-settings:bluetooth",
        SettingsPage::Sound => "ms-settings:sound",
        SettingsPage::VolumeMixer => "ms-settings:apps-volume",
        SettingsPage::Location => "ms-settings:privacy-location",
    };
    shell::launch(&ShellTarget::Path(uri.to_owned())).map_err(|err| {
        tracing::warn!(error = %err, ?page, "Windows Settings did not open");
        IpcError::new(ErrorCode::Internal, "Не удалось открыть параметры")
    })
}
