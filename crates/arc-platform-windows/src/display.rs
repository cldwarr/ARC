//! Monitor geometry and DPI.

use windows::Win32::Foundation::{LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MONITORINFOEXW, MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows::core::BOOL;

use crate::{PlatformError, PxRect, RawHwnd};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorInfo {
    /// GDI device name, e.g. `\\.\DISPLAY1`. Stable while the monitor stays
    /// connected to the same output.
    pub device: String,
    pub primary: bool,
    pub bounds: PxRect,
    /// Monitor area minus app bars (the Windows taskbar included).
    pub work: PxRect,
    /// Effective DPI; 96 = 100 %.
    pub dpi: u32,
}

impl MonitorInfo {
    pub fn scale(&self) -> f64 {
        f64::from(self.dpi) / 96.0
    }
}

/// The primary monitor (the one containing the virtual-screen origin).
pub fn primary_monitor() -> Result<MonitorInfo, PlatformError> {
    // SAFETY: MonitorFromPoint has no pointer arguments; with
    // MONITOR_DEFAULTTOPRIMARY it always returns a valid monitor handle.
    let monitor = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    monitor_info(monitor)
}

/// The monitor that contains most of `raw` (or the nearest one).
pub fn monitor_of_window(raw: RawHwnd) -> Result<MonitorInfo, PlatformError> {
    // SAFETY: MonitorFromWindow accepts any handle; with DEFAULTTONEAREST it
    // always returns a monitor.
    let monitor = unsafe {
        MonitorFromWindow(
            windows::Win32::Foundation::HWND(raw.0 as *mut std::ffi::c_void),
            MONITOR_DEFAULTTONEAREST,
        )
    };
    monitor_info(monitor)
}

/// All monitors attached to the desktop, primary first.
pub fn monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        // SAFETY: `data` is the address of the Vec passed below, alive for
        // the whole EnumDisplayMonitors call.
        let handles = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
        handles.push(monitor);
        BOOL(1)
    }

    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback only pushes into `handles`, which outlives the call.
    let ok = unsafe {
        EnumDisplayMonitors(None, None, Some(collect), LPARAM(&raw mut handles as isize))
    };
    if !ok.as_bool() {
        tracing::warn!("EnumDisplayMonitors failed");
    }
    let mut list: Vec<MonitorInfo> = handles
        .into_iter()
        .filter_map(|m| match monitor_info(m) {
            Ok(info) => Some(info),
            Err(err) => {
                tracing::warn!(error = %err, "skipping a monitor");
                None
            }
        })
        .collect();
    list.sort_by_key(|m| (!m.primary, m.bounds.left, m.bounds.top));
    list
}

fn monitor_info(monitor: HMONITOR) -> Result<MonitorInfo, PlatformError> {
    let mut info = MONITORINFOEXW {
        monitorInfo: MONITORINFO {
            cbSize: u32::try_from(std::mem::size_of::<MONITORINFOEXW>()).unwrap_or(u32::MAX),
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: `info` is a MONITORINFOEXW whose cbSize announces the extended
    // structure; it lives for the call.
    let ok = unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()) };
    if !ok.as_bool() {
        return Err(PlatformError::win32(
            "GetMonitorInfoW",
            windows::core::Error::from_thread(),
        ));
    }

    let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
    // SAFETY: both out-pointers are valid u32s for the duration of the call.
    let dpi = match unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }
    {
        Ok(()) => dpi_x,
        Err(err) => {
            tracing::warn!(error = %err, "GetDpiForMonitor failed, assuming 96 DPI");
            96
        }
    };

    let rect = |r: RECT| PxRect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    };
    let len = info
        .szDevice
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(info.szDevice.len());
    Ok(MonitorInfo {
        device: String::from_utf16_lossy(&info.szDevice[..len]),
        primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        bounds: rect(info.monitorInfo.rcMonitor),
        work: rect(info.monitorInfo.rcWork),
        dpi,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn primary_monitor_has_a_sane_work_area() {
        let m = super::primary_monitor().expect("primary monitor");
        assert!(m.primary);
        assert!(!m.device.is_empty());
        assert!(m.bounds.width() > 0 && m.bounds.height() > 0);
        assert!(m.work.width() <= m.bounds.width());
        assert!(m.work.height() <= m.bounds.height());
        assert!(m.dpi >= 96);
    }

    #[test]
    fn monitors_list_the_primary_first() {
        let all = super::monitors();
        assert!(!all.is_empty());
        assert!(all[0].primary);
        assert_eq!(all.iter().filter(|m| m.primary).count(), 1);
    }
}
