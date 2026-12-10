//! ARC Dock windows (ADR-0008), one per monitor that shows a Dock.
//!
//! Each window is transparent, topmost, non-activating and hidden from
//! Alt+Tab. Its size and the hit-testable region come from the frontend's
//! [`DockLayout`]; its position comes from ARC Core's layout engine on the
//! window's monitor. Every Dock is also a documented app bar: it hears about
//! full-screen apps (and then hides) and, when the user asks, reserves its
//! strip of the screen. Display changes reposition the Docks — no polling.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::time::Duration;

use arc_contracts::{
    ArcConfig, DockDisplays, DockLayout, DockPinnedItem, DockState, LaunchTarget, ThemePreference,
    events,
};
use arc_core::layout::{MonitorGeometry, RectPx, place_dock};
use arc_platform_windows::display::{self, MonitorInfo};
use arc_platform_windows::shell::{self, ShellTarget};
use arc_platform_windows::window::{self, Backdrop, RegionShape, WindowNotice};
use arc_platform_windows::{PxRect, RawHwnd, appbar, taskbar as win};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::state::AppState;

/// Every Dock window label starts with this; the rest names the monitor.
pub const LABEL_PREFIX: &str = "dock-";
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(10);

pub fn is_dock_label(label: &str) -> bool {
    label.starts_with(LABEL_PREFIX)
}

/// `\\.\DISPLAY2` → `dock-display2`.
fn label_for(device: &str) -> String {
    let name: String = device
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    format!("{LABEL_PREFIX}{name}")
}

/// One Dock window.
#[derive(Debug)]
struct DockWindow {
    hwnd: RawHwnd,
    /// GDI device name of the monitor this Dock belongs to.
    device: String,
    /// The last layout reported by the frontend; reused on display changes.
    layout: Option<DockLayout>,
    shown: bool,
    /// The app-bar strip granted by the shell while space is reserved.
    reserved: Option<PxRect>,
    /// Hidden because a full-screen app covers its monitor.
    fullscreen_hidden: bool,
    /// Hidden while a shell surface (Start, Search, notification centre)
    /// overlaps it.
    shell_hidden: bool,
    /// The Dock body on screen (the window also holds transparent room for
    /// overlays and the hover lift, which shell surfaces may overlap freely).
    body: Option<PxRect>,
}

/// Native-side Dock state. Not persisted.
#[derive(Debug, Default)]
pub struct DockRuntime {
    windows: HashMap<String, DockWindow>,
    /// The DWM system backdrop is active (Windows 11 22H2+).
    system_backdrop: bool,
    /// The window that was in front before an ARC Dock menu took focus.
    focus_return: Option<RawHwnd>,
    /// A Dock menu holds the keyboard focus.
    menu_focus: bool,
    /// Dock windows being built on a worker thread right now.
    pending: HashSet<String>,
}

impl DockRuntime {
    fn hwnds(&self) -> impl Iterator<Item = RawHwnd> + '_ {
        self.windows.values().map(|w| w.hwnd)
    }
}

pub fn shell_target(target: &LaunchTarget) -> ShellTarget {
    match target {
        LaunchTarget::Path { path } => ShellTarget::Path(path.clone()),
        LaunchTarget::AppUserModelId { id } => ShellTarget::AppUserModelId(id.clone()),
    }
}

pub fn icon_version(target: &LaunchTarget) -> String {
    let mut hasher = DefaultHasher::new();
    target.hash(&mut hasher);
    format!("{:x}", hasher.finish())
}

pub fn native_theme(theme: ThemePreference) -> Option<Theme> {
    theme
        .is_dark()
        .map(|dark| if dark { Theme::Dark } else { Theme::Light })
}

/// Labels of the Dock windows that exist right now.
pub fn labels(app: &AppHandle) -> Vec<String> {
    app.state::<AppState>()
        .dock()
        .windows
        .keys()
        .cloned()
        .collect()
}

/// Whether at least one Dock window exists and is not hidden for a
/// full-screen app (widget providers pause otherwise).
pub fn any_visible(app: &AppHandle) -> bool {
    app.state::<AppState>()
        .dock()
        .windows
        .values()
        .any(|w| !w.fullscreen_hidden && !w.shell_hidden)
}

/// Sends `event` to every Dock window.
pub fn emit_to_docks<S: Serialize + Clone>(app: &AppHandle, event: &str, payload: &S) {
    for label in labels(app) {
        if let Err(err) = app.emit_to(label.as_str(), event, payload.clone()) {
            tracing::debug!(error = %err, label, event, "event not delivered to a Dock");
        }
    }
}

