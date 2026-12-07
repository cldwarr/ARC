use std::collections::HashMap;

use arc_contracts::{TaskbarItem, TaskbarSnapshot, TaskbarWindow, WindowId};

/// Who a window belongs to, as resolved by the platform layer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppIdentity {
    /// Explicit window AUMID or the AUMID of the packaged process.
    pub aumid: Option<String>,
    /// Full path of the process image.
    pub exe_path: Option<String>,
}

impl AppIdentity {
    /// Grouping key. Windows groups taskbar buttons by AUMID, so it wins over
    /// the executable path.
    pub fn key(&self) -> Option<String> {
        self.aumid
            .as_deref()
            .map(normalize_aumid)
            .or_else(|| self.exe_path.as_deref().map(normalize_path))
    }

    /// Every normalized value a pinned app may be matched against.
    pub fn match_keys(&self) -> Vec<String> {
        let mut keys = Vec::with_capacity(2);
        if let Some(aumid) = &self.aumid {
            keys.push(normalize_aumid(aumid));
        }
        if let Some(path) = &self.exe_path {
            keys.push(normalize_path(path));
        }
        keys
    }
}

pub fn normalize_aumid(aumid: &str) -> String {
    aumid.trim().to_lowercase()
}

pub fn normalize_path(path: &str) -> String {
    path.trim().replace('/', "\\").to_lowercase()
}

/// A taskbar window as currently observed by the platform layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedWindow {
    pub id: WindowId,
    pub title: String,
    pub minimized: bool,
    pub identity: AppIdentity,
}

/// A pinned app, resolved by the platform layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedEntry {
    pub id: String,
    pub name: String,
    pub available: bool,
    pub icon_version: String,
    /// Normalized AUMIDs and paths whose windows belong to this pin.
    pub match_keys: Vec<String>,
}

/// How an unpinned running app is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPresentation {
    pub name: String,
    /// Path under `arc-icon://`.
    pub icon: String,
    pub icon_version: String,
}

#[derive(Debug, Clone)]
struct WindowRecord {
    title: String,
    minimized: bool,
    flashing: bool,
    identity: AppIdentity,
    first_seen: u64,
    last_active: u64,
}

/// The set of taskbar windows and the foreground window.
#[derive(Debug, Default)]
pub struct TaskbarModel {
    windows: HashMap<WindowId, WindowRecord>,
    foreground: Option<WindowId>,
    clock: u64,
}

impl TaskbarModel {
    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    /// Adds or updates a window. Returns whether anything visible changed.
    pub fn upsert(&mut self, window: ObservedWindow) -> bool {
        if let Some(record) = self.windows.get_mut(&window.id) {
            let changed = record.title != window.title
                || record.minimized != window.minimized
                || record.identity != window.identity;
            record.title = window.title;
            record.minimized = window.minimized;
            record.identity = window.identity;
            return changed;
        }
        let first_seen = self.tick();
        let last_active = if self.foreground == Some(window.id) {
            first_seen
        } else {
            0
        };
        self.windows.insert(
            window.id,
            WindowRecord {
                title: window.title,
                minimized: window.minimized,
                flashing: false,
                identity: window.identity,
                first_seen,
                last_active,
            },
        );
        true
    }

    pub fn remove(&mut self, id: WindowId) -> bool {
        let removed = self.windows.remove(&id).is_some();
        if removed && self.foreground == Some(id) {
            self.foreground = None;
        }
        removed
    }

    /// Drops every window for which `keep` is false (after a full rescan).
    pub fn retain(&mut self, mut keep: impl FnMut(WindowId) -> bool) {
        self.windows.retain(|id, _| keep(*id));
        if self
            .foreground
            .is_some_and(|id| !self.windows.contains_key(&id))
        {
            self.foreground = None;
        }
    }

    pub fn contains(&self, id: WindowId) -> bool {
        self.windows.contains_key(&id)
    }

    pub fn foreground(&self) -> Option<WindowId> {
        self.foreground
    }

    /// Records the foreground window. Windows that are not taskbar windows
    /// (the desktop, the Start menu) clear it. Activation ends flashing.
    pub fn set_foreground(&mut self, id: Option<WindowId>) {
        let id = id.filter(|id| self.windows.contains_key(id));
        if let Some(id) = id {
            let now = self.tick();
            if let Some(record) = self.windows.get_mut(&id) {
                record.last_active = now;
                record.flashing = false;
            }
        }
        self.foreground = id;
    }

    /// Marks a window as asking for attention, unless it is already active.
    pub fn set_flashing(&mut self, id: WindowId) -> bool {
        if self.foreground == Some(id) {
            return false;
        }
        match self.windows.get_mut(&id) {
            Some(record) if !record.flashing => {
                record.flashing = true;
                true
            }
            _ => false,
        }
    }

    /// The identity recorded for a window.
    pub fn identity(&self, id: WindowId) -> Option<&AppIdentity> {
        self.windows.get(&id).map(|r| &r.identity)
    }

