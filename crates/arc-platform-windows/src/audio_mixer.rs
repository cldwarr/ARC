//! Playback devices and the per-app volume mixer for ARC's own sound panel.
//!
//! - Devices: `IMMDeviceEnumerator::EnumAudioEndpoints` (active render
//!   endpoints) with `PKEY_Device_FriendlyName`.
//! - Default device: `IPolicyConfig::SetDefaultEndpoint`. Not documented by
//!   Microsoft, but stable since Windows 7 and what the Windows sound flyout,
//!   EarTrumpet and SoundSwitch use; there is no documented alternative.
//!   Failure is reported, never fatal (known-limitations L44).
//! - Apps: `IAudioSessionManager2` sessions of the default device, grouped by
//!   process (a browser may own several sessions), with `ISimpleAudioVolume`.
//!
//! Every function expects COM on the calling thread (see [`crate::worker::ComApartment`]).

use std::collections::BTreeMap;
use std::ffi::c_void;

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    AudioSessionStateExpired, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2,
    IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eCommunications,
    eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::core::{GUID, IUnknown, Interface, PCWSTR, PWSTR};

use crate::PlatformError;

/// A playback device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputDevice {
    /// Endpoint id (stable across restarts).
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// One app in the mixer: all audio sessions of one process.
#[derive(Debug, Clone, PartialEq)]
pub struct AppVolume {
    /// Process id; 0 for Windows system sounds.
    pub pid: u32,
    /// The executable, when it can be read (for the name and icon).
    pub path: Option<String>,
    /// 0.0–1.0.
    pub level: f32,
    pub muted: bool,
    /// Windows system sounds.
    pub system: bool,
    /// Whether any of its sessions is playing now.
    pub active: bool,
}

fn enumerator() -> Result<IMMDeviceEnumerator, PlatformError> {
    // SAFETY: COM is initialized on this thread (module contract).
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
        .map_err(|e| PlatformError::win32("CoCreateInstance(MMDeviceEnumerator)", e))
}

fn device_id(device: &IMMDevice) -> Option<String> {
    // SAFETY: the returned string is freed with the COM allocator exactly once.
    unsafe {
        let id: PWSTR = device.GetId().ok()?;
        let text = id.to_string().ok();
        CoTaskMemFree(Some(id.0 as *const c_void));
        text
    }
}

fn property_string(device: &IMMDevice, key: &PROPERTYKEY) -> Option<String> {
    // SAFETY: the PROPVARIANT is cleared after use and the string freed with
    // the COM allocator exactly once.
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let mut value = store.GetValue(key).ok()?;
        let text = PropVariantToStringAlloc(&value);
        let _ = PropVariantClear(&mut value);
        let text = text.ok()?;
        let result = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const c_void));
        result
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
    }
}

/// Active playback devices, the default one marked.
pub fn output_devices() -> Result<Vec<OutputDevice>, PlatformError> {
    let enumerator = enumerator()?;
    // SAFETY: COM calls on interfaces owned by this thread.
    unsafe {
        let default = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .ok()
            .and_then(|d| device_id(&d));
        let collection = enumerator
            .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
            .map_err(|e| PlatformError::win32("EnumAudioEndpoints", e))?;
        let count = collection.GetCount().unwrap_or(0);
        let mut devices = Vec::with_capacity(count as usize);
        for i in 0..count {
            let Ok(device) = collection.Item(i) else {
                continue;
            };
            let Some(id) = device_id(&device) else {
                continue;
            };
            let name = property_string(&device, &PKEY_Device_FriendlyName)
                .unwrap_or_else(|| "Устройство вывода".to_owned());
            devices.push(OutputDevice {
                is_default: default.as_deref() == Some(id.as_str()),
                id,
                name,
            });
        }
        Ok(devices)
    }
}

// The Windows policy-config interface (see the module docs). Only
// `SetDefaultEndpoint` is called; the methods before it keep the vtable
// layout and are never used.
mod ffi {
    //! The interface keeps its own method names.
    #![allow(non_snake_case)]

