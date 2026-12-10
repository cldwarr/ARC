//! ARC Guard (ADR-0005): applies the configured replacement level to the
//! standard Windows taskbar and makes sure it always comes back.
//!
//! Recovery paths, from most to least automatic:
//! 1. Normal exit, end of session (`WM_ENDSESSION`), panic → restored here.
//! 2. Crash or killed process → `guard.json` is still dirty; the next start
//!    restores the taskbar and starts in Safe Mode.
//! 3. The recovery hotkey ([`shell_events::RECOVERY_HOTKEY`]), the tray menu,
//!    ARC Studio, or `arc.exe --restore-taskbar` (Start menu shortcut).
//! 4. Without ARC: restart Explorer, or turn off auto-hide in Settings
//!    (README).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use arc_contracts::{GuardStatus, ReplacementLevel, events};
use arc_core::guard::{GuardFile, GuardRecord, effective_level, transition};
use arc_platform_windows::RawHwnd;
use arc_platform_windows::{native_taskbar, shell_events};
use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;

/// If Explorer shows its taskbar again this often, level 2 gives up and
/// falls back to level 1 instead of fighting Explorer (flicker).
const RESHOW_LIMIT: usize = 12;
const RESHOW_WINDOW: Duration = Duration::from_secs(10);

#[derive(Debug)]
struct State {
    record: GuardRecord,
    safe_mode: bool,
    recovered: bool,
    error: Option<String>,
    shortcut: Option<String>,
    /// Level 2 failed this session; level 1 is used instead.
    hidden_unavailable: bool,
    reshows: Vec<Instant>,
}

#[derive(Debug)]
pub struct Guard {
    file: GuardFile,
    state: Mutex<State>,
    /// Level 2 is applied (fast check from event callbacks).
    hiding: AtomicBool,
}

static PANIC_GUARD: OnceLock<Arc<Guard>> = OnceLock::new();

