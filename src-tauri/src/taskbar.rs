//! ARC taskbar service (Phase 4, ARCHITECTURE §5.2).
//!
//! ```text
//! arc-shell-events (hooks) ──bounded 1024──▶ arc-taskbar (COM STA)
//!     TaskbarModel ─ snapshot ─ diff ─▶ arc://taskbar/delta → ARC Dock
//! ```
//!
//! The hook thread only forwards window handles. This thread reads window
//! details, resolves identities, names and icons, coalesces bursts for
//! 32 ms and publishes a revisioned delta when what the Dock shows changed.
//! If the queue overflows, the next batch does a full `EnumWindows` resync.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use arc_contracts::{LaunchTarget, PinnedApp, TaskbarSnapshot, WindowId, events};
use arc_core::taskbar::{
    AppIdentity, AppPresentation, ObservedWindow, PinnedEntry, TaskbarModel, diff, normalize_aumid,
    normalize_path,
};
use arc_platform_windows::RawHwnd;
use arc_platform_windows::shell::{self, ShellTarget};
use arc_platform_windows::shell_events::{ShellEvent, ShellEvents};
use arc_platform_windows::taskbar as win;
use arc_platform_windows::worker::ComApartment;
use tauri::{AppHandle, Manager};

use crate::dock;
use crate::guard::{self, Guard};
use crate::state::AppState;
use crate::system::SystemService;

/// Queue between the hook thread and the taskbar thread (ADR-0006).
const QUEUE_CAPACITY: usize = 1024;
/// Window for coalescing bursts (title changes, app start-up).
const COALESCE: Duration = Duration::from_millis(32);

enum Input {
    Shell(ShellEvent),
    /// Pins or other configuration changed.
    Refresh,
}

/// State shared with commands and the icon protocol.
#[derive(Debug, Default)]
struct Shared {
    snapshot: TaskbarSnapshot,
    /// Window id → activation recency, for click decisions.
    recency: HashMap<WindowId, u64>,
    /// Icon hash → what to extract the icon from (unpinned apps).
    icons: HashMap<String, ShellTarget>,
    /// Item key → how to start another instance (unpinned apps).
    launch: HashMap<String, ShellTarget>,
}

#[derive(Debug)]
pub struct TaskbarService {
    tx: SyncSender<Input>,
    shared: Arc<Mutex<Shared>>,
    // Dropped first: stops the hooks, then the taskbar thread sees the
    // channel close.
    events: Option<ShellEvents>,
    thread: Option<JoinHandle<()>>,
}

impl TaskbarService {
    pub fn start(app: AppHandle) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<Input>(QUEUE_CAPACITY);
        let shared = Arc::new(Mutex::new(Shared::default()));
        let overflow = Arc::new(AtomicBool::new(false));

        let app_for_sink = app.clone();
        let thread = {
            let shared = Arc::clone(&shared);
            let overflow = Arc::clone(&overflow);
            std::thread::Builder::new()
                .name("arc-taskbar".into())
                .spawn(move || run(app, rx, shared, overflow))?
        };

        let sink_tx = tx.clone();
        let sink_app = app_for_sink;
        let events = ShellEvents::start(Box::new(move |event| {
            // Not about windows: ARC Guard, Explorer restarts, power. Runs on
            // the hook thread, so it only posts work, except at session end.
            match event {
                ShellEvent::Changed(h) => {
                    if let Some(guard) = sink_app.try_state::<Arc<Guard>>() {
                        guard.on_window_shown(h);
                    }
                }
                ShellEvent::TaskbarCreated => {
                    let app = sink_app.clone();
                    let _ = sink_app.run_on_main_thread(move || {
                        tracing::info!("Explorer recreated the taskbar");
                        app.state::<Arc<Guard>>().on_taskbar_created();
                        dock::on_explorer_restart(&app);
                        guard::emit_status(&app);
                    });
                    return true;
                }
                ShellEvent::RecoveryHotkey => {
                    let app = sink_app.clone();
                    let _ =
                        sink_app.run_on_main_thread(move || guard::restore_standard_taskbar(&app));
                    return true;
                }
                ShellEvent::EndSession => {
                    // The process may end as soon as this returns.
                    tracing::info!("session ending; restoring the Windows taskbar");
                    if let Some(guard) = sink_app.try_state::<Arc<Guard>>() {
                        guard.restore();
                    }
                    return true;
                }
                ShellEvent::PowerChanged => {
                    if let Some(system) = sink_app.try_state::<SystemService>() {
                        system.refresh();
                    }
                    return true;
                }
                ShellEvent::Destroyed(_) | ShellEvent::Foreground(_) | ShellEvent::Flash(_) => {}
            }
            match sink_tx.try_send(Input::Shell(event)) {
                Ok(()) => true,
                Err(TrySendError::Full(_)) => {
                    overflow.store(true, Ordering::Relaxed);
                    false
                }
                Err(TrySendError::Disconnected(_)) => false,
            }
        }))?;

