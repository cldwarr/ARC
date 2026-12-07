//! Interpretation of the raw Windows version (ADR-0010). The raw numbers come
//! from `arc-platform-windows`; this module only classifies them, so the rules
//! are unit-tested without Windows.

use arc_contracts::{OsFamily, OsInfo};

/// First Windows 11 build. Windows 11 still reports major version 10.
pub const WINDOWS_11_FIRST_BUILD: u32 = 22_000;
/// Minimum supported Windows 11: 22H2.
pub const WINDOWS_11_MIN_BUILD: u32 = 22_621;
/// Minimum supported Windows 10: 22H2.
pub const WINDOWS_10_MIN_BUILD: u32 = 19_045;
/// First Windows 10 build.
pub const WINDOWS_10_FIRST_BUILD: u32 = 10_240;

/// Classifies by build number, never by product name: on Windows 11 the
/// registry `ProductName` can still say "Windows 10".
pub fn classify(major: u32, minor: u32, build: u32) -> OsInfo {
    let (family, supported) = match (major, build) {
        (10, b) if b >= WINDOWS_11_FIRST_BUILD => (OsFamily::Windows11, b >= WINDOWS_11_MIN_BUILD),
        (10, b) if b >= WINDOWS_10_FIRST_BUILD => (OsFamily::Windows10, b >= WINDOWS_10_MIN_BUILD),
        _ => (OsFamily::Unknown, false),
    };
    OsInfo {
        family,
        major,
        minor,
        build,
        supported,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn developer_machine_build_is_supported_windows_11() {
        let os = classify(10, 0, 26_300);
        assert_eq!(os.family, OsFamily::Windows11);
        assert!(os.supported);
    }

    #[test]
    fn windows_11_21h2_is_detected_but_unsupported() {
        let os = classify(10, 0, 22_000);
        assert_eq!(os.family, OsFamily::Windows11);
        assert!(!os.supported);
    }

    #[test]
    fn windows_10_22h2_is_supported() {
        let os = classify(10, 0, 19_045);
        assert_eq!(os.family, OsFamily::Windows10);
        assert!(os.supported);
    }

    #[test]
    fn older_windows_10_is_unsupported() {
        assert!(!classify(10, 0, 19_044).supported);
    }

    #[test]
    fn windows_8_is_unknown() {
        assert_eq!(classify(6, 3, 9_600).family, OsFamily::Unknown);
    }
}