/// Monitors that should show a Dock, per the configuration.
fn wanted_monitors(config: &ArcConfig) -> Vec<MonitorInfo> {
    if !config.dock.enabled {
        return Vec::new();
    }
    let all = display::monitors();
    match config.dock.displays {
        DockDisplays::All => all,
        DockDisplays::Primary => all.into_iter().filter(|m| m.primary).take(1).collect(),
    }
}

/// Creates and destroys Dock windows to match the configuration and the
/// connected monitors, then repositions the remaining ones. Main thread.
pub fn sync(app: &AppHandle) {
    let config = app.state::<AppState>().config().clone();
    let wanted: HashMap<String, MonitorInfo> = wanted_monitors(&config)
        .into_iter()
        .map(|m| (label_for(&m.device), m))
        .collect();

    let stale: Vec<String> = labels(app)
        .into_iter()
        .filter(|label| !wanted.contains_key(label))
        .collect();
    for label in stale {
        destroy(app, &label);
    }

    // Building a WebView on the main thread while the event loop runs
    // deadlocks on Windows (wry#583): turning the Dock back on from ARC
    // Studio or the tray, or plugging in a monitor, froze its creation. The
    // window is built on a worker; its native setup runs on the main thread.
    let missing: Vec<(String, MonitorInfo)> = {
        let state = app.state::<AppState>();
        let mut dock = state.dock();
        let missing: Vec<_> = wanted
            .iter()
            .filter(|(label, _)| {
                !dock.windows.contains_key(*label)
                    && !dock.pending.contains(*label)
                    && app.get_webview_window(label).is_none()
            })
            .map(|(label, monitor)| (label.clone(), monitor.clone()))
            .collect();
        dock.pending
            .extend(missing.iter().map(|(label, _)| label.clone()));
        missing
    };
    if !missing.is_empty() {
        let worker = app.clone();
        let spawned = std::thread::Builder::new()
            .name("arc-dock-create".into())
            .spawn(move || {
                for (label, monitor) in missing {
                    let built = build_window(&worker, &label);
                    let app = worker.clone();
                    let dispatched = worker.run_on_main_thread(move || {
                        app.state::<AppState>().dock().pending.remove(&label);
                        match built {
                            Ok(window) => {
                                if let Err(err) = setup_window(&app, &label, &monitor, &window) {
                                    tracing::error!(error = %err, label, "failed to set up ARC Dock");
                                    let _ = window.destroy();
                                }
                            }
                            Err(err) => {
                                tracing::error!(error = %err, label, "failed to create ARC Dock");
                            }
                        }
                        // The configuration may have changed meanwhile.
                        sync(&app);
                    });
                    if let Err(err) = dispatched {
                        tracing::error!(error = %err, "ARC Dock setup not dispatched");
                    }
                }
            });
        if let Err(err) = spawned {
            tracing::error!(error = %err, "could not start creating ARC Dock");
            app.state::<AppState>().dock().pending.clear();
        }
    }
    reposition_all(app);
    crate::widgets::follow_docks(app);
}

fn destroy(app: &AppHandle, label: &str) {
    let removed = app.state::<AppState>().dock().windows.remove(label);
    if let Some(dock) = removed {
        tracing::info!(label, device = dock.device, "removing ARC Dock");
        appbar::remove(dock.hwnd);
    }
    if let Some(window) = app.get_webview_window(label) {
        if let Err(err) = window.destroy() {
            tracing::warn!(error = %err, label, "failed to destroy ARC Dock window");
        }
    }
}

/// Builds a Dock WebView. Never on the main thread (see [`sync`]).
fn build_window(app: &AppHandle, label: &str) -> anyhow::Result<WebviewWindow> {
    let theme = app.state::<AppState>().config().appearance.theme;
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::App("dock.html".into()))
        .title("ARC Dock")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .theme(native_theme(theme))
        .inner_size(400.0, 120.0)
        .additional_browser_args(crate::webview::browser_args())
        .build()?;
    Ok(window)
}

