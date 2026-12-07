use std::collections::HashMap;

use arc_contracts::{TaskbarDelta, TaskbarSnapshot};

/// The delta that turns `prev` into `next`, or `None` when nothing the Dock
/// shows has changed.
pub fn diff(prev: &TaskbarSnapshot, next: &TaskbarSnapshot) -> Option<TaskbarDelta> {
    if prev.items == next.items && prev.foreground == next.foreground {
        return None;
    }
    let before: HashMap<&str, _> = prev.items.iter().map(|i| (i.key.as_str(), i)).collect();
    let upserted = next
        .items
        .iter()
        .filter(|item| before.get(item.key.as_str()) != Some(item))
        .cloned()
        .collect();
    let removed = prev
        .items
        .iter()
        .filter(|old| !next.items.iter().any(|i| i.key == old.key))
        .map(|old| old.key.clone())
        .collect();
    Some(TaskbarDelta {
        base_rev: prev.rev,
        rev: next.rev,
        upserted,
        removed,
        order: next.items.iter().map(|i| i.key.clone()).collect(),
        foreground: next.foreground,
    })
}

#[cfg(test)]
mod tests {
    use arc_contracts::{TaskbarItem, TaskbarWindow};

    use super::*;

    fn item(key: &str, windows: &[u32]) -> TaskbarItem {
        TaskbarItem {
            key: key.into(),
            pin_id: None,
            name: key.into(),
            icon: "app/x".into(),
            icon_version: "v".into(),
            available: true,
            windows: windows
                .iter()
                .map(|&id| TaskbarWindow {
                    id,
                    title: String::new(),
                    minimized: false,
                    flashing: false,
                })
                .collect(),
        }
    }

    fn snapshot(rev: u32, items: Vec<TaskbarItem>, foreground: Option<u32>) -> TaskbarSnapshot {
        TaskbarSnapshot {
            rev,
            items,
            foreground,
        }
    }

    #[test]
    fn identical_state_produces_no_delta() {
        let a = snapshot(1, vec![item("a", &[1])], Some(1));
        let b = snapshot(2, vec![item("a", &[1])], Some(1));
        assert_eq!(diff(&a, &b), None);
    }

    #[test]
    fn delta_carries_only_changed_items() {
        let a = snapshot(
            1,
            vec![item("a", &[1]), item("b", &[2]), item("c", &[3])],
            None,
        );
        let b = snapshot(
            2,
            vec![item("a", &[1]), item("b", &[2, 4]), item("d", &[5])],
            Some(4),
        );
        let delta = diff(&a, &b).expect("changed");
        assert_eq!((delta.base_rev, delta.rev), (1, 2));
        let upserted: Vec<_> = delta.upserted.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(upserted, ["b", "d"]);
        assert_eq!(delta.removed, ["c"]);
        assert_eq!(delta.order, ["a", "b", "d"]);
        assert_eq!(delta.foreground, Some(4));
    }

    #[test]
    fn foreground_change_alone_is_a_delta() {
        let a = snapshot(1, vec![item("a", &[1, 2])], Some(1));
        let b = snapshot(2, vec![item("a", &[1, 2])], Some(2));
        let delta = diff(&a, &b).expect("changed");
        assert!(delta.upserted.is_empty() && delta.removed.is_empty());
        assert_eq!(delta.foreground, Some(2));
    }
}
