//! Widget Registry: the widget types ARC knows, each with a validated
//! manifest. Validation is the same for built-in and (future) third-party
//! widgets.

use std::collections::{BTreeMap, HashSet};

use arc_contracts::{
    WIDGET_SDK_VERSION, WidgetManifest, WidgetPresentation, WidgetSettingKind, WidgetSize,
};

use crate::permissions::{self, Permission};

/// Largest persisted state a widget may ask for (ARCHITECTURE §10).
pub const MAX_STATE_BYTES: u32 = 64 * 1024;
const MAX_NAME_LEN: usize = 64;
const MAX_DESCRIPTION_LEN: usize = 280;
const MAX_SETTINGS: usize = 16;
const MAX_CHOICES: usize = 64;
const MAX_TEXT_SETTING: u32 = 256;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ManifestError {
    #[error("id `{0}` must look like `publisher.name` (a-z, 0-9, '-', one dot)")]
    BadId(String),
    #[error("widget `{id}` needs SDK {found}, this ARC implements {supported}")]
    UnsupportedSdk {
        id: String,
        found: String,
        supported: &'static str,
    },
    #[error("widget `{0}` is already registered")]
    Duplicate(String),
    #[error("widget `{id}`: {reason}")]
    Invalid { id: String, reason: String },
}

fn invalid(m: &WidgetManifest, reason: impl Into<String>) -> ManifestError {
    ManifestError::Invalid {
        id: m.id.clone(),
        reason: reason.into(),
    }
}

/// `publisher.name`: lower-case ASCII letters, digits and hyphens.
pub fn is_valid_widget_id(id: &str) -> bool {
    let part = |s: &str| {
        !s.is_empty()
            && s.len() <= 32
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && !s.starts_with('-')
    };
    matches!(id.split_once('.'), Some((publisher, name)) if part(publisher) && part(name))
}

