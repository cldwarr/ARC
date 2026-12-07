//! System load for the System Monitor widget: CPU (`GetSystemTimes`),
//! memory (`GlobalMemoryStatusEx`) and GPU (PDH `GPU Engine` counters, the
//! same source Task Manager uses). Windows has no change notification for
//! load, so the caller samples periodically (ARCHITECTURE §5.2).
//!
//! Temperatures are not read: Windows exposes them only through vendor
//! drivers or WMI classes that need administrator rights (known
//! limitations).

use std::collections::HashMap;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::{PCWSTR, w};

use crate::PlatformError;

/// Cumulative processor times in 100 ns units (all processors).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CpuTimes {
    pub idle: u64,
    /// Includes idle time, as `GetSystemTimes` reports it.
    pub kernel: u64,
    pub user: u64,
}

/// Load between two samples, 0–100. `None` when no time passed.
pub fn cpu_percent(before: CpuTimes, after: CpuTimes) -> Option<f32> {
    let idle = after.idle.checked_sub(before.idle)?;
    let kernel = after.kernel.checked_sub(before.kernel)?;
    let user = after.user.checked_sub(before.user)?;
    let total = kernel.checked_add(user)?;
    if total == 0 {
        return None;
    }
    let busy = total.saturating_sub(idle);
    Some(((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32)
}

fn ticks(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

pub fn cpu_times() -> Result<CpuTimes, PlatformError> {
    let (mut idle, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: three valid out-pointers to FILETIME values on the stack.
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }
        .map_err(|e| PlatformError::win32("GetSystemTimes", e))?;
    Ok(CpuTimes {
        idle: ticks(idle),
        kernel: ticks(kernel),
        user: ticks(user),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    pub load_percent: u32,
    pub total_bytes: u64,
    pub available_bytes: u64,
}

pub fn memory() -> Result<Memory, PlatformError> {
    let mut status = MEMORYSTATUSEX {
        dwLength: u32::try_from(std::mem::size_of::<MEMORYSTATUSEX>()).unwrap_or(u32::MAX),
        ..Default::default()
    };
    // SAFETY: `status` is a valid MEMORYSTATUSEX with dwLength set.
    unsafe { GlobalMemoryStatusEx(&mut status) }
        .map_err(|e| PlatformError::win32("GlobalMemoryStatusEx", e))?;
    Ok(Memory {
        load_percent: status.dwMemoryLoad,
        total_bytes: status.ullTotalPhys,
        available_bytes: status.ullAvailPhys,
    })
}

/// The engine part of a `GPU Engine` instance name, without the process:
/// `pid_1234_luid_0x0_0x1_phys_0_eng_3_engtype_3D` → `luid_0x0_0x1_phys_0_eng_3_engtype_3D`.
pub fn gpu_engine_key(instance: &str) -> &str {
    instance.find("luid_").map_or(instance, |i| &instance[i..])
}

/// GPU load like Task Manager shows it: per engine, the sum over processes;
/// then the busiest engine. `None` without instances.
pub fn gpu_percent<'a>(samples: impl IntoIterator<Item = (&'a str, f64)>) -> Option<f32> {
    let mut engines: HashMap<&str, f64> = HashMap::new();
    for (instance, value) in samples {
        if value.is_finite() {
            *engines.entry(gpu_engine_key(instance)).or_default() += value.max(0.0);
        }
    }
    engines
        .values()
        .copied()
        .reduce(f64::max)
        .map(|v| v.clamp(0.0, 100.0) as f32)
}

const PDH_OK: u32 = 0;

fn pdh(api: &'static str, status: u32) -> Result<(), PlatformError> {
    if status == PDH_OK {
        Ok(())
    } else {
        Err(PlatformError::Win32 {
            api,
            message: format!("PDH status 0x{status:08X}"),
        })
    }
}

/// An open PDH query on `\GPU Engine(*)\Utilization Percentage`. Rates need
/// two collections, so the first [`GpuCounters::sample`] returns `None`.
#[derive(Debug)]
pub struct GpuCounters {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    primed: bool,
}

// SAFETY: PDH query handles are not tied to the creating thread; the
// struct is only used by one thread at a time (`&mut self`).
unsafe impl Send for GpuCounters {}

impl GpuCounters {
    pub fn open() -> Result<Self, PlatformError> {
        let mut query = PDH_HQUERY::default();
        let mut counter = PDH_HCOUNTER::default();
        // SAFETY: valid out-pointers; the counter path is a static wide string.
        unsafe {
            pdh(
                "PdhOpenQueryW",
                PdhOpenQueryW(PCWSTR::null(), 0, &mut query),
            )?;
            let added = PdhAddEnglishCounterW(
                query,
                w!("\\GPU Engine(*)\\Utilization Percentage"),
                0,
                &mut counter,
            );
            if added != PDH_OK {
                let _ = PdhCloseQuery(query);
                pdh("PdhAddEnglishCounterW", added)?;
            }
        }
        Ok(Self {
            query,
            counter,
            primed: false,
        })
    }

    pub fn sample(&mut self) -> Result<Option<f32>, PlatformError> {
        // SAFETY: `query` is open until drop.
        pdh("PdhCollectQueryData", unsafe {
            PdhCollectQueryData(self.query)
        })?;
        if !self.primed {
            self.primed = true;
            return Ok(None);
        }
        let mut bytes = 0u32;
        let mut count = 0u32;
        // SAFETY: first call asks for the buffer size (no buffer).
        let status = unsafe {
            PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None)
        };
        if status != PDH_MORE_DATA {
            // No GPU engine instances (no GPU, or counters disabled).
            return Ok(None);
        }
        // u64 storage keeps the items aligned; names follow the items.
        let mut buffer = vec![0u64; (bytes as usize).div_ceil(8) + 1];
        let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        // SAFETY: the buffer holds at least `bytes` bytes, aligned for the items.
        pdh("PdhGetFormattedCounterArrayW", unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                Some(items),
            )
        })?;
        let mut samples = Vec::with_capacity(count as usize);
        for i in 0..count as usize {
            // SAFETY: PDH wrote `count` items; each name points into `buffer`,
            // which outlives this loop. CStatus 0 means the value is valid.
            let (name, value) = unsafe {
                let item = &*items.add(i);
                if item.FmtValue.CStatus != PDH_OK {
                    continue;
                }
                (
                    item.szName.to_string().unwrap_or_default(),
                    item.FmtValue.Anonymous.doubleValue,
                )
            };
            samples.push((name, value));
        }
        Ok(gpu_percent(samples.iter().map(|(n, v)| (n.as_str(), *v))))
    }
}