/// Native setup of a new Dock window. Main thread: the window subclass can
/// only be installed on the window's own thread.
fn setup_window(
    app: &AppHandle,
    label: &str,
    monitor: &MonitorInfo,
    window: &WebviewWindow,
) -> anyhow::Result<()> {
    let raw = RawHwnd(window.hwnd()?.0 as isize);
    window::make_non_activating_tool_window(raw)?;
    // Spike S1 (Phase 3): the DWM system backdrop ignores the window region
    // and paints the whole window rectangle, including the transparent
    // headroom kept for tooltips. Until ARC Dock uses a composition-based
    // window (DirectComposition / per-shape backdrop), it uses the CSS
    // material and the DWM backdrop stays off. The probe is kept so that
    // ADR-0008 can revisit this with one line.
    const USE_SYSTEM_BACKDROP: bool = false;
    let system_backdrop = USE_SYSTEM_BACKDROP
        && match window::set_backdrop(raw, Backdrop::Acrylic) {
            Ok(supported) => supported,
            Err(err) => {
                tracing::warn!(error = %err, "system backdrop unavailable, using CSS material");
                false
            }
        };

    // Registering as an app bar reserves nothing yet; it subscribes the
    // window to shell notifications (full-screen apps, other app bars).
    if let Err(err) = appbar::register(raw) {
        tracing::warn!(error = %err, "ARC Dock is not an app bar; full-screen apps will not hide it");
    }

    let handle = app.clone();
    window::watch_window(raw, move |notice| {
        tracing::debug!(?notice, "window notice");
        let app = handle.clone();
        // Never re-enter the window procedure synchronously.
        let _ = handle.run_on_main_thread(move || match notice {
            WindowNotice::FullScreen(open) => on_fullscreen(&app, open),
            WindowNotice::Topology
            | WindowNotice::WorkArea
            | WindowNotice::Dpi
            | WindowNotice::AppBarChanged => sync(&app),
        });
    })?;

    tracing::info!(
        label,
        device = monitor.device,
        system_backdrop,
        "ARC Dock window created"
    );
    let state = app.state::<AppState>();
    let mut dock = state.dock();
    dock.system_backdrop = system_backdrop;
    dock.windows.insert(
        label.to_owned(),
        DockWindow {
            hwnd: raw,
            device: monitor.device.clone(),
            layout: None,
            shown: false,
            reserved: None,
            fullscreen_hidden: false,
            shell_hidden: false,
            body: None,
        },
    );
    Ok(())
}

pub fn apply_theme(app: &AppHandle, theme: ThemePreference) {
    for label in labels(app) {
        if let Some(window) = app.get_webview_window(&label) {
            if let Err(err) = window.set_theme(native_theme(theme)) {
                tracing::warn!(error = %err, label, "failed to apply theme to ARC Dock");
            }
        }
    }
}

fn geometry(m: &MonitorInfo, work: PxRect) -> MonitorGeometry {
    let rect = |r: PxRect| RectPx::new(r.left, r.top, r.width(), r.height());
    MonitorGeometry {
        bounds: rect(m.bounds),
        work: rect(work),
        scale: m.scale(),
    }
}

/// Places the Dock window `label` for `layout`. Called from the
/// `dock_set_layout` command (main thread) and after display changes.
pub fn apply_layout(app: &AppHandle, label: &str, layout: DockLayout) -> anyhow::Result<()> {
    let state = app.state::<AppState>();
    let (alignment, edge_offset, reserve) = {
        let config = state.config();
        (
            config.dock.alignment,
            config.dock.edge_offset,
            config.dock.reserve_space,
        )
    };

    let mut dock = state.dock();
    let entry = dock
        .windows
        .get_mut(label)
        .ok_or_else(|| anyhow::anyhow!("ARC Dock window {label} is not created"))?;
    let raw = entry.hwnd;
    let monitor = display::monitors()
        .into_iter()
        .find(|m| m.device == entry.device)
        .ok_or_else(|| anyhow::anyhow!("monitor {} is gone", entry.device))?;
    let scale = monitor.scale();

    // With reserved space the Dock sits in its own app-bar strip; otherwise
    // in the work area left by the Windows taskbar and other app bars.
    let work = if reserve {
        let offset = (f64::from(edge_offset) * scale).ceil() as i32;
        let height = (layout.dock.height * scale).ceil() as i32 + 2 * offset;
        match appbar::reserve_bottom(raw, monitor.bounds, height, entry.reserved) {
            Ok(granted) => {
                entry.reserved = Some(granted);
                granted
            }
            Err(err) => {
                tracing::warn!(error = %err, "could not reserve space for ARC Dock");
                monitor.work
            }
        }
    } else {
        if entry.reserved.take().is_some() {
            // Give the strip back but stay registered for notifications.
            appbar::remove(raw);
            let _ = appbar::register(raw);
        }
        monitor.work
    };

    let placement = place_dock(&geometry(&monitor, work), &layout, alignment, edge_offset);
    let shapes: Vec<RegionShape> = placement
        .region
        .iter()
        .map(|r| RegionShape {
            x: r.rect.x,
            y: r.rect.y,
            width: r.rect.width,
            height: r.rect.height,
            radius: r.radius,
        })
        .collect();

    // Region first, so the full rectangle is never visible for a frame.
    window::set_region(raw, &shapes)?;
    let w = placement.window;
    let show = !entry.shown && !entry.fullscreen_hidden && !entry.shell_hidden;
    window::place_topmost(raw, w.x, w.y, w.width, w.height, show)?;
    if show {
        entry.shown = true;
        tracing::info!(
            elapsed_ms = state.started.elapsed().as_millis() as u64,
            label,
            dock = ?placement.dock,
            scale,
            "ARC Dock visible"
        );
        if let Err(err) = app.emit_to(label, events::DOCK_VISIBILITY, true) {
            tracing::debug!(error = %err, label, "dock visibility not delivered");
        }
    }
    let d = placement.dock;
    entry.body = Some(PxRect {
        left: d.x,
        top: d.y,
        right: d.x + d.width,
        bottom: d.y + d.height,
    });
    entry.layout = Some(layout);
    Ok(())
}

