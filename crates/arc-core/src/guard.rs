//! ARC Guard decisions (ADR-0005): what to change on the standard Windows
//! taskbar when moving between replacement levels, and what to undo after a
//! crash. Pure logic plus a tiny state file; the Windows calls live in
//! `arc-platform-windows::native_taskbar`.
//!
//! The record is written **before** ARC changes the taskbar and cleared
//! **after** it restored it. A record that is not `Coexist` at start-up
//! therefore means the last session ended without restoring (crash, killed
//! process, power loss).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use arc_contracts::ReplacementLevel;
use serde::{Deserialize, Serialize};

/// What ARC Guard changed on this machine, persisted in `guard.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GuardRecord {
    /// The level whose changes are currently applied.
    pub applied: ReplacementLevel,
    /// The user's auto-hide setting before ARC first changed it.
    pub original_autohide: Option<bool>,
}

impl GuardRecord {
    /// The last session left changes behind.
    pub fn needs_recovery(&self) -> bool {
        self.applied != ReplacementLevel::Coexist
    }
}

/// Steps to reach a level, in order: persist `record` first when it is
/// dirty, then change the taskbar, then persist when it is clean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transition {
    /// Set the auto-hide setting to this value (`None`: leave it).
    pub autohide: Option<bool>,
    /// Show (`true`) or hide (`false`) Explorer's taskbar windows.
    pub taskbar_visible: bool,
    /// The record after the transition.
    pub record: GuardRecord,
}

impl Transition {
    /// Whether the record must be written before touching the taskbar.
    pub fn record_first(&self) -> bool {
        self.record.needs_recovery()
    }
}

/// How to go from what `record` says is applied to `target`, given the
/// current auto-hide setting.
pub fn transition(
    record: GuardRecord,
    target: ReplacementLevel,
    current_autohide: bool,
) -> Transition {
    match target {
        ReplacementLevel::Coexist => Transition {
            autohide: record
                .original_autohide
                .filter(|original| *original != current_autohide),
            taskbar_visible: true,
            record: GuardRecord::default(),
        },
        ReplacementLevel::AutoHide | ReplacementLevel::Hidden => {
            // Remember the user's setting only the first time ARC changes it.
            let original = record.original_autohide.or(Some(current_autohide));
            Transition {
                autohide: (!current_autohide).then_some(true),
                taskbar_visible: target == ReplacementLevel::AutoHide,
                record: GuardRecord {
                    applied: target,
                    original_autohide: original,
                },
            }
        }
    }
}

/// The level ARC Guard should apply now.
pub fn effective_level(configured: ReplacementLevel, safe_mode: bool) -> ReplacementLevel {
    if safe_mode {
        ReplacementLevel::Coexist
    } else {
        configured
    }
}

/// `guard.json`: read leniently, written atomically.
#[derive(Debug, Clone)]
pub struct GuardFile {
    path: PathBuf,
}

impl GuardFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// A missing file means nothing was changed. An unreadable file is
    /// treated as "something may have been changed": ARC then restores the
    /// taskbar to visible without touching auto-hide (the original value is
    /// unknown).
    pub fn load(&self) -> GuardRecord {
        match fs::read_to_string(&self.path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|err| {
                tracing::warn!(error = %err, "guard.json is unreadable; assuming changes were left");
                GuardRecord {
                    applied: ReplacementLevel::Hidden,
                    original_autohide: None,
                }
            }),
            Err(err) if err.kind() == io::ErrorKind::NotFound => GuardRecord::default(),
            Err(err) => {
                tracing::warn!(error = %err, "guard.json cannot be read; assuming changes were left");
                GuardRecord {
                    applied: ReplacementLevel::Hidden,
                    original_autohide: None,
                }
            }
        }
    }

    pub fn save(&self, record: &GuardRecord) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(&serde_json::to_vec_pretty(record).map_err(io::Error::other)?)?;
            file.sync_all()?;
        }
        fs::rename(&tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ReplacementLevel::{AutoHide, Coexist, Hidden};

    const CLEAN: GuardRecord = GuardRecord {
        applied: Coexist,
        original_autohide: None,
    };

    #[test]
    fn auto_hide_remembers_the_users_setting_and_is_recorded_first() {
        let t = transition(CLEAN, AutoHide, false);
        assert_eq!(t.autohide, Some(true));
        assert!(t.taskbar_visible);
        assert_eq!(t.record.original_autohide, Some(false));
        assert!(t.record_first());
    }

    #[test]
    fn a_user_who_already_auto_hides_keeps_it_after_restore() {
        let on = transition(CLEAN, AutoHide, true);
        assert_eq!(on.autohide, None);
        let off = transition(on.record, Coexist, true);
        assert_eq!(off.autohide, None);
        assert_eq!(off.record, GuardRecord::default());
    }

    #[test]
    fn restore_puts_auto_hide_back_and_shows_the_taskbar_last() {
        let hidden = transition(CLEAN, Hidden, false);
        assert!(!hidden.taskbar_visible);
        let back = transition(hidden.record, Coexist, true);
        assert_eq!(back.autohide, Some(false));
        assert!(back.taskbar_visible);
        assert!(!back.record_first());
    }

    #[test]
    fn moving_between_levels_keeps_the_first_original() {
        let first = transition(CLEAN, AutoHide, false);
        // Auto-hide is on now; the original must stay "off".
        let second = transition(first.record, Hidden, true);
        assert_eq!(second.record.original_autohide, Some(false));
        assert_eq!(second.autohide, None);
        let back = transition(second.record, AutoHide, true);
        assert!(back.taskbar_visible);
        assert_eq!(back.record.original_autohide, Some(false));
    }

    #[test]
    fn unknown_original_only_shows_the_taskbar() {
        let unknown = GuardRecord {
            applied: Hidden,
            original_autohide: None,
        };
        assert!(unknown.needs_recovery());
        let t = transition(unknown, Coexist, true);
        assert_eq!(t.autohide, None);
        assert!(t.taskbar_visible);
    }

    #[test]
    fn safe_mode_forces_coexist() {
        assert_eq!(effective_level(Hidden, true), Coexist);
        assert_eq!(effective_level(AutoHide, false), AutoHide);
    }

    #[test]
    fn file_round_trips_and_tolerates_damage() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = GuardFile::new(dir.path().join("guard.json"));
        assert_eq!(file.load(), GuardRecord::default());

        let record = GuardRecord {
            applied: AutoHide,
            original_autohide: Some(false),
        };
        file.save(&record).expect("save");
        assert_eq!(file.load(), record);

        std::fs::write(file.path(), "{ not json").expect("write");
        let damaged = file.load();
        assert!(damaged.needs_recovery());
        assert_eq!(damaged.original_autohide, None);
    }
}
