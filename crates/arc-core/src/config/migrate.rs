//! Schema migrations operate on raw JSON so that old layouts can be reshaped
//! before they are deserialized into the current [`ArcConfig`].
//!
//! To add a migration: bump `CONFIG_SCHEMA_VERSION` in `arc-contracts`, append a
//! `fn vN_to_vN1(&mut Value)` to [`MIGRATIONS`], and add a fixture test.

use arc_contracts::{ArcConfig, CONFIG_SCHEMA_VERSION};
use serde_json::Value;

type Migration = fn(&mut serde_json::Map<String, Value>);

/// `MIGRATIONS[i]` upgrades schema version `i + 1` to `i + 2`.
/// Empty while only schema v1 exists.
const MIGRATIONS: &[Migration] = &[];

#[derive(Debug, thiserror::Error)]
pub enum MigrationError {
    #[error("configuration root is not a JSON object")]
    NotAnObject,
    #[error("schemaVersion is missing or not a positive integer")]
    InvalidVersion,
    #[error("configuration was written by a newer ARC (schema {found}, supported {supported})")]
    FromTheFuture { found: u64, supported: u32 },
    #[error("configuration does not match the schema: {0}")]
    Schema(#[from] serde_json::Error),
}

/// Upgrades a parsed configuration document to the current schema and
/// deserializes it. Returns the config and whether any migration ran.
pub fn migrate_to_current(mut doc: Value) -> Result<(ArcConfig, bool), MigrationError> {
    let map = doc.as_object_mut().ok_or(MigrationError::NotAnObject)?;
    let found = map
        .get("schemaVersion")
        .and_then(Value::as_u64)
        .filter(|v| *v >= 1)
        .ok_or(MigrationError::InvalidVersion)?;

    let current = u64::from(CONFIG_SCHEMA_VERSION);
    if found > current {
        return Err(MigrationError::FromTheFuture {
            found,
            supported: CONFIG_SCHEMA_VERSION,
        });
    }

    let mut version = found;
    while version < current {
        // `version` is in 1..current, so the index is always in bounds as long
        // as MIGRATIONS has exactly CONFIG_SCHEMA_VERSION - 1 entries (tested).
        let index = usize::try_from(version - 1).map_err(|_| MigrationError::InvalidVersion)?;
        let step = MIGRATIONS
            .get(index)
            .ok_or(MigrationError::InvalidVersion)?;
        step(map);
        version += 1;
        map.insert("schemaVersion".into(), Value::from(version));
    }

    let config = serde_json::from_value(doc)?;
    Ok((config, found != current))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn migration_table_covers_every_version() {
        assert_eq!(MIGRATIONS.len() + 1, CONFIG_SCHEMA_VERSION as usize);
    }

    #[test]
    fn current_version_loads_without_migration() {
        let doc = serde_json::to_value(ArcConfig::default()).expect("serialize");
        let (config, migrated) = migrate_to_current(doc).expect("migrate");
        assert_eq!(config, ArcConfig::default());
        assert!(!migrated);
    }

    #[test]
    fn newer_schema_is_rejected() {
        let err = migrate_to_current(json!({ "schemaVersion": 999 })).unwrap_err();
        assert!(matches!(
            err,
            MigrationError::FromTheFuture { found: 999, .. }
        ));
    }

    #[test]
    fn missing_version_is_rejected() {
        let err = migrate_to_current(json!({ "dock": {} })).unwrap_err();
        assert!(matches!(err, MigrationError::InvalidVersion));
    }

    #[test]
    fn non_object_is_rejected() {
        let err = migrate_to_current(json!([1, 2, 3])).unwrap_err();
        assert!(matches!(err, MigrationError::NotAnObject));
    }

    #[test]
    fn wrong_field_types_are_schema_errors() {
        let err = migrate_to_current(json!({ "schemaVersion": 1, "dock": { "iconSize": "big" } }))
            .unwrap_err();
        assert!(matches!(err, MigrationError::Schema(_)));
    }
}