fn reposition_all(app: &AppHandle) {
    let layouts: Vec<(String, DockLayout)> = app
        .state::<AppState>()
        .dock()
        .windows
        .iter()
        .filter_map(|(label, w)| w.layout.clone().map(|l| (label.clone(), l)))
        .collect();
    for (label, layout) in layouts {
        if let Err(err) = apply_layout(app, &label, layout) {
            tracing::warn!(error = %err, label, "failed to reposition ARC Dock");
        }
    }
}

/// A full-screen app opened or closed. Docks whose monitor it covers hide
/// until it closes (games, videos, presentations).
fn on_fullscreen(app: &AppHandle, open: bool) {
    let covering = win::foreground().and_then(win::rect);
    let monitors = display::monitors();
    let state = app.state::<AppState>();
    let mut dock = state.dock();
    for (label, entry) in &mut dock.windows {
        let bounds = monitors
            .iter()
            .find(|m| m.device == entry.device)
            .map(|m| m.bounds);
        let covered = open
            && matches!((covering, bounds), (Some(c), Some(b))
                if c.left <= b.left && c.top <= b.top && c.right >= b.right && c.bottom >= b.bottom);
        if covered && !entry.fullscreen_hidden {
            tracing::info!(label, "full-screen app on this monitor; hiding ARC Dock");
            entry.fullscreen_hidden = true;
            window::hide(entry.hwnd);
            let _ = app.emit_to(label.as_str(), events::DOCK_VISIBILITY, false);
        } else if !covered && entry.fullscreen_hidden {
            tracing::info!(label, "full-screen app closed; showing ARC Dock");
            entry.fullscreen_hidden = false;
            entry.shown = false; // the next placement shows it again
        }
    }
    drop(dock);
    if open {
        crate::preview::hide(app);
        crate::panels::close_unpinned(app);
    }
    reposition_all(app);
    crate::widgets::follow_docks(app);
}