impl Drop for GpuCounters {
    fn drop(&mut self) {
        // SAFETY: closes the query opened in `open` exactly once.
        let _ = unsafe { PdhCloseQuery(self.query) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_percent_from_deltas() {
        let a = CpuTimes {
            idle: 1000,
            kernel: 2000,
            user: 1000,
        };
        // 100 ticks passed in total, 25 of them idle → 75 %.
        let b = CpuTimes {
            idle: 1025,
            kernel: 2060,
            user: 1040,
        };
        assert_eq!(cpu_percent(a, b), Some(75.0));
        assert_eq!(cpu_percent(a, a), None);
        assert_eq!(cpu_percent(b, a), None, "counters never go back");
    }

    #[test]
    fn gpu_sums_processes_per_engine_and_takes_the_busiest() {
        let samples = [
            ("pid_10_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 20.0),
            ("pid_11_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 15.0),
            ("pid_10_luid_0x0_0x1_phys_0_eng_3_engtype_VideoDecode", 30.0),
            ("pid_12_luid_0x0_0x1_phys_0_eng_4_engtype_Copy", f64::NAN),
        ];
        assert_eq!(gpu_percent(samples), Some(35.0));
        assert_eq!(gpu_percent([]), None);
        assert_eq!(gpu_percent([("pid_1_luid_x_eng_0", 180.0)]), Some(100.0));
    }
}