/// `major.minor` of `version`, if it is one.
fn major_minor(version: &str) -> Option<(u32, u32)> {
    let (major, minor) = version.split_once('.')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

/// The host supports manifests of its own major version whose minor version
/// is not newer than its own.
pub fn sdk_supported(sdk: &str) -> bool {
    match (major_minor(sdk), major_minor(WIDGET_SDK_VERSION)) {
        (Some((major, minor)), Some((host_major, host_minor))) => {
            major == host_major && minor <= host_minor
        }
        _ => false,
    }
}

pub fn validate(m: &WidgetManifest) -> Result<(), ManifestError> {
    if !is_valid_widget_id(&m.id) {
        return Err(ManifestError::BadId(m.id.clone()));
    }
    if !sdk_supported(&m.sdk) {
        return Err(ManifestError::UnsupportedSdk {
            id: m.id.clone(),
            found: m.sdk.clone(),
            supported: WIDGET_SDK_VERSION,
        });
    }
    if m.name.trim().is_empty() || m.name.chars().count() > MAX_NAME_LEN {
        return Err(invalid(m, "name must be 1-64 characters"));
    }
    if m.description.chars().count() > MAX_DESCRIPTION_LEN {
        return Err(invalid(m, "description is longer than 280 characters"));
    }
    if !m.presentations.contains(&WidgetPresentation::Compact) {
        return Err(invalid(m, "every widget needs a compact presentation"));
    }
    if m.sizes.is_empty() || !m.sizes.contains(&m.default_size) {
        return Err(invalid(m, "the default size must be one of the sizes"));
    }
    if m.state_max_bytes > MAX_STATE_BYTES {
        return Err(invalid(m, "state is limited to 64 KiB"));
    }

    let mut declared = HashSet::new();
    for raw in &m.permissions {
        let p = Permission::parse(raw).map_err(|e| invalid(m, e.to_string()))?;
        if !declared.insert(p) {
            return Err(invalid(m, format!("permission `{raw}` is declared twice")));
        }
    }
    if let Some(provider) = m.provider {
        permissions::check(m, &permissions::for_provider(provider))
            .map_err(|e| invalid(m, e.to_string()))?;
    }

    validate_settings(m)
}

fn validate_settings(m: &WidgetManifest) -> Result<(), ManifestError> {
    if m.settings.len() > MAX_SETTINGS {
        return Err(invalid(m, "at most 16 settings"));
    }
    let mut keys = HashSet::new();
    for s in &m.settings {
        let key_ok = !s.key.is_empty()
            && s.key.len() <= 32
            && s.key.bytes().all(|b| b.is_ascii_alphanumeric());
        if !key_ok || !keys.insert(s.key.as_str()) {
            return Err(invalid(
                m,
                format!("setting key `{}` is invalid or repeated", s.key),
            ));
        }
        match &s.kind {
            WidgetSettingKind::Choice { options } => {
                if options.is_empty() || options.len() > MAX_CHOICES {
                    return Err(invalid(
                        m,
                        format!("setting `{}` needs 1-64 options", s.key),
                    ));
                }
                if !options.iter().any(|o| o.value == s.default) {
                    return Err(invalid(
                        m,
                        format!("setting `{}`: default is not an option", s.key),
                    ));
                }
            }
            WidgetSettingKind::Text { max_len } => {
                if *max_len == 0 || *max_len > MAX_TEXT_SETTING {
                    return Err(invalid(m, format!("setting `{}`: max length 1-256", s.key)));
                }
                if s.default.chars().count() > *max_len as usize {
                    return Err(invalid(
                        m,
                        format!("setting `{}`: default is too long", s.key),
                    ));
                }
            }
        }
    }
    Ok(())
}

#[derive(Debug, Default, Clone)]
pub struct WidgetRegistry {
    widgets: BTreeMap<String, WidgetManifest>,
}

impl WidgetRegistry {
    /// The registry with every built-in widget. A built-in manifest that fails
    /// validation is a bug; it is logged and left out instead of failing ARC.
    pub fn with_builtins() -> Self {
        let mut registry = Self::default();
        for manifest in crate::builtin::all() {
            if let Err(err) = registry.register(manifest) {
                tracing::error!(error = %err, "built-in widget rejected");
            }
        }
        registry
    }

    pub fn register(&mut self, manifest: WidgetManifest) -> Result<(), ManifestError> {
        validate(&manifest)?;
        if self.widgets.contains_key(&manifest.id) {
            return Err(ManifestError::Duplicate(manifest.id));
        }
        self.widgets.insert(manifest.id.clone(), manifest);
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&WidgetManifest> {
        self.widgets.get(id)
    }

    /// Manifests in id order (the catalog).
    pub fn catalog(&self) -> Vec<WidgetManifest> {
        self.widgets.values().cloned().collect()
    }

    pub fn supports(&self, id: &str, size: WidgetSize) -> bool {
        self.get(id).is_some_and(|m| m.sizes.contains(&size))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin;
    use arc_contracts::{WidgetProviderId, WidgetSettingOption, WidgetSettingSpec};

    #[test]
    fn builtins_are_valid() {
        let registry = WidgetRegistry::with_builtins();
        assert_eq!(
            registry
                .catalog()
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            ["arc.clock", "arc.media", "arc.system-monitor"]
        );
    }

    #[test]
    fn widget_ids() {
        for ok in ["arc.clock", "acme.weather-2", "a.b"] {
            assert!(is_valid_widget_id(ok), "{ok}");
        }
        for bad in [
            "clock",
            "Arc.clock",
            "arc.",
            ".clock",
            "arc.clock.x",
            "arc.-x",
            "a b.c",
        ] {
            assert!(!is_valid_widget_id(bad), "{bad}");
        }
    }

    #[test]
    fn sdk_compatibility() {
        assert!(sdk_supported("1.0"));
        assert!(!sdk_supported("1.1"), "newer minor needs a newer host");
        assert!(!sdk_supported("0.9"));
        assert!(!sdk_supported("2.0"));
        assert!(!sdk_supported("1"));
        assert!(!sdk_supported("one.zero"));
    }

    #[test]
    fn duplicates_are_rejected() {
        let mut registry = WidgetRegistry::default();
        registry.register(builtin::clock()).expect("first");
        assert_eq!(
            registry.register(builtin::clock()),
            Err(ManifestError::Duplicate("arc.clock".into()))
        );
    }

    #[test]
    fn provider_needs_its_permission() {
        let mut m = builtin::system_monitor();
        m.permissions.clear();
        assert!(matches!(validate(&m), Err(ManifestError::Invalid { .. })));
        m.permissions = vec!["system.metrics".into()];
        m.provider = Some(WidgetProviderId::Media);
        assert!(validate(&m).is_err());
    }

    #[test]
    fn unknown_or_repeated_permissions_are_rejected() {
        let mut m = builtin::clock();
        m.permissions = vec!["shell.execute".into()];
        assert!(validate(&m).is_err());
        m.permissions = vec!["media.read".into(), "media.read".into()];
        assert!(validate(&m).is_err());
    }

    #[test]
    fn sizes_and_presentations_are_checked() {
        let mut m = builtin::clock();
        m.sizes = vec![WidgetSize::M];
        assert!(validate(&m).is_err(), "default size S is not offered");
        let mut m = builtin::clock();
        m.presentations = vec![WidgetPresentation::Expanded];
        assert!(validate(&m).is_err());
        let mut m = builtin::clock();
        m.state_max_bytes = MAX_STATE_BYTES + 1;
        assert!(validate(&m).is_err());
    }

    #[test]
    fn settings_are_checked() {
        let mut m = builtin::clock();
        m.settings.push(m.settings[0].clone());
        assert!(validate(&m).is_err(), "repeated key");

        let mut m = builtin::clock();
        m.settings = vec![WidgetSettingSpec {
            key: "zone".into(),
            label: "Zone".into(),
            kind: WidgetSettingKind::Choice {
                options: vec![WidgetSettingOption {
                    value: "UTC".into(),
                    label: "UTC".into(),
                }],
            },
            default: "Mars".into(),
        }];
        assert!(validate(&m).is_err(), "default not an option");

        let mut m = builtin::clock();
        m.settings = vec![WidgetSettingSpec {
            key: "bad key".into(),
            label: "x".into(),
            kind: WidgetSettingKind::Text { max_len: 8 },
            default: String::new(),
        }];
        assert!(validate(&m).is_err(), "key with a space");
    }
}
