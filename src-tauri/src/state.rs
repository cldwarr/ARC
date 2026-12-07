//! Shared application state managed by Tauri.

use std::sync::{Mutex, MutexGuard};

use arc_contracts::{AppInfo, ArcConfig};
use arc_core::config::ConfigStore;

#[derive(Debug)]
pub struct AppState {
    pub info: AppInfo,
    config: Mutex<ArcConfig>,
    store: ConfigStore,
}

impl AppState {
    pub fn new(info: AppInfo, config: ArcConfig, store: ConfigStore) -> Self {
        Self {
            info,
            config: Mutex::new(config),
            store,
        }
    }

    /// A panic while holding the lock cannot leave `ArcConfig` half-written
    /// (all mutations replace whole values), so a poisoned lock is recovered.
    pub fn config(&self) -> MutexGuard<'_, ArcConfig> {
        self.config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn store(&self) -> &ConfigStore {
        &self.store
    }
}
