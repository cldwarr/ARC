use arc_contracts::{TaskbarItem, WindowId};

/// What a left click on a Dock item does (Windows taskbar behaviour, minus
/// thumbnails, which arrive later).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickAction {
    /// No windows: start the pinned app.
    Launch,
    Activate(WindowId),
    /// The only window is already active: clicking again minimizes it.
    Minimize(WindowId),
    /// Nothing to do (an unavailable pin).
    Nothing,
}

/// Decides the click action for `item`.
///
/// - no windows → launch a pinned, available app;
/// - one window → minimize it if it is the active one, otherwise activate;
/// - several → if one is active, cycle to the next; otherwise activate the
///   most recently active one.
pub fn click_action(
    item: &TaskbarItem,
    foreground: Option<WindowId>,
    last_active: impl Fn(WindowId) -> u64,
) -> ClickAction {
    match item.windows.as_slice() {
        [] if item.pin_id.is_some() && item.available => ClickAction::Launch,
        [] => ClickAction::Nothing,
        [only] if foreground == Some(only.id) && !only.minimized => ClickAction::Minimize(only.id),
        [only] => ClickAction::Activate(only.id),
        many => match many.iter().position(|w| foreground == Some(w.id)) {
            Some(active) => ClickAction::Activate(many[(active + 1) % many.len()].id),
            None => many
                .iter()
                .max_by_key(|w| last_active(w.id))
                .map_or(ClickAction::Nothing, |w| ClickAction::Activate(w.id)),
        },
    }
}

#[cfg(test)]
mod tests {
    use arc_contracts::TaskbarWindow;

    use super::*;

    fn item(pinned: bool, available: bool, windows: &[(WindowId, bool)]) -> TaskbarItem {
        TaskbarItem {
            key: "k".into(),
            pin_id: pinned.then(|| "p".into()),
            name: "n".into(),
            icon: "pinned/p".into(),
            icon_version: "v".into(),
            available,
            windows: windows
                .iter()
                .map(|&(id, minimized)| TaskbarWindow {
                    id,
                    title: String::new(),
                    minimized,
                    flashing: false,
                })
                .collect(),
        }
    }

    const NEVER: fn(WindowId) -> u64 = |_| 0;

    #[test]
    fn pinned_without_windows_launches() {
        assert_eq!(
            click_action(&item(true, true, &[]), None, NEVER),
            ClickAction::Launch
        );
        assert_eq!(
            click_action(&item(true, false, &[]), None, NEVER),
            ClickAction::Nothing
        );
    }

    #[test]
    fn single_window_toggles() {
        let it = item(false, true, &[(1, false)]);
        assert_eq!(click_action(&it, Some(1), NEVER), ClickAction::Minimize(1));
        assert_eq!(click_action(&it, Some(9), NEVER), ClickAction::Activate(1));
        assert_eq!(click_action(&it, None, NEVER), ClickAction::Activate(1));
    }

    #[test]
    fn minimized_window_is_restored_even_if_reported_foreground() {
        let it = item(false, true, &[(1, true)]);
        assert_eq!(click_action(&it, Some(1), NEVER), ClickAction::Activate(1));
    }

    #[test]
    fn several_windows_cycle_from_the_active_one() {
        let it = item(false, true, &[(1, false), (2, false), (3, false)]);
        assert_eq!(click_action(&it, Some(1), NEVER), ClickAction::Activate(2));
        assert_eq!(click_action(&it, Some(3), NEVER), ClickAction::Activate(1));
    }

    #[test]
    fn several_windows_restore_the_most_recent() {
        let it = item(false, true, &[(1, false), (2, true), (3, false)]);
        let recency = |id: WindowId| match id {
            2 => 50,
            3 => 10,
            _ => 0,
        };
        assert_eq!(click_action(&it, None, recency), ClickAction::Activate(2));
    }
}