    use std::ffi::c_void;

    use windows::Win32::Media::Audio::ERole;
    use windows::core::{HRESULT, IUnknown, PCWSTR, interface};

    /// SAFETY: see [`super::set_default_endpoint`].
    pub unsafe fn set_default_endpoint(
        policy: &IPolicyConfig,
        device: PCWSTR,
        role: ERole,
    ) -> windows::core::Result<()> {
        // SAFETY: forwarded from the caller.
        unsafe { policy.SetDefaultEndpoint(device, role) }.ok()
    }

    #[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    pub unsafe trait IPolicyConfig: IUnknown {
        fn GetMixFormat(&self, device: PCWSTR, format: *mut *mut c_void) -> HRESULT;
        fn GetDeviceFormat(
            &self,
            device: PCWSTR,
            default: i32,
            format: *mut *mut c_void,
        ) -> HRESULT;
        fn ResetDeviceFormat(&self, device: PCWSTR) -> HRESULT;
        fn SetDeviceFormat(
            &self,
            device: PCWSTR,
            endpoint: *const c_void,
            mix: *const c_void,
        ) -> HRESULT;
        fn GetProcessingPeriod(
            &self,
            device: PCWSTR,
            default: i32,
            a: *mut i64,
            b: *mut i64,
        ) -> HRESULT;
        fn SetProcessingPeriod(&self, device: PCWSTR, period: *const i64) -> HRESULT;
        fn GetShareMode(&self, device: PCWSTR, mode: *mut c_void) -> HRESULT;
        fn SetShareMode(&self, device: PCWSTR, mode: *const c_void) -> HRESULT;
        fn GetPropertyValue(
            &self,
            device: PCWSTR,
            fx: i32,
            key: *const c_void,
            value: *mut c_void,
        ) -> HRESULT;
        fn SetPropertyValue(
            &self,
            device: PCWSTR,
            fx: i32,
            key: *const c_void,
            value: *const c_void,
        ) -> HRESULT;
        fn SetDefaultEndpoint(&self, device: PCWSTR, role: ERole) -> HRESULT;
        fn SetEndpointVisibility(&self, device: PCWSTR, visible: i32) -> HRESULT;
    }
}
use ffi::IPolicyConfig;

/// SAFETY: COM must be initialized on this thread; `device` must point to a
/// null-terminated string that outlives the call.
unsafe fn set_default_endpoint(
    policy: &IPolicyConfig,
    device: PCWSTR,
    role: windows::Win32::Media::Audio::ERole,
) -> windows::core::Result<()> {
    // SAFETY: forwarded from the caller.
    unsafe { ffi::set_default_endpoint(policy, device, role) }
}

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Makes `id` the default playback device for every role, as the Windows
/// sound flyout does. `id` must be one of [`output_devices`].
pub fn set_default_output(id: &str) -> Result<(), PlatformError> {
    if !output_devices()?.iter().any(|d| d.id == id) {
        return Err(PlatformError::win32("SetDefaultEndpoint", "unknown device"));
    }
    let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: COM is initialized on this thread; `wide` outlives the calls.
    unsafe {
        let policy: IPolicyConfig =
            CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None::<&IUnknown>, CLSCTX_ALL)
                .map_err(|e| PlatformError::win32("CoCreateInstance(PolicyConfig)", e))?;
        for role in [eConsole, eMultimedia, eCommunications] {
            set_default_endpoint(&policy, PCWSTR(wide.as_ptr()), role)
                .map_err(|e| PlatformError::win32("SetDefaultEndpoint", e))?;
        }
    }
    Ok(())
}

