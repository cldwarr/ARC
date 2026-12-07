//! Durable configuration storage.
//!
//! Guarantees (ADR-0004):
//! - writes are atomic: data goes to `config.json.tmp`, is flushed, then renamed
//!   over `config.json`;
//! - the previous valid file is kept as `config.json.bak`;
//! - a file that cannot be loaded is never deleted: it is renamed to
//!   `config.corrupt-<unix-seconds>.json` for diagnostics, then the backup or the
//!   defaults are used;
//! - loading never fails — ARC always starts with a usable configuration.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use arc_contracts::ArcConfig;

use super::migrate::{MigrationError, migrate_to_current};
use super::validate::{Correction, validate};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("I/O error on {path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("could not serialize configuration: {0}")]
    Serialize(#[from] serde_json::Error),
}

/// Where the loaded configuration came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadSource {
    /// `config.json` was valid.
    Primary,
    /// `config.json` was unusable; `config.json.bak` was used.
    Backup,
    /// No usable file existed; defaults were written.
    Defaults,
}

#[derive(Debug)]
pub struct LoadOutcome {
    pub config: ArcConfig,
    pub source: LoadSource,
    /// Out-of-range values that were clamped.
    pub corrections: Vec<Correction>,
    /// Schema migrations were applied.
    pub migrated: bool,
    /// Path the unusable primary file was moved to, if any.
    pub quarantined: Option<PathBuf>,
    /// Why the primary file could not be used, if it existed.
    pub primary_error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    /// `path` is the full path to `config.json`. Its directory is created on save.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn sibling(&self, suffix: &str) -> PathBuf {
        let mut name = self
            .path
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_else(|| "config.json".into());
        name.push(suffix);
        self.path.with_file_name(name)
    }

    pub fn backup_path(&self) -> PathBuf {
        self.sibling(".bak")
    }

    fn temp_path(&self) -> PathBuf {
        self.sibling(".tmp")
    }

    /// Loads the configuration, recovering from missing or damaged files.
    /// Persists the result when it differs from what is on disk.
    pub fn load(&self) -> Result<LoadOutcome, StoreError> {
        let mut quarantined = None;
        let mut primary_error = None;

        let (mut config, source, migrated) = match read_config(&self.path) {
            Ok(Some((config, migrated))) => (config, LoadSource::Primary, migrated),
            Ok(None) => self.backup_or_defaults(),
            Err(err) => {
                tracing::warn!(path = %self.path.display(), error = %err, "configuration unusable");
                primary_error = Some(err.to_string());
                quarantined = Some(self.quarantine()?);
                self.backup_or_defaults()
            }
        };

        let corrections = validate(&mut config);
        for c in &corrections {
            tracing::warn!(field = c.field, reason = %c.reason, "configuration value corrected");
        }

        if source != LoadSource::Primary || migrated || !corrections.is_empty() {
            self.save(&config)?;
        }

        Ok(LoadOutcome {
            config,
            source,
            corrections,
            migrated,
            quarantined,
            primary_error,
        })
    }

    fn backup_or_defaults(&self) -> (ArcConfig, LoadSource, bool) {
        match read_config(&self.backup_path()) {
            Ok(Some((config, migrated))) => (config, LoadSource::Backup, migrated),
            Ok(None) => (ArcConfig::default(), LoadSource::Defaults, false),
            Err(err) => {
                tracing::warn!(error = %err, "backup configuration unusable, using defaults");
                (ArcConfig::default(), LoadSource::Defaults, false)
            }
        }
    }

    fn quarantine(&self) -> Result<PathBuf, StoreError> {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let target = self
            .path
            .with_file_name(format!("config.corrupt-{secs}.json"));
        fs::rename(&self.path, &target).map_err(|source| io_err(&self.path, source))?;
        Ok(target)
    }

    /// Atomically replaces `config.json`, keeping the previous file as `.bak`.
    pub fn save(&self, config: &ArcConfig) -> Result<(), StoreError> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(|source| io_err(dir, source))?;
        }

        let bytes = serde_json::to_vec_pretty(config)?;
        let tmp = self.temp_path();
        {
            let mut file = fs::File::create(&tmp).map_err(|source| io_err(&tmp, source))?;
            file.write_all(&bytes)
                .map_err(|source| io_err(&tmp, source))?;
            file.write_all(b"\n")
                .map_err(|source| io_err(&tmp, source))?;
            file.sync_all().map_err(|source| io_err(&tmp, source))?;
        }

        if self.path.exists() {
            let bak = self.backup_path();
            fs::copy(&self.path, &bak).map_err(|source| io_err(&bak, source))?;
        }

        fs::rename(&tmp, &self.path).map_err(|source| io_err(&self.path, source))?;
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
enum ReadError {
    #[error("cannot read file: {0}")]
    Io(#[from] io::Error),
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Migration(#[from] MigrationError),
}

/// `Ok(None)` when the file does not exist.
fn read_config(path: &Path) -> Result<Option<(ArcConfig, bool)>, ReadError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    let doc: serde_json::Value = serde_json::from_str(&text)?;
    Ok(Some(migrate_to_current(doc)?))
}

fn io_err(path: &Path, source: io::Error) -> StoreError {
    StoreError::Io {
        path: path.to_path_buf(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_contracts::ThemePreference;

    fn store() -> (tempfile::TempDir, ConfigStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("ARC").join("config.json"));
        (dir, store)
    }

    fn corrupt_files(store: &ConfigStore) -> Vec<PathBuf> {
        fs::read_dir(store.path().parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("config.corrupt-")
            })
            .collect()
    }

    #[test]
    fn first_run_writes_defaults() {
        let (_dir, store) = store();
        let outcome = store.load().unwrap();
        assert_eq!(outcome.source, LoadSource::Defaults);
        assert_eq!(outcome.config, ArcConfig::default());
        assert!(store.path().exists());
    }

    #[test]
    fn saved_config_is_loaded_back() {
        let (_dir, store) = store();
        let mut config = ArcConfig::default();
        config.appearance.theme = ThemePreference::Dark;
        store.save(&config).unwrap();

        let outcome = store.load().unwrap();
        assert_eq!(outcome.source, LoadSource::Primary);
        assert_eq!(outcome.config.appearance.theme, ThemePreference::Dark);
    }

    #[test]
    fn second_save_keeps_previous_file_as_backup() {
        let (_dir, store) = store();
        store.save(&ArcConfig::default()).unwrap();
        let mut changed = ArcConfig::default();
        changed.appearance.theme = ThemePreference::Light;
        store.save(&changed).unwrap();

        let backup: ArcConfig =
            serde_json::from_str(&fs::read_to_string(store.backup_path()).unwrap()).unwrap();
        assert_eq!(backup, ArcConfig::default());
        assert!(!store.temp_path().exists());
    }

    #[test]
    fn corrupt_primary_falls_back_to_backup_and_is_quarantined() {
        let (_dir, store) = store();
        let mut good = ArcConfig::default();
        good.appearance.theme = ThemePreference::Dark;
        store.save(&good).unwrap();
        store.save(&good).unwrap(); // now .bak holds `good` too
        fs::write(store.path(), "{ this is not json").unwrap();

        let outcome = store.load().unwrap();

        assert_eq!(outcome.source, LoadSource::Backup);
        assert_eq!(outcome.config.appearance.theme, ThemePreference::Dark);
        assert!(outcome.primary_error.is_some());
        let quarantined = outcome.quarantined.unwrap();
        assert_eq!(
            fs::read_to_string(quarantined).unwrap(),
            "{ this is not json"
        );
        assert_eq!(corrupt_files(&store).len(), 1);
        // primary is valid again
        assert_eq!(store.load().unwrap().source, LoadSource::Primary);
    }

    #[test]
    fn corrupt_primary_without_backup_uses_defaults() {
        let (_dir, store) = store();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(store.path(), "[]").unwrap();

        let outcome = store.load().unwrap();
        assert_eq!(outcome.source, LoadSource::Defaults);
        assert_eq!(outcome.config, ArcConfig::default());
        assert_eq!(corrupt_files(&store).len(), 1);
    }

    #[test]
    fn config_from_newer_arc_is_preserved_not_overwritten() {
        let (_dir, store) = store();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(store.path(), r#"{"schemaVersion": 42}"#).unwrap();

        let outcome = store.load().unwrap();
        assert_eq!(outcome.source, LoadSource::Defaults);
        let kept = fs::read_to_string(outcome.quarantined.unwrap()).unwrap();
        assert_eq!(kept, r#"{"schemaVersion": 42}"#);
    }

    #[test]
    fn out_of_range_values_are_corrected_and_persisted() {
        let (_dir, store) = store();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(
            store.path(),
            r#"{"schemaVersion":1,"dock":{"iconSize":1000}}"#,
        )
        .unwrap();

        let outcome = store.load().unwrap();
        assert_eq!(outcome.config.dock.icon_size, 48);
        assert_eq!(outcome.corrections.len(), 1);
        let on_disk: ArcConfig =
            serde_json::from_str(&fs::read_to_string(store.path()).unwrap()).unwrap();
        assert_eq!(on_disk.dock.icon_size, 48);
    }
}
