//! The standard Windows taskbar, as ARC Guard sees it (ADR-0005).
//!
//! - Auto-hide uses the documented `SHAppBarMessage(ABM_GETSTATE / ABM_SETSTATE)`.
//! - Hiding uses `ShowWindow(SW_HIDE)` on Explorer's taskbar windows
//!   (`Shell_TrayWnd`, `Shell_SecondaryTrayWnd`). The call is documented, but
//!   applying it to Explorer's windows is not a supported scenario: Explorer
//!   may show them again at any time (restart, display change, some shell UI).
//!
//! Nothing here kills Explorer, edits the registry or touches system files.

use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Shell::{
    ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetClassNameW, IsWindowVisible, RegisterWindowMessageW, SW_HIDE,
    SW_SHOWNOACTIVATE, ShowWindowAsync,
};
use windows::core::{PCWSTR, w};

use crate::{PlatformError, RawHwnd};

const PRIMARY_CLASS: &str = "Shell_TrayWnd";
const SECONDARY_CLASS: &str = "Shell_SecondaryTrayWnd";

fn hwnd(raw: RawHwnd) -> HWND {
    HWND(raw.0 as *mut c_void)
}

fn raw(h: HWND) -> RawHwnd {
    RawHwnd(h.0 as isize)
}

/// Explorer's primary taskbar window, if Explorer is running.
pub fn primary_window() -> Option<RawHwnd> {
    // SAFETY: static, NUL-terminated class name; no window name.
    let h = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.ok()?;
    Some(raw(h))
}

/// All of Explorer's taskbar windows: the primary one and one per secondary
/// monitor.
pub fn windows() -> Vec<RawHwnd> {
    let mut list: Vec<RawHwnd> = primary_window().into_iter().collect();
    let mut after: Option<HWND> = None;
    loop {
        // SAFETY: walks top-level windows of the secondary class; `after` is a
        // handle returned by the previous call (or None to start).
        let next =
            unsafe { FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), PCWSTR::null()) };
        match next {
            Ok(h) if !h.is_invalid() => {
                list.push(raw(h));
                after = Some(h);
            }
            _ => break,
        }
    }
    list
}

fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 64];
    // SAFETY: the buffer length passed matches the buffer.
    let len = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..usize::try_from(len).unwrap_or(0)])
}

/// Whether `raw` is one of Explorer's taskbar windows.
pub fn is_taskbar(raw: RawHwnd) -> bool {
    let name = class_name(hwnd(raw));
    name == PRIMARY_CLASS || name == SECONDARY_CLASS
}

pub fn is_visible(raw: RawHwnd) -> bool {
    // SAFETY: accepts any handle.
    unsafe { IsWindowVisible(hwnd(raw)) }.as_bool()
}

/// Shows or hides every taskbar window. Returns how many windows changed.
pub fn set_visible(visible: bool) -> usize {
    windows()
        .into_iter()
        .filter(|w| is_visible(*w) != visible)
        .map(|w| {
            // SAFETY: `w` is a top-level window of another process. The async
            // variant only posts the change, so a hung Explorer cannot block
            // ARC. SW_SHOWNOACTIVATE does not steal the focus.
            let _ = unsafe {
                ShowWindowAsync(hwnd(w), if visible { SW_SHOWNOACTIVATE } else { SW_HIDE })
            };
        })
        .count()
}

fn appbar_data(window: RawHwnd) -> APPBARDATA {
    APPBARDATA {
        cbSize: u32::try_from(std::mem::size_of::<APPBARDATA>()).unwrap_or(u32::MAX),
        hWnd: hwnd(window),
        ..Default::default()
    }
}

/// The user's "Automatically hide the taskbar" setting.
pub fn autohide() -> Result<bool, PlatformError> {
    let window =
        primary_window().ok_or_else(|| PlatformError::win32("FindWindowW", "no Shell_TrayWnd"))?;
    let mut data = appbar_data(window);
    // SAFETY: `data` is a correctly sized APPBARDATA alive for the call.
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) };
    Ok(state & ABS_AUTOHIDE as usize != 0)
}

/// Changes the "Automatically hide the taskbar" setting, as the Settings app
/// does. On Windows 7 and later the taskbar is always on top, so only the
/// auto-hide bit is passed.
pub fn set_autohide(on: bool) -> Result<(), PlatformError> {
    let window =
        primary_window().ok_or_else(|| PlatformError::win32("FindWindowW", "no Shell_TrayWnd"))?;
    let mut data = appbar_data(window);
    data.lParam = LPARAM(if on { ABS_AUTOHIDE as isize } else { 0 });
    // SAFETY: `data` is a correctly sized APPBARDATA alive for the call.
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) };
    match autohide() {
        Ok(now) if now == on => Ok(()),
        Ok(_) => Err(PlatformError::win32(
            "SHAppBarMessage(ABM_SETSTATE)",
            "the setting did not change",
        )),
        Err(err) => Err(err),
    }
}

/// The message Explorer broadcasts to top-level windows after it (re)creates
/// the taskbar.
pub fn taskbar_created_message() -> u32 {
    // SAFETY: static, NUL-terminated string.
    unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_the_taskbar_and_reads_its_state_without_changing_it() {
        let Some(primary) = super::primary_window() else {
            // No Explorer shell (e.g. a CI session): nothing to check.
            return;
        };
        assert!(super::is_taskbar(primary));
        assert!(super::windows().contains(&primary));
        super::autohide().expect("read auto-hide");
        assert!(super::taskbar_created_message() != 0);
    }
}
