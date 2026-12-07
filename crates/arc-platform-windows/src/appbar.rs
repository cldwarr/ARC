//! ARC Dock as a documented application desktop toolbar (`SHAppBarMessage`).
//!
//! Every Dock window registers as an app bar (`ABM_NEW`) to receive shell
//! notifications, most importantly "a full-screen app opened on this
//! monitor". Reserving screen space (`ABM_SETPOS`) is optional: only then do
//! maximized windows stop above the Dock. Notifications arrive as
//! [`CALLBACK_MESSAGE`] in the window procedure (see `window::watch_window`).

use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

use crate::{PlatformError, PxRect, RawHwnd};

/// Window message carrying app-bar notifications to the Dock window.
pub const CALLBACK_MESSAGE: u32 = WM_APP + 0x41;

/// `ABN_*` codes in `wParam` of [`CALLBACK_MESSAGE`].
pub const ABN_STATECHANGE: usize = 0;
pub const ABN_POSCHANGED: usize = 1;
pub const ABN_FULLSCREENAPP: usize = 2;

fn data(raw: RawHwnd) -> APPBARDATA {
    APPBARDATA {
        cbSize: u32::try_from(std::mem::size_of::<APPBARDATA>()).unwrap_or(u32::MAX),
        hWnd: HWND(raw.0 as *mut c_void),
        uCallbackMessage: CALLBACK_MESSAGE,
        uEdge: ABE_BOTTOM,
        ..Default::default()
    }
}

/// Registers `raw` as an app bar without reserving space.
pub fn register(raw: RawHwnd) -> Result<(), PlatformError> {
    let mut d = data(raw);
    // SAFETY: `d` is a correctly sized APPBARDATA alive for the call.
    let ok = unsafe { SHAppBarMessage(ABM_NEW, &mut d) };
    if ok == 0 {
        // Already registered is reported as failure too; both are fine.
        tracing::debug!("ABM_NEW returned FALSE (already registered?)");
    }
    Ok(())
}

/// Unregisters the app bar and gives reserved space back. Safe to call for a
/// window that is not registered.
pub fn remove(raw: RawHwnd) {
    let mut d = data(raw);
    // SAFETY: `d` is a correctly sized APPBARDATA alive for the call.
    unsafe { SHAppBarMessage(ABM_REMOVE, &mut d) };
}

/// Reserves a strip `height` pixels tall at the bottom of `monitor`. The
/// shell may move the strip (e.g. above a visible Windows taskbar); the
/// granted rectangle is returned.
///
/// When the shell proposes exactly `current` (what was granted before),
/// nothing is set: every `ABM_SETPOS` notifies all other app bars, and two
/// Docks re-reserving on each other's notification would never stop.
pub fn reserve_bottom(
    raw: RawHwnd,
    monitor: PxRect,
    height: i32,
    current: Option<PxRect>,
) -> Result<PxRect, PlatformError> {
    let mut d = data(raw);
    d.rc = RECT {
        left: monitor.left,
        top: monitor.bottom - height,
        right: monitor.right,
        bottom: monitor.bottom,
    };
    // SAFETY: `d` is a correctly sized APPBARDATA alive for each call.
    unsafe {
        SHAppBarMessage(ABM_QUERYPOS, &mut d);
        // QUERYPOS may move the bottom edge up; keep the requested height.
        d.rc.top = d.rc.bottom - height;
        let proposed = PxRect {
            left: d.rc.left,
            top: d.rc.top,
            right: d.rc.right,
            bottom: d.rc.bottom,
        };
        if current == Some(proposed) {
            return Ok(proposed);
        }
        if SHAppBarMessage(ABM_SETPOS, &mut d) == 0 {
            return Err(PlatformError::win32(
                "SHAppBarMessage(ABM_SETPOS)",
                "returned FALSE",
            ));
        }
    }
    Ok(PxRect {
        left: d.rc.left,
        top: d.rc.top,
        right: d.rc.right,
        bottom: d.rc.bottom,
    })
}
