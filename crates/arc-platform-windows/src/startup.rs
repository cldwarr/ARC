//! Per-user start-up and Start menu entries ARC creates on request.
//!
//! - Autostart: a value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`,
//!   the documented per-user start-up list (no administrator rights, removed
//!   by deleting the value). Windows may still disable it in Settings → Apps →
//!   Startup; ARC does not override that choice.
//! - Shortcuts: `.lnk` files written with `IShellLinkW` (COM must be
//!   initialized on the calling thread).

use std::path::Path;

use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface, PCWSTR};

use crate::PlatformError;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// The command registered to start with Windows under `name`, if any.
pub fn autostart_command(name: &str) -> Result<Option<String>, PlatformError> {
    read_string(RUN_KEY, name)
}

/// Registers (`Some`) or removes (`None`) the start-up command `name`.
pub fn set_autostart(name: &str, command: Option<&str>) -> Result<(), PlatformError> {
    write_string(RUN_KEY, name, command)
}

fn read_string(key: &str, name: &str) -> Result<Option<String>, PlatformError> {
    let key = HSTRING::from(key);
    let value = HSTRING::from(name);
    let mut size: u32 = 0;
    // SAFETY: first call asks for the size only (null data pointer).
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            &value,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    status
        .ok()
        .map_err(|e| PlatformError::win32("RegGetValueW", e))?;
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    // SAFETY: `buf` holds `size` bytes, announced in `size`.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            &value,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .ok()
    .map_err(|e| PlatformError::win32("RegGetValueW", e))?;
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Ok(Some(String::from_utf16_lossy(&buf[..len])))
}

fn write_string(key: &str, name: &str, command: Option<&str>) -> Result<(), PlatformError> {
    let key = HSTRING::from(key);
    let value = HSTRING::from(name);
    match command {
        Some(command) => {
            let data: Vec<u16> = command.encode_utf16().chain(Some(0)).collect();
            let bytes = u32::try_from(data.len() * 2)
                .map_err(|_| PlatformError::win32("RegSetKeyValueW", "command too long"))?;
            // SAFETY: `data` is a NUL-terminated UTF-16 string of `bytes` bytes.
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    &key,
                    &value,
                    REG_SZ.0,
                    Some(data.as_ptr().cast()),
                    bytes,
                )
            }
            .ok()
            .map_err(|e| PlatformError::win32("RegSetKeyValueW", e))
        }
        None => {
            // SAFETY: plain strings; deleting a missing value is reported and ignored.
            let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &value) };
            if status == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            status
                .ok()
                .map_err(|e| PlatformError::win32("RegDeleteKeyValueW", e))
        }
    }
}

/// Writes a shortcut at `link` that starts `target` with `arguments`.
/// Overwrites an existing shortcut. COM must be initialized on this thread.
pub fn write_shortcut(
    link: &Path,
    target: &Path,
    arguments: &str,
    description: &str,
) -> Result<(), PlatformError> {
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent).map_err(|e| PlatformError::win32("CreateDirectory", e))?;
    }
    // SAFETY: COM objects are used through their interfaces only; every
    // string is an HSTRING alive for its call.
    unsafe {
        let shell_link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| PlatformError::win32("CoCreateInstance(ShellLink)", e))?;
        shell_link
            .SetPath(&HSTRING::from(target.as_os_str()))
            .map_err(|e| PlatformError::win32("IShellLinkW::SetPath", e))?;
        shell_link
            .SetArguments(&HSTRING::from(arguments))
            .map_err(|e| PlatformError::win32("IShellLinkW::SetArguments", e))?;
        shell_link
            .SetDescription(&HSTRING::from(description))
            .map_err(|e| PlatformError::win32("IShellLinkW::SetDescription", e))?;
        shell_link
            .SetIconLocation(&HSTRING::from(target.as_os_str()), 0)
            .map_err(|e| PlatformError::win32("IShellLinkW::SetIconLocation", e))?;
        let file: IPersistFile = shell_link
            .cast()
            .map_err(|e| PlatformError::win32("IPersistFile", e))?;
        file.Save(PCWSTR(HSTRING::from(link.as_os_str()).as_ptr()), true)
            .map_err(|e| PlatformError::win32("IPersistFile::Save", e))
    }
}

/// What a shortcut (`.lnk`) starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutTarget {
    /// The file the shortcut starts; empty for shell items (Store apps,
    /// advertised MSI shortcuts) that have no file path.
    pub path: String,
    pub arguments: String,
}

/// Reads the target of the shortcut at `link`. Initializes COM on the
/// calling thread if needed (apartment-threaded is fine for `ShellLink`).
pub fn read_shortcut(link: &Path) -> Result<ShortcutTarget, PlatformError> {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, STGM_READ};
    // SAFETY: COM is initialized (or already was) on this thread; the COM
    // objects are used through their interfaces only; buffers outlive the
    // calls that fill them.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let shell_link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| PlatformError::win32("CoCreateInstance(ShellLink)", e))?;
        let file: IPersistFile = shell_link
            .cast()
            .map_err(|e| PlatformError::win32("IPersistFile", e))?;
        file.Load(&HSTRING::from(link.as_os_str()), STGM_READ)
            .map_err(|e| PlatformError::win32("IPersistFile::Load", e))?;
        let mut path = vec![0u16; 1024];
        // A shortcut to a shell item has no path: that is not an error.
        let _ = shell_link.GetPath(&mut path, std::ptr::null_mut(), 0);
        let mut arguments = vec![0u16; 1024];
        let _ = shell_link.GetArguments(&mut arguments);
        let text = |buf: &[u16]| {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..end])
        };
        Ok(ShortcutTarget {
            path: text(&path),
            arguments: text(&arguments),
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn string_values_round_trip_under_a_test_key() {
        // Never the real Run key: tests must not change what starts with Windows.
        let key = r"Software\ARC\Tests";
        let name = "autostart";
        let command = "\"C:\\ARC\\arc.exe\"";
        super::write_string(key, name, Some(command)).expect("set");
        assert_eq!(
            super::read_string(key, name).expect("get").as_deref(),
            Some(command)
        );
        super::write_string(key, name, None).expect("remove");
        assert_eq!(super::read_string(key, name).expect("get"), None);
        super::write_string(key, name, None).expect("removing twice is fine");
        // Leave no empty keys behind (the parent only if nothing else uses it).
        use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyW};
        // SAFETY: plain strings; deleting a key with subkeys fails harmlessly.
        unsafe {
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, windows::core::w!(r"Software\ARC\Tests"));
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, windows::core::w!(r"Software\ARC"));
        }
    }

    #[test]
    fn writes_a_shortcut() {
        let _com = crate::worker::ComApartment::enter();
        let dir = std::env::temp_dir().join("arc-shortcut-test");
        let link = dir.join("test.lnk");
        let target = std::env::current_exe().expect("exe");
        super::write_shortcut(&link, &target, "--restore-taskbar", "test").expect("write");
        assert!(link.is_file());
        let _ = std::fs::remove_dir_all(dir);
    }
}
