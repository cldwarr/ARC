//! Wi‑Fi and Bluetooth radios and airplane mode for ARC's network panel.
//!
//! - Radios: `Windows.Devices.Radios` (documented WinRT), the same switches
//!   as Windows quick settings.
//! - Airplane mode: the Radio Management API (`IRadioManager`, `RMapi.dll`)
//!   that Windows quick settings itself uses. It is not documented by
//!   Microsoft; it is only called when the user flips the switch, reading is
//!   `GetSystemRadioState`, and any failure hides the switch
//!   (known-limitations L44).
//!
//! WinRT calls block on their async operations: call from a worker thread in
//! the multithreaded apartment ([`crate::worker::ComApartment::enter_mta`]).

use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{GUID, IUnknown};

use crate::PlatformError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioTarget {
    WiFi,
    Bluetooth,
}

/// On/off of each radio; `None` when the PC has none (or access is denied).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Radios {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub airplane: Option<bool>,
}

fn winrt(api: &'static str) -> impl Fn(windows::core::Error) -> PlatformError {
    move |e| PlatformError::win32(api, e)
}

fn kind_of(target: RadioTarget) -> RadioKind {
    match target {
        RadioTarget::WiFi => RadioKind::WiFi,
        RadioTarget::Bluetooth => RadioKind::Bluetooth,
    }
}

fn radios() -> Result<Vec<Radio>, PlatformError> {
    let access = Radio::RequestAccessAsync()
        .and_then(|op| op.join())
        .map_err(winrt("Radio.RequestAccessAsync"))?;
    if access != RadioAccessStatus::Allowed {
        return Err(PlatformError::win32(
            "Radio.RequestAccessAsync",
            "access denied",
        ));
    }
    let list = Radio::GetRadiosAsync()
        .and_then(|op| op.join())
        .map_err(winrt("Radio.GetRadiosAsync"))?;
    let count = list.Size().unwrap_or(0);
    Ok((0..count).filter_map(|i| list.GetAt(i).ok()).collect())
}

/// Current radio states.
pub fn read() -> Radios {
    let mut out = Radios {
        airplane: airplane(),
        ..Radios::default()
    };
    match radios() {
        Ok(list) => {
            for radio in list {
                let on = radio.State().is_ok_and(|s| s == RadioState::On);
                match radio.Kind() {
                    Ok(RadioKind::WiFi) => out.wifi = Some(out.wifi.unwrap_or(false) || on),
                    Ok(RadioKind::Bluetooth) => {
                        out.bluetooth = Some(out.bluetooth.unwrap_or(false) || on);
                    }
                    _ => {}
                }
            }
        }
        Err(err) => tracing::debug!(error = %err, "radios unavailable"),
    }
    out
}

/// Turns every radio of `target` on or off.
pub fn set(target: RadioTarget, on: bool) -> Result<(), PlatformError> {
    let kind = kind_of(target);
    let state = if on { RadioState::On } else { RadioState::Off };
    let mut found = false;
    for radio in radios()? {
        if radio.Kind().is_ok_and(|k| k == kind) {
            found = true;
            let status = radio
                .SetStateAsync(state)
                .and_then(|op| op.join())
                .map_err(winrt("Radio.SetStateAsync"))?;
            if status != RadioAccessStatus::Allowed {
                return Err(PlatformError::win32("Radio.SetStateAsync", "access denied"));
            }
        }
    }
    if found {
        Ok(())
    } else {
        Err(PlatformError::win32("Radio.SetStateAsync", "no such radio"))
    }
}

// The Radio Management API (see the module docs).
mod ffi {
    //! The interface keeps its own method names.
    #![allow(non_snake_case)]

    use windows::core::{HRESULT, IUnknown, interface};

    /// Radios enabled (airplane mode off). COM must be initialized.
    pub fn system_radio_state(manager: &IRadioManager) -> windows::core::Result<bool> {
        let (mut enabled, mut unknown, mut reason) = (0i32, 0i32, 0i32);
        // SAFETY: out-parameters point to locals.
        unsafe { manager.GetSystemRadioState(&mut enabled, &mut unknown, &mut reason) }.ok()?;
        Ok(enabled != 0)
    }

    /// COM must be initialized.
    pub fn set_system_radio_state(
        manager: &IRadioManager,
        enabled: bool,
    ) -> windows::core::Result<()> {
        // SAFETY: plain call on a live interface.
        unsafe { manager.SetSystemRadioState(i32::from(enabled)) }.ok()
    }

    #[interface("db3afbfb-08e6-46c6-aa70-bf9a34c30ab7")]
    pub unsafe trait IRadioManager: IUnknown {
        fn IsRMSupported(&self, state: *mut u32) -> HRESULT;
        fn GetUIRadioInstances(&self, instances: *mut *mut core::ffi::c_void) -> HRESULT;
        fn GetSystemRadioState(
            &self,
            enabled: *mut i32,
            unknown: *mut i32,
            reason: *mut i32,
        ) -> HRESULT;
        fn SetSystemRadioState(&self, enabled: i32) -> HRESULT;
        fn Refresh(&self) -> HRESULT;
        fn OnHardwareSliderChange(&self, a: i32, b: i32) -> HRESULT;
    }
}
use ffi::IRadioManager;

const CLSID_RADIO_MANAGEMENT_API: GUID = GUID::from_u128(0x581333f6_28db_41be_bc7a_ff201f12f3f6);

fn radio_manager() -> Result<IRadioManager, PlatformError> {
    // SAFETY: COM is initialized on this thread (module contract).
    unsafe { CoCreateInstance(&CLSID_RADIO_MANAGEMENT_API, None::<&IUnknown>, CLSCTX_ALL) }
        .map_err(|e| PlatformError::win32("CoCreateInstance(RadioManagementAPI)", e))
}

/// Whether airplane mode is on; `None` if it cannot be read.
pub fn airplane() -> Option<bool> {
    let manager = radio_manager().ok()?;
    // "Radios enabled" is airplane mode off.
    ffi::system_radio_state(&manager)
        .ok()
        .map(|enabled| !enabled)
}

pub fn set_airplane(on: bool) -> Result<(), PlatformError> {
    let manager = radio_manager()?;
    ffi::set_system_radio_state(&manager, !on)
        .map_err(|e| PlatformError::win32("SetSystemRadioState", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads only: never switches a radio.
    #[test]
    #[ignore = "needs radios"]
    fn reads_radios() {
        let _com = crate::worker::ComApartment::enter_mta();
        let radios = read();
        eprintln!("{radios:?}");
    }
}