fn overlaps(a: PxRect, b: PxRect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// A shell surface opened (`Some`, its rectangle) or closed (`None`). Windows
/// draws Start, Search and the notification centre at fixed places through
/// composition, so they cannot move above the Dock; Docks they overlap step
/// aside until they close, like for a full-screen app.
pub fn on_shell_surface(app: &AppHandle, surface: Option<PxRect>) {
    let state = app.state::<AppState>();
    let mut dock = state.dock();
    let mut reveal = false;
    for (label, entry) in &mut dock.windows {
        // Only the Dock body counts: the transparent room above it is
        // click-through and a flyout over it hides nothing of the Dock.
        let covered = surface
            .zip(entry.body.or_else(|| win::rect(entry.hwnd)))
            .is_some_and(|(s, d)| overlaps(s, d));
        if covered && !entry.shell_hidden {
            tracing::debug!(label, "shell surface over ARC Dock; hiding");
            entry.shell_hidden = true;
            window::hide(entry.hwnd);
            let _ = app.emit_to(label.as_str(), events::DOCK_VISIBILITY, false);
        } else if !covered && entry.shell_hidden {
            tracing::debug!(label, "shell surface closed; showing ARC Dock");
            entry.shell_hidden = false;
            entry.shown = false; // the next placement shows it again
            reveal = true;
        }
    }
    drop(dock);
    if surface.is_some() {
        crate::preview::hide(app);
        crate::panels::close_unpinned(app);
    }
    if reveal {
        reposition_all(app);
    }
    crate::widgets::follow_docks(app);
}

/// Explorer restarted: app-bar registrations lived in the old Explorer.
pub fn on_explorer_restart(app: &AppHandle) {
    {
        let state = app.state::<AppState>();
        let mut dock = state.dock();
        for entry in dock.windows.values_mut() {
            let _ = appbar::register(entry.hwnd);
            entry.reserved = None;
        }
    }
    sync(app);
}

/// Resolves display names and availability on the shell worker.
pub fn resolve_state(state: &AppState) -> DockState {
    let config: ArcConfig = state.config().clone();
    let pins = config.dock.pinned.clone();
    let resolved = state.shell.call(RESOLVE_TIMEOUT, move || {
        pins.into_iter()
            .map(|pin| {
                let target = shell_target(&pin.target);
                let shell_name = shell::display_name(&target);
                if let Err(err) = &shell_name {
                    tracing::warn!(id = pin.id, error = %err, "pinned app is unavailable");
                }
                DockPinnedItem {
                    available: shell_name.is_ok(),
                    name: pin
                        .name
                        .clone()
                        .or_else(|| shell_name.ok())
                        .unwrap_or_else(|| pin.id.clone()),
                    icon_version: icon_version(&pin.target),
                    id: pin.id,
                }
            })
            .collect::<Vec<_>>()
    });

    let pinned = resolved.unwrap_or_else(|err| {
        tracing::error!(error = %err, "could not resolve pinned apps");
        config
            .dock
            .pinned
            .iter()
            .map(|pin| DockPinnedItem {
                id: pin.id.clone(),
                name: pin.name.clone().unwrap_or_else(|| pin.id.clone()),
                available: false,
                icon_version: icon_version(&pin.target),
            })
            .collect()
    });

    let system_backdrop = state.dock().system_backdrop;
    DockState {
        pinned,
        icon_size: config.dock.icon_size,
        system_backdrop,
    }
}

/// Gives the Dock window `label` keyboard focus while one of its menus is
/// open, so Esc and arrow keys reach the menu and a click elsewhere closes
/// it (window blur). Docks stay non-activating for ordinary clicks.
pub fn take_focus(app: &AppHandle, label: &str) -> anyhow::Result<()> {
    let state = app.state::<AppState>();
    let mut dock = state.dock();
    let raw = dock
        .windows
        .get(label)
        .map(|w| w.hwnd)
        .ok_or_else(|| anyhow::anyhow!("ARC Dock window {label} is not created"))?;
    let current = win::foreground();
    if !current.is_some_and(|h| dock.hwnds().any(|d| d == h)) {
        dock.focus_return = current;
    }
    dock.menu_focus = true;
    drop(dock);
    if let Err(err) = win::activate(raw) {
        state.dock().menu_focus = false;
        return Err(err.into());
    }
    Ok(())
}

/// Whether `h` is one of the Dock windows.
pub fn owns(app: &AppHandle, h: RawHwnd) -> bool {
    app.state::<AppState>().dock().hwnds().any(|d| d == h)
}

/// The Dock window's screen rectangle and its monitor (window previews are
/// placed from them).
pub fn window_frame(app: &AppHandle, label: &str) -> Option<(PxRect, MonitorInfo)> {
    let (hwnd, device) = {
        let state = app.state::<AppState>();
        let dock = state.dock();
        let entry = dock.windows.get(label)?;
        (entry.hwnd, entry.device.clone())
    };
    let rect = win::rect(hwnd)?;
    let monitor = display::monitors()
        .into_iter()
        .find(|m| m.device == device)?;
    Some((rect, monitor))
}

/// A Dock is the active window although no menu is open: Windows handed it
/// the activation (it is topmost, first in z-order) after the active window
/// closed or hid. ARC Core then activates the next window itself.
pub fn holds_stray_focus(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let dock = state.dock();
    !dock.menu_focus && win::foreground().is_some_and(|h| dock.hwnds().any(|d| d == h))
}

/// Ends a menu's focus. With `restore`, the previously active window gets
/// the focus back (menu dismissed with Esc or an action that opens nothing).
pub fn release_focus(app: &AppHandle, restore: bool) {
    let state = app.state::<AppState>();
    let (dock_is_active, previous) = {
        let mut dock = state.dock();
        dock.menu_focus = false;
        let active = win::foreground().is_some_and(|h| dock.hwnds().any(|d| d == h));
        (active, dock.focus_return.take())
    };
    if restore && dock_is_active {
        if let Some(previous) = previous.filter(|h| win::exists(*h)) {
            if let Err(err) = win::activate(previous) {
                tracing::debug!(error = %err, "could not return focus after the Dock menu");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_come_from_monitor_device_names() {
        assert_eq!(label_for(r"\\.\DISPLAY2"), "dock-display2");
        assert!(is_dock_label(&label_for(r"\\.\DISPLAY1")));
        assert!(!is_dock_label("studio"));
    }
}
