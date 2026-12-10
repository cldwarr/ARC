//! Widget Manager: turns the configured instances into resolved ones (valid
//! type, size and settings) and edits the configured list. Pure functions
//! over `Vec<WidgetInstanceConfig>`; ARC persists the result.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use arc_contracts::{
    WidgetInstance, WidgetInstanceConfig, WidgetManifest, WidgetProviderId, WidgetSettingKind,
    WidgetSize,
};

use crate::registry::WidgetRegistry;

/// Something in the configuration that was skipped or replaced, for the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correction {
    pub instance: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ManagerError {
    #[error("unknown widget `{0}`")]
    UnknownWidget(String),
    #[error("no widget instance `{0}`")]
    UnknownInstance(String),
    #[error("widget `{widget}` has no size {size:?}")]
    UnsupportedSize { widget: String, size: WidgetSize },
    #[error("widget `{widget}` has no setting `{key}`")]
    UnknownSetting { widget: String, key: String },
    #[error("value is not allowed for setting `{0}`")]
    InvalidValue(String),
    #[error(
        "ARC Dock holds at most {} widgets",
        WidgetInstanceConfig::MAX_INSTANCES
    )]
    TooMany,
}

/// Instance ids end up in DOM attributes and logs: same rule as pin ids.
pub fn is_valid_instance_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The setting's value if it is valid for `kind`.
fn accept(kind: &WidgetSettingKind, value: &str) -> Option<String> {
    match kind {
        WidgetSettingKind::Choice { options } => options
            .iter()
            .any(|o| o.value == value)
            .then(|| value.to_owned()),
        WidgetSettingKind::Text { max_len } => {
            let trimmed = value.trim();
            let ok = trimmed.chars().count() <= *max_len as usize
                && !trimmed.chars().any(char::is_control);
            ok.then(|| trimmed.to_owned())
        }
    }
}

fn resolve_settings(
    manifest: &WidgetManifest,
    configured: &BTreeMap<String, String>,
    instance: &str,
    corrections: &mut Vec<Correction>,
) -> BTreeMap<String, String> {
    for key in configured.keys() {
        if !manifest.settings.iter().any(|s| &s.key == key) {
            corrections.push(Correction {
                instance: instance.into(),
                reason: format!("unknown setting `{key}` ignored"),
            });
        }
    }
    manifest
        .settings
        .iter()
        .map(|spec| {
            let value = match configured.get(&spec.key) {
                Some(raw) => accept(&spec.kind, raw).unwrap_or_else(|| {
                    corrections.push(Correction {
                        instance: instance.into(),
                        reason: format!("setting `{}` reset to its default", spec.key),
                    });
                    spec.default.clone()
                }),
                None => spec.default.clone(),
            };
            (spec.key.clone(), value)
        })
        .collect()
}

/// Resolves the configured instances. Never fails: an instance that cannot
/// be used is skipped and reported, so one bad entry never takes the others
/// (or the Dock) down.
pub fn resolve(
    configured: &[WidgetInstanceConfig],
    registry: &WidgetRegistry,
) -> (Vec<WidgetInstance>, Vec<Correction>) {
    let mut out = Vec::new();
    let mut corrections = Vec::new();
    let mut seen = HashSet::new();
    for c in configured {
        let skip = |reason: &str, corrections: &mut Vec<Correction>| {
            corrections.push(Correction {
                instance: c.id.clone(),
                reason: reason.into(),
            });
        };
        if !is_valid_instance_id(&c.id) {
            skip("invalid instance id", &mut corrections);
            continue;
        }
        if !seen.insert(c.id.as_str()) {
            skip("duplicate instance id", &mut corrections);
            continue;
        }
        if out.len() == WidgetInstanceConfig::MAX_INSTANCES {
            skip("more than 16 widgets", &mut corrections);
            continue;
        }
        let Some(manifest) = registry.get(&c.widget) else {
            skip(&format!("unknown widget `{}`", c.widget), &mut corrections);
            continue;
        };
        let size = match c.size {
            Some(size) if manifest.sizes.contains(&size) => size,
            Some(_) => {
                skip("unsupported size, default used", &mut corrections);
                manifest.default_size
            }
            None => manifest.default_size,
        };
        out.push(WidgetInstance {
            id: c.id.clone(),
            widget: c.widget.clone(),
            size,
            settings: resolve_settings(manifest, &c.settings, &c.id, &mut corrections),
        });
    }
    (out, corrections)
}