/// The sessions of the default playback device.
fn sessions() -> Result<Vec<(IAudioSessionControl2, ISimpleAudioVolume)>, PlatformError> {
    let enumerator = enumerator()?;
    // SAFETY: COM calls on interfaces owned by this thread.
    unsafe {
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| PlatformError::win32("GetDefaultAudioEndpoint", e))?;
        let manager: IAudioSessionManager2 = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| PlatformError::win32("Activate(IAudioSessionManager2)", e))?;
        let list = manager
            .GetSessionEnumerator()
            .map_err(|e| PlatformError::win32("GetSessionEnumerator", e))?;
        let count = list.GetCount().unwrap_or(0);
        let mut out = Vec::new();
        for i in 0..count {
            let Ok(control) = list.GetSession(i) else {
                continue;
            };
            if control
                .GetState()
                .is_ok_and(|s| s == AudioSessionStateExpired)
            {
                continue;
            }
            let (Ok(control), Ok(volume)) = (
                control.cast::<IAudioSessionControl2>(),
                control.cast::<ISimpleAudioVolume>(),
            ) else {
                continue;
            };
            out.push((control, volume));
        }
        Ok(out)
    }
}

/// Apps with audio sessions on the default device, system sounds first.
pub fn app_volumes() -> Result<Vec<AppVolume>, PlatformError> {
    let mut apps: BTreeMap<u32, AppVolume> = BTreeMap::new();
    for (control, volume) in sessions()? {
        // SAFETY: COM calls on interfaces owned by this thread.
        let (system, pid, level, muted, active) = unsafe {
            let system = control.IsSystemSoundsSession() == windows::Win32::Foundation::S_OK;
            let pid = if system {
                0
            } else {
                control.GetProcessId().unwrap_or(0)
            };
            (
                system,
                pid,
                volume.GetMasterVolume().unwrap_or(1.0),
                volume.GetMute().map(|b| b.as_bool()).unwrap_or(false),
                control
                    .GetState()
                    .is_ok_and(|s| s == windows::Win32::Media::Audio::AudioSessionStateActive),
            )
        };
        if !system && pid == 0 {
            continue;
        }
        let entry = apps.entry(pid).or_insert_with(|| AppVolume {
            pid,
            path: if system {
                None
            } else {
                crate::taskbar::process_path(pid)
            },
            level,
            muted,
            system,
            active: false,
        });
        entry.active |= active;
    }
    Ok(apps.into_values().collect())
}

/// Sets the volume (0.0–1.0) and mute of every session of process `pid`
/// (0: system sounds).
pub fn set_app_volume(
    pid: u32,
    level: Option<f32>,
    muted: Option<bool>,
) -> Result<(), PlatformError> {
    let mut found = false;
    for (control, volume) in sessions()? {
        // SAFETY: COM calls on interfaces owned by this thread.
        unsafe {
            let system = control.IsSystemSoundsSession() == windows::Win32::Foundation::S_OK;
            let matches = if pid == 0 {
                system
            } else {
                !system && control.GetProcessId().is_ok_and(|p| p == pid)
            };
            if !matches {
                continue;
            }
            found = true;
            if let Some(level) = level {
                volume
                    .SetMasterVolume(level.clamp(0.0, 1.0), std::ptr::null())
                    .map_err(|e| PlatformError::win32("SetMasterVolume", e))?;
            }
            if let Some(muted) = muted {
                volume
                    .SetMute(muted, std::ptr::null())
                    .map_err(|e| PlatformError::win32("SetMute", e))?;
            }
        }
    }
    if found {
        Ok(())
    } else {
        Err(PlatformError::win32("ISimpleAudioVolume", "no such app"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::ComApartment;

    /// Reads only: never changes a device or a volume.
    #[test]
    #[ignore = "needs audio devices"]
    fn reads_devices_and_apps() {
        let _com = ComApartment::enter();
        let devices = output_devices().expect("devices");
        assert!(devices.iter().filter(|d| d.is_default).count() <= 1);
        let apps = app_volumes().expect("apps");
        assert!(apps.iter().all(|a| (0.0..=1.0).contains(&a.level)));
    }
}
