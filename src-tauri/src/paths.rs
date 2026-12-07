//! Where ARC keeps its files (ADR-0004).

use std::path::PathBuf;

use arc_contracts::RuntimePaths;
use arc_platform_windows::{PlatformError, known_folders};

#[derive(Debug, Clone)]
pub struct ArcPaths {
    /// `%APPDATA%\ARC\config.json`
    pub config_file: PathBuf,
    /// `%LOCALAPPDATA%\ARC\logs`
    pub log_dir: PathBuf,
    /// `%LOCALAPPDATA%\ARC\guard.json` (ARC Guard, ADR-0005)
    pub guard_file: PathBuf,
}

impl ArcPaths {
    pub fn to_contract(&self) -> RuntimePaths {
        RuntimePaths {
            config_file: self.config_file.display().to_string(),
            log_dir: self.log_dir.display().to_string(),
        }
    }
}

pub fn resolve() -> Result<ArcPaths, PlatformError> {
    let roaming = known_folders::roaming_app_data()?.join("ARC");
    let local = known_folders::local_app_data()?.join("ARC");
    Ok(ArcPaths {
        config_file: roaming.join("config.json"),
        log_dir: local.join("logs"),
        guard_file: local.join("guard.json"),
    })
}