impl Guard {
    /// Reads `guard.json` and undoes changes a previous session left behind.
    /// After such a recovery the session runs in Safe Mode.
    pub fn startup(file: GuardFile, safe_mode: bool) -> Arc<Self> {
        let record = file.load();
        let guard = Arc::new(Self {
            file,
            state: Mutex::new(State {
                record,
                safe_mode,
                recovered: false,
                error: None,
                shortcut: None,
                hidden_unavailable: false,
                reshows: Vec::new(),
            }),
            hiding: AtomicBool::new(false),
        });
        if record.needs_recovery() {
            tracing::warn!(
                ?record,
                "the previous session did not restore the Windows taskbar; restoring and starting in Safe Mode"
            );
            let mut st = guard.lock();
            match guard.go(&mut st, ReplacementLevel::Coexist) {
                Ok(()) => st.recovered = true,
                Err(err) => {
                    tracing::error!(error = %err, "could not restore the Windows taskbar");
                    st.error = Some(err);
                }
            }
            st.safe_mode = true;
        }
        guard
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Restores the taskbar if ARC panics (best effort, chained before the
    /// existing panic hook).
    pub fn install_panic_restore(self: &Arc<Self>) {
        let _ = PANIC_GUARD.set(Arc::clone(self));
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // A widget provider's panic is caught by its supervisor; ARC goes on.
            if !arc_widgets::runtime::panic_is_contained()
                && let Some(guard) = PANIC_GUARD.get()
            {
                guard.emergency_restore();
            }
            previous(info);
        }));
    }

    /// Restores without waiting for the lock (a panic may hold it).
    fn emergency_restore(&self) {
        native_taskbar::set_visible(true);
        if let Ok(mut st) = self.state.try_lock() {
            let _ = self.go(&mut st, ReplacementLevel::Coexist);
        }
    }

    /// Moves the taskbar to `target`, persisting the record around the change.
    fn go(&self, st: &mut State, target: ReplacementLevel) -> Result<(), String> {
        let current = native_taskbar::autohide()
            .map_err(|e| format!("панель задач Windows недоступна (Проводник не запущен?): {e}"))?;
        let t = transition(st.record, target, current);
        let save = |record: &GuardRecord| {
            self.file
                .save(record)
                .map_err(|e| format!("не удалось записать {}: {e}", self.file.path().display()))
        };
        if t.record_first() {
            save(&t.record)?;
        }
        if let Some(on) = t.autohide {
            native_taskbar::set_autohide(on).map_err(|e| e.to_string())?;
        }
        native_taskbar::set_visible(t.taskbar_visible);
        if !t.record_first() {
            save(&t.record)?;
        }
        st.record = t.record;
        self.hiding
            .store(target == ReplacementLevel::Hidden, Ordering::Relaxed);
        tracing::info!(level = ?target, autohide = ?t.autohide, "Windows taskbar level applied");
        Ok(())
    }

    /// Applies the configured level, honouring Safe Mode and a level 2 that
    /// failed this session.
    pub fn apply(&self, configured: ReplacementLevel) {
        let mut st = self.lock();
        let mut target = effective_level(configured, st.safe_mode);
        if target == ReplacementLevel::Hidden && st.hidden_unavailable {
            target = ReplacementLevel::AutoHide;
        }
        // Level 2 is re-applied every time: Explorer may have shown its windows.
        if st.record.applied == target && target != ReplacementLevel::Hidden {
            return;
        }
        match self.go(&mut st, target) {
            Ok(()) => {
                if !st.hidden_unavailable {
                    st.error = None;
                }
            }
            Err(err) => {
                tracing::error!(error = %err, ?target, "could not apply the taskbar level");
                st.error = Some(err);
            }
        }
    }

    /// Back to the standard taskbar for this session (exit, end of session).
    pub fn restore(&self) {
        let mut st = self.lock();
        if let Err(err) = self.go(&mut st, ReplacementLevel::Coexist) {
            tracing::error!(error = %err, "could not restore the Windows taskbar");
            st.error = Some(err);
        }
    }

    /// Enters or leaves Safe Mode for this session.
    pub fn set_safe_mode(&self, on: bool, configured: ReplacementLevel) {
        self.lock().safe_mode = on;
        tracing::info!(safe_mode = on, "Safe Mode changed");
        self.apply(configured);
    }

    pub fn safe_mode(&self) -> bool {
        self.lock().safe_mode
    }

    /// Explorer restarted: the new taskbar windows are visible again.
    pub fn on_taskbar_created(&self) {
        if self.hiding.load(Ordering::Relaxed) {
            tracing::info!("Explorer recreated the taskbar; hiding it again");
            native_taskbar::set_visible(false);
        }
    }

    /// A window was shown. At level 2, Explorer showing its taskbar is undone,
    /// unless it keeps doing so (then level 2 is reported as unavailable).
    pub fn on_window_shown(&self, window: RawHwnd) {
        if !self.hiding.load(Ordering::Relaxed)
            || !native_taskbar::is_taskbar(window)
            || !native_taskbar::is_visible(window)
        {
            return;
        }
        let mut st = self.lock();
        let now = Instant::now();
        st.reshows
            .retain(|t| now.duration_since(*t) < RESHOW_WINDOW);
        st.reshows.push(now);
        if st.reshows.len() <= RESHOW_LIMIT {
            native_taskbar::set_visible(false);
            return;
        }
        tracing::warn!("Explorer keeps showing the taskbar; level 2 is unavailable, using level 1");
        st.hidden_unavailable = true;
        st.reshows.clear();
        st.error = Some(
            "Windows снова и снова показывает панель задач, поэтому скрыть её нельзя. \
             До перезапуска ARC используется автоскрытие."
                .into(),
        );
        if let Err(err) = self.go(&mut st, ReplacementLevel::AutoHide) {
            st.error = Some(err);
        }
    }

    pub fn set_shortcut(&self, path: Option<PathBuf>) {
        self.lock().shortcut = path.map(|p| p.display().to_string());
    }

    pub fn status(&self, configured: ReplacementLevel) -> GuardStatus {
        let st = self.lock();
        GuardStatus {
            configured,
            applied: st.record.applied,
            safe_mode: st.safe_mode,
            recovered: st.recovered,
            recovery_hotkey: shell_events::recovery_hotkey_registered()
                .then(|| shell_events::RECOVERY_HOTKEY.to_owned()),
            recovery_shortcut: st.shortcut.clone(),
            error: st.error.clone(),
        }
    }
}

