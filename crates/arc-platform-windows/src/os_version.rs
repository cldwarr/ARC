//! Raw Windows version numbers.

use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

use crate::PlatformError;

/// Major, minor and build number of the running Windows.
///
/// Uses `RtlGetVersion`, which, unlike `GetVersionEx`, is not affected by
/// application compatibility shims and reports the real build.
pub fn raw_version() -> Result<(u32, u32, u32), PlatformError> {
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: u32::try_from(std::mem::size_of::<OSVERSIONINFOW>())
            .unwrap_or(u32::MAX),
        ..Default::default()
    };
    // SAFETY: `info` is a properly sized, initialized OSVERSIONINFOW with
    // dwOSVersionInfoSize set, as RtlGetVersion requires. The pointer is valid
    // for the duration of the call.
    let status = unsafe { RtlGetVersion(&mut info) };
    status.ok().map_err(|e| PlatformError::Win32 {
        api: "RtlGetVersion",
        message: e.to_string(),
    })?;
    Ok((info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber))
}

#[cfg(test)]
mod tests {
    #[test]
    fn reports_windows_10_kernel_family() {
        let (major, _, build) = super::raw_version().expect("RtlGetVersion");
        assert_eq!(major, 10, "Windows 10 and 11 both report major version 10");
        assert!(build >= 10_240);
    }
}