/// Providers that at least one instance reads from.
pub fn needed_providers(
    instances: &[WidgetInstance],
    registry: &WidgetRegistry,
) -> BTreeSet<WidgetProviderId> {
    instances
        .iter()
        .filter_map(|i| registry.get(&i.widget)?.provider)
        .collect()
}

/// A free instance id derived from the widget id (`arc.clock` → `clock`,
/// then `clock-2`, …).
fn new_instance_id(list: &[WidgetInstanceConfig], widget: &str) -> String {
    let base = widget.split_once('.').map_or(widget, |(_, name)| name);
    let taken = |id: &str| list.iter().any(|c| c.id == id);
    if !taken(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !taken(id))
        .unwrap_or_else(|| base.to_owned())
}

/// Adds an instance of `widget` at the end. Returns its id.
pub fn add(
    list: &mut Vec<WidgetInstanceConfig>,
    registry: &WidgetRegistry,
    widget: &str,
) -> Result<String, ManagerError> {
    if registry.get(widget).is_none() {
        return Err(ManagerError::UnknownWidget(widget.into()));
    }
    if list.len() >= WidgetInstanceConfig::MAX_INSTANCES {
        return Err(ManagerError::TooMany);
    }
    let id = new_instance_id(list, widget);
    list.push(WidgetInstanceConfig::new(&id, widget));
    Ok(id)
}

/// Adds an instance of `widget` at `index` (clamped; `None` = the end), with
/// an optional size: a widget dropped on ARC Dock. Returns its id.
pub fn insert(
    list: &mut Vec<WidgetInstanceConfig>,
    registry: &WidgetRegistry,
    widget: &str,
    index: Option<usize>,
    size: Option<WidgetSize>,
) -> Result<String, ManagerError> {
    let id = add(list, registry, widget)?;
    if let Some(size) = size {
        if let Err(err) = set_size(list, registry, &id, size) {
            list.retain(|c| c.id != id);
            return Err(err);
        }
    }
    if let Some(index) = index {
        move_to(list, &id, index)?;
    }
    Ok(id)
}

/// Moves an instance to `index` (clamped): dragging it along the Dock.
pub fn move_to(
    list: &mut Vec<WidgetInstanceConfig>,
    instance: &str,
    index: usize,
) -> Result<(), ManagerError> {
    let from = list
        .iter()
        .position(|c| c.id == instance)
        .ok_or_else(|| ManagerError::UnknownInstance(instance.into()))?;
    let entry = list.remove(from);
    let to = index.min(list.len());
    list.insert(to, entry);
    Ok(())
}

/// Removes one instance: «Убрать из Dock» in its menu.
pub fn remove(list: &mut Vec<WidgetInstanceConfig>, instance: &str) -> Result<(), ManagerError> {
    let before = list.len();
    list.retain(|c| c.id != instance);
    if list.len() == before {
        return Err(ManagerError::UnknownInstance(instance.into()));
    }
    Ok(())
}

/// Shows (one instance, added if missing) or hides (all instances of) a
/// widget type: the ARC Studio switch.
pub fn set_enabled(
    list: &mut Vec<WidgetInstanceConfig>,
    registry: &WidgetRegistry,
    widget: &str,
    enabled: bool,
) -> Result<(), ManagerError> {
    if registry.get(widget).is_none() {
        return Err(ManagerError::UnknownWidget(widget.into()));
    }
    if enabled {
        if !list.iter().any(|c| c.widget == widget) {
            add(list, registry, widget)?;
        }
    } else {
        list.retain(|c| c.widget != widget);
    }
    Ok(())
}

