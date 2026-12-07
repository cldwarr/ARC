//! Shared application state managed by Tauri.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use arc_contracts::{AppInfo, ArcConfig};
use arc_core::config::ConfigStore;
use arc_platform_windows::worker::ShellWorker;

use crate::dock::DockRuntime;
use crate::icons::IconCache;

#[derive(Debug)]
pub struct AppState {
    pub info: AppInfo,
    /// Process start, for startup-time measurements.
    pub started: Instant,
    config: Mutex<ArcConfig>,
    store: ConfigStore,
    pub shell: Arc<ShellWorker>,
    pub icons: Arc<IconCache>,
    pub dock: Mutex<DockRuntime>,
}

impl AppState {
    pub fn new(
        info: AppInfo,
        started: Instant,
        config: ArcConfig,
        store: ConfigStore,
        shell: ShellWorker,
    ) -> Self {
        Self {
            info,
            started,
            config: Mutex::new(config),
            store,
            shell: Arc::new(shell),
            icons: Arc::new(IconCache::default()),
            dock: Mutex::new(DockRuntime::default()),
        }
    }

    /// A panic while holding the lock cannot leave `ArcConfig` half-written
    /// (all mutations replace whole values), so a poisoned lock is recovered.
    pub fn config(&self) -> MutexGuard<'_, ArcConfig> {
        self.config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn dock(&self) -> MutexGuard<'_, DockRuntime> {
        self.dock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Applies `change` to a copy of the configuration, persists it, and only
    /// then makes it current. Returns the new configuration.
    pub fn update_config(
        &self,
        change: impl FnOnce(&mut ArcConfig),
    ) -> Result<ArcConfig, arc_core::config::StoreError> {
        let mut current = self.config();
        let mut next = current.clone();
        change(&mut next);
        if next == *current {
            return Ok(next);
        }
        self.store.save(&next)?;
        *current = next.clone();
        Ok(next)
    }
}