        Ok(Self {
            tx,
            shared,
            events: Some(events),
            thread: Some(thread),
        })
    }

    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn snapshot(&self) -> TaskbarSnapshot {
        self.shared().snapshot.clone()
    }

    pub fn recency(&self, id: WindowId) -> u64 {
        self.shared().recency.get(&id).copied().unwrap_or(0)
    }

    pub fn icon_target(&self, hash: &str) -> Option<ShellTarget> {
        self.shared().icons.get(hash).cloned()
    }

    pub fn launch_target(&self, key: &str) -> Option<ShellTarget> {
        self.shared().launch.get(key).cloned()
    }

    /// Re-reads the configuration (pins) and republishes.
    pub fn refresh(&self) {
        let _ = self.tx.try_send(Input::Refresh);
    }
}

impl Drop for TaskbarService {
    fn drop(&mut self) {
        drop(self.events.take());
        // The sink's sender died with the hooks; ours is the last one.
        let (closed, _) = mpsc::sync_channel(1);
        self.tx = closed;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn hash_hex(value: &impl Hash) -> String {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn identity_of(info: &win::WindowInfo) -> AppIdentity {
    AppIdentity {
        aumid: info.aumid.clone(),
        exe_path: info.exe_path.clone(),
    }
}

/// Name, icon and launch target of an unpinned app, resolved once per app.
#[derive(Debug, Clone)]
struct Resolved {
    presentation: AppPresentation,
    target: Option<ShellTarget>,
}

fn resolve_app(identity: &AppIdentity, fallback_title: &str) -> Resolved {
    // An AUMID Windows can resolve (packaged apps, apps with a Start entry)
    // gives the same name and icon as the Windows taskbar.
    let by_aumid = identity.aumid.as_ref().and_then(|aumid| {
        let target = ShellTarget::AppUserModelId(aumid.clone());
        shell::display_name(&target).ok().map(|name| (name, target))
    });
    let (name, target) = match by_aumid {
        Some((name, target)) => (name, Some(target)),
        None => {
            let target = identity.exe_path.clone().map(ShellTarget::Path);
            let name = identity
                .exe_path
                .as_deref()
                .and_then(win::file_description)
                .or_else(|| {
                    identity.exe_path.as_deref().and_then(|p| {
                        std::path::Path::new(p)
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                    })
                })
                .unwrap_or_else(|| fallback_title.to_owned());
            (name, target)
        }
    };
    let hash = target.as_ref().map(hash_hex).unwrap_or_default();
    Resolved {
        presentation: AppPresentation {
            name,
            icon: if hash.is_empty() {
                String::new()
            } else {
                format!("app/{hash}")
            },
            icon_version: hash,
        },
        target,
    }
}

fn resolve_pins(pins: &[PinnedApp]) -> Vec<PinnedEntry> {
    pins.iter()
        .map(|pin| {
            let target = dock::shell_target(&pin.target);
            let shell_name = shell::display_name(&target);
            let mut match_keys = Vec::new();
            match &pin.target {
                LaunchTarget::AppUserModelId { id } => {
                    match_keys.push(normalize_aumid(id));
                    // Unpackaged apps in Start point at an executable.
                    if let Some(path) = win::apps_folder_target(id).filter(|p| p.contains(":\\")) {
                        match_keys.push(normalize_path(&path));
                    }
                }
                LaunchTarget::Path { .. } => {
                    if let Ok(path) = target.parsing_name() {
                        match_keys.push(normalize_path(&path));
                    }
                }
            }
            PinnedEntry {
                id: pin.id.clone(),
                available: shell_name.is_ok(),
                name: pin
                    .name
                    .clone()
                    .or_else(|| shell_name.ok())
                    .unwrap_or_else(|| pin.id.clone()),
                icon_version: dock::icon_version(&pin.target),
                match_keys,
            }
        })
        .collect()
}

struct Worker {
    app: AppHandle,
    shared: Arc<Mutex<Shared>>,
    model: TaskbarModel,
    resolved: HashMap<String, Resolved>,
    pins_source: Option<Vec<PinnedApp>>,
    pins: Vec<PinnedEntry>,
}

impl Worker {
    /// Tracks a window; returns whether a known window left the taskbar.
    fn observe(&mut self, h: RawHwnd) -> bool {
        let id = win::window_id(h);
        if !win::is_taskbar_window(h) {
            return self.model.remove(id);
        }
        // Identity is resolved once; UWP frames are re-resolved until their
        // app's CoreWindow is attached.
        let needs_identity = match self.model.identity(id) {
            None => true,
            Some(identity) => identity
                .exe_path
                .as_deref()
                .is_some_and(|p| p.to_lowercase().ends_with("\\applicationframehost.exe")),
        };
        if needs_identity {
            if let Some(info) = win::describe(h) {
                self.model.upsert(ObservedWindow {
                    id,
                    title: info.title.clone(),
                    minimized: info.minimized,
                    identity: identity_of(&info),
                });
            }
        } else {
            self.model
                .update_state(id, win::title(h), win::is_minimized(h));
        }
        false
    }

    /// After a window closed or hid, Windows may activate ARC Dock (topmost,
    /// first in z-order). Pass the activation on to the most recently used
    /// window instead, as the Windows taskbar does.
    fn hand_off_stray_focus(&mut self) {
        if !dock::holds_stray_focus(&self.app) {
            return;
        }
        let Some(id) = self.model.most_recent_restored() else {
            return;
        };
        match win::activate(win::from_window_id(id)) {
            Ok(()) => self.model.set_foreground(Some(id)),
            Err(err) => tracing::debug!(error = %err, "could not pass the activation on"),
        }
    }

    fn resync(&mut self) {
        let alive: HashSet<WindowId> = win::enumerate()
            .into_iter()
            .filter(|h| win::is_taskbar_window(*h))
            .map(|h| {
                self.observe(h);
                win::window_id(h)
            })
            .collect();
        self.model.retain(|id| alive.contains(&id));
        self.set_foreground(win::foreground());
    }

    fn set_foreground(&mut self, h: Option<RawHwnd>) {
        let id = h.and_then(|h| {
            let direct = win::window_id(h);
            if self.model.contains(direct) {
                return Some(direct);
            }
            let owner = win::window_id(win::root_owner(h));
            self.model.contains(owner).then_some(owner)
        });
        self.model.set_foreground(id);
    }

    fn refresh_pins(&mut self) {
        let pins = self.app.state::<AppState>().config().dock.pinned.clone();
        if self.pins_source.as_ref() != Some(&pins) {
            self.pins = resolve_pins(&pins);
            self.pins_source = Some(pins);
        }
    }

    fn publish(&mut self) {
        self.refresh_pins();

        // Resolve names and icons of apps seen for the first time.
        let new: Vec<(String, AppIdentity)> = self
            .model
            .identities()
            .filter_map(|identity| identity.key().map(|k| (k, identity.clone())))
            .filter(|(key, _)| !self.resolved.contains_key(key))
            .collect();
        for (key, identity) in new {
            let resolved = resolve_app(&identity, "");
            self.resolved.insert(key, resolved);
        }

        let mut shared = self
            .shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let rev = shared.snapshot.rev.wrapping_add(1);
        let resolved = &self.resolved;
        let next = self.model.snapshot(rev, &self.pins, |identity| {
            identity
                .key()
                .and_then(|k| resolved.get(&k))
                .map(|r| r.presentation.clone())
                .unwrap_or_else(|| AppPresentation {
                    name: String::new(),
                    icon: String::new(),
                    icon_version: String::new(),
                })
        });
        let Some(delta) = diff(&shared.snapshot, &next) else {
            return;
        };

        shared.recency = next
            .items
            .iter()
            .flat_map(|i| i.windows.iter())
            .map(|w| (w.id, self.model.last_active(w.id)))
            .collect();
        shared.icons.clear();
        shared.launch.clear();
        for item in next.items.iter().filter(|i| i.pin_id.is_none()) {
            let Some(r) = item
                .key
                .strip_prefix("app:")
                .and_then(|k| self.resolved.get(k))
            else {
                continue;
            };
            if let Some(target) = &r.target {
                shared
                    .icons
                    .insert(r.presentation.icon_version.clone(), target.clone());
                shared.launch.insert(item.key.clone(), target.clone());
            }
        }
        shared.snapshot = next;
        drop(shared);

        dock::emit_to_docks(&self.app, events::TASKBAR_DELTA, &delta);
    }
}

fn run(app: AppHandle, rx: Receiver<Input>, shared: Arc<Mutex<Shared>>, overflow: Arc<AtomicBool>) {
    let _com = ComApartment::enter();
    let mut worker = Worker {
        app,
        shared,
        model: TaskbarModel::default(),
        resolved: HashMap::new(),
        pins_source: None,
        pins: Vec::new(),
    };
    let started = Instant::now();
    worker.resync();
    worker.publish();
    tracing::info!(
        elapsed_ms = started.elapsed().as_millis() as u64,
        items = worker
            .shared
            .lock()
            .map(|s| s.snapshot.items.len())
            .unwrap_or(0),
        "taskbar ready"
    );
    let mut shell_surface: Option<arc_platform_windows::PxRect> = None;

    while let Ok(first) = rx.recv() {
        let mut batch = vec![first];
        let deadline = Instant::now() + COALESCE;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(remaining) {
                Ok(input) => batch.push(input),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }

        if overflow.swap(false, Ordering::Relaxed) {
            tracing::warn!("taskbar event queue overflowed; resynchronizing");
            worker.resync();
            worker.publish();
            continue;
        }

        let mut changed: Vec<RawHwnd> = Vec::new();
        let mut foreground: Option<Option<RawHwnd>> = None;
        let mut flashes: Vec<RawHwnd> = Vec::new();
        let mut removed = false;
        for input in batch {
            match input {
                Input::Shell(ShellEvent::Changed(h)) => changed.push(h),
                Input::Shell(ShellEvent::Destroyed(h)) => {
                    removed |= worker.model.remove(win::window_id(h));
                }
                Input::Shell(ShellEvent::Foreground(h)) => foreground = Some(Some(h)),
                Input::Shell(ShellEvent::Flash(h)) => flashes.push(h),
                // Handled on the hook thread (see `TaskbarService::start`).
                Input::Shell(
                    ShellEvent::TaskbarCreated
                    | ShellEvent::RecoveryHotkey
                    | ShellEvent::EndSession
                    | ShellEvent::PowerChanged,
                )
                | Input::Refresh => {}
            }
        }
        changed.sort_unstable_by_key(|h| h.0);
        changed.dedup();
        for h in changed {
            removed |= worker.observe(h);
        }
        if let Some(h) = foreground {
            // A newly activated window may not have been seen yet.
            if let Some(h) = h {
                worker.observe(win::root_owner(h));
                // A click outside closes unpinned ARC Panels.
                let app = worker.app.clone();
                let _ = worker
                    .app
                    .run_on_main_thread(move || crate::panels::on_foreground(&app, h));
            }
            worker.set_foreground(h.or_else(win::foreground));
        }
        if removed {
            worker.hand_off_stray_focus();
        }
        for h in flashes {
            worker.model.set_flashing(win::window_id(h));
        }
        // Start, Search and the notification centre: the Dock steps aside
        // while one overlaps it (they arrive as foreground or cloak changes).
        let surface = win::foreground().and_then(win::open_shell_surface);
        if surface != shell_surface {
            shell_surface = surface;
            let app = worker.app.clone();
            let _ = worker
                .app
                .run_on_main_thread(move || dock::on_shell_surface(&app, surface));
        }
        worker.publish();
    }
}
