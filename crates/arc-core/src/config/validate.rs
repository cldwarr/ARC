use arc_contracts::{ArcConfig, DockConfig};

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

    corrections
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
}
