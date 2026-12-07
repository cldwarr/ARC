//! Configuration: validation, migrations and durable storage (ADR-0004).

mod migrate;
mod store;
mod validate;

pub use migrate::{MigrationError, migrate_to_current};
pub use store::{ConfigStore, LoadOutcome, LoadSource, StoreError};
pub use validate::{Correction, is_valid_pin_id, validate};