    /// Updates title and minimized state of a known window, keeping its
    /// identity. Returns whether anything changed.
    pub fn update_state(&mut self, id: WindowId, title: String, minimized: bool) -> bool {
        match self.windows.get_mut(&id) {
            Some(r) if r.title != title || r.minimized != minimized => {
                r.title = title;
                r.minimized = minimized;
                true
            }
            _ => false,
        }
    }

    /// When the window was last active (0 = never seen active).
    pub fn last_active(&self, id: WindowId) -> u64 {
        self.windows.get(&id).map_or(0, |r| r.last_active)
    }

    /// The window that should take over activation when the active one went
    /// away: the most recently active window that is not minimized.
    pub fn most_recent_restored(&self) -> Option<WindowId> {
        self.windows
            .iter()
            .filter(|(_, r)| !r.minimized && r.last_active > 0)
            .max_by_key(|(_, r)| r.last_active)
            .map(|(id, _)| *id)
    }

    /// Identities of all windows, for resolving names and icons.
    pub fn identities(&self) -> impl Iterator<Item = &AppIdentity> {
        self.windows.values().map(|r| &r.identity)
    }

    /// Builds the Dock items: pinned apps in configuration order with their
    /// windows, then unpinned running apps in order of first appearance.
    pub fn snapshot(
        &self,
        rev: u32,
        pins: &[PinnedEntry],
        mut present: impl FnMut(&AppIdentity) -> AppPresentation,
    ) -> TaskbarSnapshot {
        let mut ordered: Vec<(&WindowId, &WindowRecord)> = self.windows.iter().collect();
        ordered.sort_by_key(|(_, r)| r.first_seen);

        let mut pinned_windows: Vec<Vec<TaskbarWindow>> = vec![Vec::new(); pins.len()];
        let mut groups: Vec<(String, &AppIdentity, Vec<TaskbarWindow>)> = Vec::new();

        for (id, record) in ordered {
            let window = TaskbarWindow {
                id: *id,
                title: record.title.clone(),
                minimized: record.minimized,
                flashing: record.flashing,
            };
            let keys = record.identity.match_keys();
            if let Some(pin) = pins
                .iter()
                .position(|pin| pin.match_keys.iter().any(|k| keys.contains(k)))
            {
                pinned_windows[pin].push(window);
                continue;
            }
            let key = match record.identity.key() {
                Some(key) => format!("app:{key}"),
                None => format!("window:{id}"),
            };
            match groups.iter_mut().find(|(k, _, _)| *k == key) {
                Some((_, _, windows)) => windows.push(window),
                None => groups.push((key, &record.identity, vec![window])),
            }
        }

        let mut items: Vec<TaskbarItem> = pins
            .iter()
            .zip(pinned_windows)
            .map(|(pin, windows)| TaskbarItem {
                key: format!("pin:{}", pin.id),
                pin_id: Some(pin.id.clone()),
                name: pin.name.clone(),
                icon: format!("pinned/{}", pin.id),
                icon_version: pin.icon_version.clone(),
                available: pin.available,
                windows,
            })
            .collect();

        items.extend(groups.into_iter().map(|(key, identity, windows)| {
            let presentation = present(identity);
            TaskbarItem {
                key,
                pin_id: None,
                name: presentation.name,
                icon: presentation.icon,
                icon_version: presentation.icon_version,
                available: true,
                windows,
            }
        }));

        TaskbarSnapshot {
            rev,
            items,
            foreground: self.foreground,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn exe(path: &str) -> AppIdentity {
        AppIdentity {
            aumid: None,
            exe_path: Some(path.into()),
        }
    }

    fn aumid(id: &str, path: &str) -> AppIdentity {
        AppIdentity {
            aumid: Some(id.into()),
            exe_path: Some(path.into()),
        }
    }

    fn window(id: WindowId, title: &str, identity: AppIdentity) -> ObservedWindow {
        ObservedWindow {
            id,
            title: title.into(),
            minimized: false,
            identity,
        }
    }

    fn pin(id: &str, keys: &[&str]) -> PinnedEntry {
        PinnedEntry {
            id: id.into(),
            name: id.into(),
            available: true,
            icon_version: "v".into(),
            match_keys: keys.iter().map(|k| k.to_string()).collect(),
        }
    }

    fn present(identity: &AppIdentity) -> AppPresentation {
        AppPresentation {
            name: identity.key().unwrap_or_default(),
            icon: "app/x".into(),
            icon_version: "v".into(),
        }
    }

    fn keys(snapshot: &TaskbarSnapshot) -> Vec<&str> {
        snapshot.items.iter().map(|i| i.key.as_str()).collect()
    }

    #[test]
    fn pinned_apps_come_first_even_without_windows() {
        let mut model = TaskbarModel::default();
        model.upsert(window(1, "Doc", exe("C:/Apps/Word.exe")));
        let snapshot = model.snapshot(1, &[pin("notes", &["notes.app"])], present);
        assert_eq!(keys(&snapshot), ["pin:notes", "app:c:\\apps\\word.exe"]);
        assert!(snapshot.items[0].windows.is_empty());
    }

    #[test]
    fn windows_group_by_aumid_before_path() {
        let mut model = TaskbarModel::default();
        model.upsert(window(1, "A", aumid("Vendor.App", "C:/a/host.exe")));
        model.upsert(window(2, "B", aumid("Vendor.App", "C:/b/host.exe")));
        model.upsert(window(3, "C", exe("C:/a/host.exe")));
        let snapshot = model.snapshot(1, &[], present);
        assert_eq!(keys(&snapshot), ["app:vendor.app", "app:c:\\a\\host.exe"]);
        assert_eq!(snapshot.items[0].windows.len(), 2);
    }

    #[test]
    fn running_windows_join_their_pin_by_aumid_or_path() {
        let mut model = TaskbarModel::default();
        model.upsert(window(
            1,
            "Terminal",
            aumid("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "C:/x/wt.exe"),
        ));
        model.upsert(window(2, "cmd", exe("C:/Windows/System32/cmd.exe")));
        let pins = [
            pin("terminal", &["microsoft.windowsterminal_8wekyb3d8bbwe!app"]),
            pin("cmd", &["c:\\windows\\system32\\cmd.exe"]),
        ];
        let snapshot = model.snapshot(1, &pins, present);
        assert_eq!(keys(&snapshot), ["pin:terminal", "pin:cmd"]);
        assert_eq!(snapshot.items[0].windows[0].id, 1);
        assert_eq!(snapshot.items[1].windows[0].id, 2);
    }

    #[test]
    fn unpinned_apps_keep_first_appearance_order() {
        let mut model = TaskbarModel::default();
        model.upsert(window(9, "B", exe("b.exe")));
        model.upsert(window(3, "A", exe("a.exe")));
        model.upsert(window(5, "B2", exe("b.exe")));
        let snapshot = model.snapshot(1, &[], present);
        assert_eq!(keys(&snapshot), ["app:b.exe", "app:a.exe"]);
        let ids: Vec<_> = snapshot.items[0].windows.iter().map(|w| w.id).collect();
        assert_eq!(ids, [9, 5]);
    }

    #[test]
    fn window_without_identity_gets_its_own_item() {
        let mut model = TaskbarModel::default();
        model.upsert(window(7, "?", AppIdentity::default()));
        assert_eq!(keys(&model.snapshot(1, &[], present)), ["window:7"]);
    }

    #[test]
    fn upsert_reports_changes_only() {
        let mut model = TaskbarModel::default();
        assert!(model.upsert(window(1, "A", exe("a.exe"))));
        assert!(!model.upsert(window(1, "A", exe("a.exe"))));
        assert!(model.upsert(window(1, "A2", exe("a.exe"))));
    }

    #[test]
    fn foreground_ignores_unknown_windows_and_ends_flashing() {
        let mut model = TaskbarModel::default();
        model.upsert(window(1, "A", exe("a.exe")));
        model.set_foreground(Some(42));
        assert_eq!(model.foreground(), None);

        assert!(model.set_flashing(1));
        assert!(!model.set_flashing(1), "already flashing");
        model.set_foreground(Some(1));
        assert_eq!(model.foreground(), Some(1));
        let snapshot = model.snapshot(1, &[], present);
        assert!(!snapshot.items[0].windows[0].flashing);
        assert!(!model.set_flashing(1), "the active window does not flash");
    }

    #[test]
    fn removing_the_foreground_window_clears_it() {
        let mut model = TaskbarModel::default();
        model.upsert(window(1, "A", exe("a.exe")));
        model.set_foreground(Some(1));
        model.remove(1);
        assert_eq!(model.foreground(), None);
    }

    #[test]
    fn retain_drops_dead_windows() {
        let mut model = TaskbarModel::default();
        model.upsert(window(1, "A", exe("a.exe")));
        model.upsert(window(2, "B", exe("b.exe")));
        model.set_foreground(Some(2));
        model.retain(|id| id == 1);
        assert!(model.contains(1) && !model.contains(2));
        assert_eq!(model.foreground(), None);
    }

    #[test]
    fn last_active_follows_activation_order() {
        let mut model = TaskbarModel::default();
        model.upsert(window(1, "A", exe("a.exe")));
        model.upsert(window(2, "A", exe("a.exe")));
        model.set_foreground(Some(2));
        model.set_foreground(Some(1));
        assert!(model.last_active(1) > model.last_active(2));
        assert!(model.last_active(2) > 0);
    }

    #[test]
    fn most_recent_restored_skips_minimized_and_never_active_windows() {
        let mut model = TaskbarModel::default();
        assert_eq!(model.most_recent_restored(), None);
        model.upsert(window(1, "A", exe("a.exe")));
        model.upsert(window(2, "B", exe("b.exe")));
        model.upsert(window(3, "C", exe("c.exe")));
        assert_eq!(model.most_recent_restored(), None);
        model.set_foreground(Some(1));
        model.set_foreground(Some(2));
        assert_eq!(model.most_recent_restored(), Some(2));
        model.update_state(2, "B".into(), true);
        assert_eq!(model.most_recent_restored(), Some(1));
        model.remove(1);
        assert_eq!(model.most_recent_restored(), None);
    }
}
