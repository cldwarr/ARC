//! Monitor geometry and DPI.

use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

use crate::{PlatformError, PxRect};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorInfo {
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

fn monitor_info(monitor: HMONITOR) -> Result<MonitorInfo, PlatformError> {
    let mut info = MONITORINFO {
        cbSize: u32::try_from(std::mem::size_of::<MONITORINFO>()).unwrap_or(u32::MAX),
        ..Default::default()
    };
    // SAFETY: `info` is a MONITORINFO with cbSize set and lives for the call.
    let ok = unsafe { GetMonitorInfoW(monitor, &mut info) };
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

    let rect = |r: windows::Win32::Foundation::RECT| PxRect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    };
    Ok(MonitorInfo {
        bounds: rect(info.rcMonitor),
        work: rect(info.rcWork),
        dpi,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn primary_monitor_has_a_sane_work_area() {
        let m = super::primary_monitor().expect("primary monitor");
        assert!(m.bounds.width() > 0 && m.bounds.height() > 0);
        assert!(m.work.width() <= m.bounds.width());
        assert!(m.work.height() <= m.bounds.height());
        assert!(m.dpi >= 96);
    }
}