fn find<'a>(
    list: &'a mut [WidgetInstanceConfig],
    instance: &str,
) -> Result<&'a mut WidgetInstanceConfig, ManagerError> {
    list.iter_mut()
        .find(|c| c.id == instance)
        .ok_or_else(|| ManagerError::UnknownInstance(instance.into()))
}

pub fn set_size(
    list: &mut [WidgetInstanceConfig],
    registry: &WidgetRegistry,
    instance: &str,
    size: WidgetSize,
) -> Result<(), ManagerError> {
    let entry = find(list, instance)?;
    let manifest = registry
        .get(&entry.widget)
        .ok_or_else(|| ManagerError::UnknownWidget(entry.widget.clone()))?;
    if !manifest.sizes.contains(&size) {
        return Err(ManagerError::UnsupportedSize {
            widget: entry.widget.clone(),
            size,
        });
    }
    // The default size is stored as "none", so a changed default applies.
    entry.size = (size != manifest.default_size).then_some(size);
    Ok(())
}

pub fn set_setting(
    list: &mut [WidgetInstanceConfig],
    registry: &WidgetRegistry,
    instance: &str,
    key: &str,
    value: &str,
) -> Result<(), ManagerError> {
    let entry = find(list, instance)?;
    let manifest = registry
        .get(&entry.widget)
        .ok_or_else(|| ManagerError::UnknownWidget(entry.widget.clone()))?;
    let spec = manifest
        .settings
        .iter()
        .find(|s| s.key == key)
        .ok_or_else(|| ManagerError::UnknownSetting {
            widget: entry.widget.clone(),
            key: key.into(),
        })?;
    let value = accept(&spec.kind, value).ok_or_else(|| ManagerError::InvalidValue(key.into()))?;
    if value == spec.default {
        entry.settings.remove(key);
    } else {
        entry.settings.insert(key.into(), value);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> WidgetRegistry {
        WidgetRegistry::with_builtins()
    }

    #[test]
    fn defaults_resolve_cleanly() {
        let (instances, corrections) = resolve(&WidgetInstanceConfig::defaults(), &registry());
        assert!(corrections.is_empty(), "{corrections:?}");
        assert_eq!(instances.len(), 2);
        assert_eq!(instances[0].widget, "arc.media");
        assert_eq!(instances[0].size, WidgetSize::M);
        assert_eq!(
            needed_providers(&instances, &registry()),
            BTreeSet::from([WidgetProviderId::Media, WidgetProviderId::SystemMetrics])
        );
    }

    #[test]
    fn bad_entries_are_skipped_not_fatal() {
        let configured = vec![
            WidgetInstanceConfig::new("a", "arc.clock"),
            WidgetInstanceConfig::new("a", "arc.media"),
            WidgetInstanceConfig::new("b c", "arc.clock"),
            WidgetInstanceConfig::new("w", "acme.unknown"),
            WidgetInstanceConfig::new("m", "arc.system-monitor"),
        ];
        let (instances, corrections) = resolve(&configured, &registry());
        assert_eq!(
            instances.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            ["a", "m"]
        );
        assert_eq!(corrections.len(), 3);
    }

    #[test]
    fn instance_count_is_limited() {
        let configured: Vec<_> = (0..20)
            .map(|n| WidgetInstanceConfig::new(&format!("c{n}"), "arc.clock"))
            .collect();
        let (instances, corrections) = resolve(&configured, &registry());
        assert_eq!(instances.len(), WidgetInstanceConfig::MAX_INSTANCES);
        assert_eq!(corrections.len(), 4);
    }

    #[test]
    fn settings_are_filled_and_checked() {
        let mut c = WidgetInstanceConfig::new("clock", "arc.clock");
        c.settings.insert("timeZone".into(), "Mars/Olympus".into());
        c.settings.insert("label".into(), "  Офис  ".into());
        c.settings.insert("color".into(), "red".into());
        let (instances, corrections) = resolve(&[c], &registry());
        let s = &instances[0].settings;
        assert_eq!(s.get("timeZone").map(String::as_str), Some("UTC"));
        assert_eq!(s.get("label").map(String::as_str), Some("Офис"));
        assert!(!s.contains_key("color"));
        assert_eq!(corrections.len(), 2);
    }

    #[test]
    fn unsupported_size_falls_back() {
        let mut registry = WidgetRegistry::default();
        let mut m = crate::builtin::clock();
        m.sizes = vec![WidgetSize::S];
        registry.register(m).expect("register");
        let mut c = WidgetInstanceConfig::new("clock", "arc.clock");
        c.size = Some(WidgetSize::M);
        let (instances, corrections) = resolve(&[c], &registry);
        assert_eq!(instances[0].size, WidgetSize::S);
        assert_eq!(corrections.len(), 1);
    }

    #[test]
    fn enable_disable_and_ids() {
        let r = registry();
        let mut list = Vec::new();
        set_enabled(&mut list, &r, "arc.clock", true).expect("enable");
        set_enabled(&mut list, &r, "arc.clock", true).expect("enable twice");
        assert_eq!(list.len(), 1);
        assert_eq!(add(&mut list, &r, "arc.clock").as_deref(), Ok("clock-2"));
        set_enabled(&mut list, &r, "arc.clock", false).expect("disable");
        assert!(list.is_empty());
        assert_eq!(
            set_enabled(&mut list, &r, "acme.x", true),
            Err(ManagerError::UnknownWidget("acme.x".into()))
        );
    }

    #[test]
    fn size_and_setting_edits() {
        let r = registry();
        let mut list = vec![WidgetInstanceConfig::new("clock", "arc.clock")];
        set_size(&mut list, &r, "clock", WidgetSize::M).expect("size");
        assert_eq!(list[0].size, Some(WidgetSize::M));
        set_size(&mut list, &r, "clock", WidgetSize::S).expect("size");
        assert_eq!(list[0].size, None, "the default is stored as none");

        set_setting(&mut list, &r, "clock", "timeZone", "Asia/Tokyo").expect("zone");
        assert_eq!(list[0].settings["timeZone"], "Asia/Tokyo");
        assert_eq!(
            set_setting(&mut list, &r, "clock", "timeZone", "Mars"),
            Err(ManagerError::InvalidValue("timeZone".into()))
        );
        assert!(set_setting(&mut list, &r, "clock", "label", &"x".repeat(25)).is_err());
        assert!(set_setting(&mut list, &r, "clock", "label", "a\u{7}b").is_err());
        set_setting(&mut list, &r, "clock", "timeZone", "UTC").expect("default");
        assert!(!list[0].settings.contains_key("timeZone"));
        assert!(matches!(
            set_setting(&mut list, &r, "nope", "label", "x"),
            Err(ManagerError::UnknownInstance(_))
        ));
    }

    #[test]
    fn insert_move_and_remove() {
        let r = registry();
        let mut list = vec![
            WidgetInstanceConfig::new("clock", "arc.clock"),
            WidgetInstanceConfig::new("media", "arc.media"),
        ];
        let id = insert(&mut list, &r, "arc.clock", Some(1), Some(WidgetSize::L)).expect("insert");
        assert_eq!(id, "clock-2");
        let ids: Vec<&str> = list.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["clock", "clock-2", "media"]);
        assert_eq!(list[1].size, Some(WidgetSize::L));

        move_to(&mut list, "clock", 99).expect("move");
        let ids: Vec<&str> = list.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["clock-2", "media", "clock"]);
        move_to(&mut list, "clock", 0).expect("move");
        assert_eq!(list[0].id, "clock");

        remove(&mut list, "media").expect("remove");
        assert_eq!(list.len(), 2);
        assert_eq!(
            remove(&mut list, "media"),
            Err(ManagerError::UnknownInstance("media".into()))
        );
        assert!(move_to(&mut list, "nope", 0).is_err());
        assert!(insert(&mut list, &r, "acme.x", None, None).is_err());
        assert_eq!(list.len(), 2, "a failed insert leaves nothing behind");
    }
}