// ---- wiring with the app --------------------------------------------------

/// File name of the Start menu shortcut that restores the taskbar.
const SHORTCUT_NAME: &str = "Восстановить панель задач Windows.lnk";

/// Applies the configured level and tells ARC Studio. Creates the recovery
/// shortcut the first time a level other than Coexist is used.
pub fn sync(app: &AppHandle) {
    let configured = app.state::<AppState>().config().taskbar.replacement_level;
    let guard = app.state::<Arc<Guard>>();
    guard.apply(configured);
    if configured != ReplacementLevel::Coexist {
        ensure_shortcut(app, &guard);
    }
    // Safe Mode also stops ARC Tray hosting the notification area.
    crate::tray_icons::sync(app);
    emit_status(app);
}

pub fn emit_status(app: &AppHandle) {
    let configured = app.state::<AppState>().config().taskbar.replacement_level;
    let status = app.state::<Arc<Guard>>().status(configured);
    if let Some(tray) = app.try_state::<crate::tray::TrayItems>() {
        tray.set_safe_mode(status.safe_mode);
    }
    if let Err(err) = app.emit(events::GUARD_STATUS, &status) {
        tracing::debug!(error = %err, "guard status not delivered");
    }
}

/// The user asked for the standard taskbar back (hotkey, tray, shortcut):
/// the configuration returns to Coexist so it stays that way.
pub fn restore_standard_taskbar(app: &AppHandle) {
    tracing::info!("restoring the standard Windows taskbar on request");
    let state = app.state::<AppState>();
    match state.update_config(|c| c.taskbar.replacement_level = ReplacementLevel::Coexist) {
        Ok(config) => {
            if let Err(err) = app.emit(events::CONFIG_CHANGED, &config) {
                tracing::debug!(error = %err, "config change not delivered");
            }
        }
        Err(err) => tracing::error!(error = %err, "could not save the configuration"),
    }
    // Even if saving failed, the taskbar comes back now.
    app.state::<Arc<Guard>>().restore();
    emit_status(app);
}

fn ensure_shortcut(app: &AppHandle, guard: &Guard) {
    if guard.lock().shortcut.is_some() {
        return;
    }
    let link = match arc_platform_windows::known_folders::start_menu_programs() {
        Ok(dir) => dir.join("ARC").join(SHORTCUT_NAME),
        Err(err) => {
            tracing::warn!(error = %err, "Start menu folder unavailable; no recovery shortcut");
            return;
        }
    };
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => {
            tracing::warn!(error = %err, "cannot locate arc.exe; no recovery shortcut");
            return;
        }
    };
    if link.is_file() {
        guard.set_shortcut(Some(link));
        return;
    }
    let target = link.clone();
    // IShellLinkW needs COM: run it on the shell worker (STA).
    let result = app
        .state::<AppState>()
        .shell
        .call(Duration::from_secs(5), move || {
            arc_platform_windows::startup::write_shortcut(
                &target,
                &exe,
                "--restore-taskbar",
                "Вернуть стандартную панель задач Windows и выключить режим замены ARC",
            )
        });
    match result {
        Ok(Ok(())) => {
            tracing::info!(link = %link.display(), "recovery shortcut created");
            guard.set_shortcut(Some(link));
        }
        Ok(Err(err)) => tracing::warn!(error = %err, "could not create the recovery shortcut"),
        Err(err) => tracing::warn!(error = %err, "could not create the recovery shortcut"),
    }
}
