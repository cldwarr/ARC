use std::collections::HashSet;

use arc_contracts::{ArcConfig, DockConfig, PinnedApp, TrayConfig};

/// A value that was out of range and has been replaced. Reported to the log
/// so the user can find out why a hand-edited setting did not apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correction {
    pub field: &'static str,
    pub reason: String,
}

/// Clamps out-of-range values in place and returns what was changed.
/// Never fails: a config that deserialized is always made usable.
pub fn validate(config: &mut ArcConfig) -> Vec<Correction> {
    let mut corrections = Vec::new();

    clamp(
        &mut config.dock.edge_offset,
        DockConfig::EDGE_OFFSET_RANGE,
        "dock.edgeOffset",
        &mut corrections,
    );
    clamp(
        &mut config.dock.icon_size,
        DockConfig::ICON_SIZE_RANGE,
        "dock.iconSize",
        &mut corrections,
    );

    validate_pins(&mut config.dock.pinned, &mut corrections);
    validate_tray_pins(&mut config.tray.pinned, &mut corrections);

    corrections
}

/// Pin ids end up in icon URLs, so they are restricted to a URL-safe set.
pub fn is_valid_pin_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= PinnedApp::MAX_ID_LEN
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Tray pins are opaque ids; keep them short, unique and bounded.
fn validate_tray_pins(pins: &mut Vec<String>, corrections: &mut Vec<Correction>) {
    let before = pins.len();
    let mut seen = HashSet::new();
    pins.retain(|p| !p.is_empty() && p.len() <= TrayConfig::MAX_PIN_LEN && seen.insert(p.clone()));
    pins.truncate(TrayConfig::MAX_PINNED);
    if pins.len() != before {
        corrections.push(Correction {
            field: "tray.pinned",
            reason: format!("{} invalid or extra entries removed", before - pins.len()),
        });
    }
}

fn validate_pins(pins: &mut Vec<PinnedApp>, corrections: &mut Vec<Correction>) {
    let mut seen = HashSet::new();
    pins.retain(|pin| {
        let target = pin.target.value();
        let problem = if !is_valid_pin_id(&pin.id) {
            Some("id must be 1-64 characters of A-Z, a-z, 0-9, '-' or '_'")
        } else if !seen.insert(pin.id.clone()) {
            Some("duplicate id")
        } else if target.trim().is_empty() || target.len() > PinnedApp::MAX_TARGET_LEN {
            Some("target is empty or longer than 1024 characters")
        } else {
            None
        };
        if let Some(reason) = problem {
            corrections.push(Correction {
                field: "dock.pinned",
                reason: format!("removed pin {:?}: {reason}", pin.id),
            });
        }
        problem.is_none()
    });

    if pins.len() > DockConfig::MAX_PINNED {
        corrections.push(Correction {
            field: "dock.pinned",
            reason: format!(
                "{} pins exceed the limit of {}, extra pins removed",
                pins.len(),
                DockConfig::MAX_PINNED
            ),
        });
        pins.truncate(DockConfig::MAX_PINNED);
    }
}

fn clamp(
    value: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    field: &'static str,
    corrections: &mut Vec<Correction>,
) {
    if !range.contains(value) {
        let clamped = (*value).clamp(*range.start(), *range.end());
        corrections.push(Correction {
            field,
            reason: format!(
                "{value} is outside {}..={}, using {clamped}",
                range.start(),
                range.end()
            ),
        });
        *value = clamped;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_contracts::LaunchTarget;

    #[test]
    fn default_config_needs_no_corrections() {
        let mut config = ArcConfig::default();
        assert!(validate(&mut config).is_empty());
    }

    #[test]
    fn out_of_range_values_are_clamped_and_reported() {
        let mut config = ArcConfig::default();
        config.dock.edge_offset = 500;
        config.dock.icon_size = 2;

        let corrections = validate(&mut config);

        assert_eq!(config.dock.edge_offset, 64);
        assert_eq!(config.dock.icon_size, 24);
        let fields: Vec<_> = corrections.iter().map(|c| c.field).collect();
        assert_eq!(fields, ["dock.edgeOffset", "dock.iconSize"]);
    }

    fn pin(id: &str, path: &str) -> PinnedApp {
        PinnedApp {
            id: id.into(),
            name: None,
            target: LaunchTarget::Path { path: path.into() },
        }
    }

    #[test]
    fn invalid_and_duplicate_pins_are_removed() {
        let mut config = ArcConfig::default();
        config.dock.pinned = vec![
            pin("ok", "C:/a.exe"),
            pin("ok", "C:/b.exe"),
            pin("../etc", "C:/c.exe"),
            pin("", "C:/d.exe"),
            pin("blank", "   "),
            pin("good_2", "C:/e.exe"),
        ];
        let corrections = validate(&mut config);
        let ids: Vec<_> = config.dock.pinned.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["ok", "good_2"]);
        assert_eq!(corrections.len(), 4);
    }

    #[test]
    fn too_many_pins_are_truncated() {
        let mut config = ArcConfig::default();
        config.dock.pinned = (0..70).map(|i| pin(&format!("p{i}"), "C:/a.exe")).collect();
        validate(&mut config);
        assert_eq!(config.dock.pinned.len(), DockConfig::MAX_PINNED);
    }

    #[test]
    fn pin_ids_are_url_safe() {
        assert!(is_valid_pin_id("terminal"));
        assert!(is_valid_pin_id("My_App-2"));
        assert!(!is_valid_pin_id("a/b"));
        assert!(!is_valid_pin_id("a b"));
        assert!(!is_valid_pin_id(&"x".repeat(65)));
    }
}
