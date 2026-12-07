//! Standard per-user folders, resolved through the shell instead of
//! environment variables (which can be missing or redirected).

use std::path::PathBuf;

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_Programs, FOLDERID_RoamingAppData, KF_FLAG_DEFAULT,
    SHGetKnownFolderPath,
};
use windows::core::GUID;

use crate::PlatformError;

/// `%APPDATA%` — roaming settings (ARC config lives here).
pub fn roaming_app_data() -> Result<PathBuf, PlatformError> {
    known_folder(&FOLDERID_RoamingAppData)
}

/// `%LOCALAPPDATA%` — machine-local data (logs, caches).
pub fn local_app_data() -> Result<PathBuf, PlatformError> {
    known_folder(&FOLDERID_LocalAppData)
}

/// The current user's Start menu programs folder.
pub fn start_menu_programs() -> Result<PathBuf, PlatformError> {
    known_folder(&FOLDERID_Programs)
}

fn known_folder(id: &GUID) -> Result<PathBuf, PlatformError> {
    // SAFETY: `id` points to a valid KNOWNFOLDERID; no token (None) means the
    // current user. On success the shell allocates the string with the COM
    // allocator; we copy it and free it exactly once with CoTaskMemFree.
    unsafe {
        let raw =
            SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map_err(|e| PlatformError::Win32 {
                api: "SHGetKnownFolderPath",
                message: e.to_string(),
            })?;
        let path = raw.to_string();
        CoTaskMemFree(Some(raw.as_ptr().cast()));
        path.map(PathBuf::from).map_err(|e| PlatformError::Win32 {
            api: "SHGetKnownFolderPath",
            message: format!("path is not valid UTF-16: {e}"),
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn folders_exist() {
        assert!(super::roaming_app_data().expect("roaming").is_dir());
        assert!(super::local_app_data().expect("local").is_dir());
    }
}
