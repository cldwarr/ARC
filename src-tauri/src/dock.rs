//! ARC Dock window (ADR-0008).
//!
//! The window is transparent, topmost, non-activating and hidden from
//! Alt+Tab. Its size and the hit-testable region come from the frontend's
//! [`DockLayout`]; its position comes from ARC Core's layout engine. Display
//! changes reposition it from the last layout — no polling.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Duration;

use arc_contracts::{
    ArcConfig, DockLayout, DockPinnedItem, DockState, LaunchTarget, ThemePreference,
};
use arc_core::layout::{MonitorGeometry, RectPx, place_dock};
use arc_platform_windows::shell::{self, ShellTarget};
use arc_platform_windows::window::{self, Backdrop, RegionShape};
use arc_platform_windows::{RawHwnd, display};
use tauri::{AppHandle, Manager, Theme, WebviewUrl, WebviewWindowBuilder};

use crate::state::AppState;

pub const LABEL: &str = "dock";
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(10);

/// Native-side Dock state. Not persisted.
#[derive(Debug, Default)]
pub struct DockRuntime {
    hwnd: Option<RawHwnd>,
    /// The last layout reported by the frontend; reused on display changes.
    layout: Option<DockLayout>,
    shown: bool,
    /// The DWM system backdrop is active (Windows 11 22H2+).
    system_backdrop: bool,
    /// The window that was in front before an ARC Dock menu took focus.
    focus_return: Option<RawHwnd>,
    /// A Dock menu holds the keyboard focus.
    menu_focus: bool,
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

fn native_theme(theme: ThemePreference) -> Option<Theme> {
    match theme {
        ThemePreference::System => None,
        ThemePreference::Light => Some(Theme::Light),
        ThemePreference::Dark => Some(Theme::Dark),
    }
}

/// Creates or destroys the Dock window to match `config.dock.enabled`.
pub fn sync(app: &AppHandle) {
    let enabled = app.state::<AppState>().config().dock.enabled;
    match (enabled, app.get_webview_window(LABEL)) {
        (true, None) => {
            if let Err(err) = create(app) {
                tracing::error!(error = %err, "failed to create ARC Dock");
            }
        }
        (false, Some(window)) => {
            tracing::info!("ARC Dock disabled, destroying its window");
            *app.state::<AppState>().dock() = DockRuntime::default();
            if let Err(err) = window.destroy() {
                tracing::warn!(error = %err, "failed to destroy ARC Dock window");
            }
        }
        _ => {}
    }
}

fn create(app: &AppHandle) -> anyhow::Result<()> {
    let theme = app.state::<AppState>().config().appearance.theme;
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("dock.html".into()))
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
    tracing::info!(system_backdrop, "ARC Dock window created");

    let handle = app.clone();
    window::watch_display_changes(raw, move |change| {
        tracing::debug!(?change, "display change");
        let app = handle.clone();
        // Never re-enter the window procedure synchronously.
        let _ = handle.run_on_main_thread(move || reposition(&app));
    })?;

    let state = app.state::<AppState>();
    let mut dock = state.dock();
    *dock = DockRuntime {
        hwnd: Some(raw),
        layout: None,
        shown: false,
        system_backdrop,
        focus_return: None,
        menu_focus: false,
    };
    Ok(())
}

pub fn apply_theme(app: &AppHandle, theme: ThemePreference) {
    if let Some(window) = app.get_webview_window(LABEL) {
        if let Err(err) = window.set_theme(native_theme(theme)) {
            tracing::warn!(error = %err, "failed to apply theme to ARC Dock");
        }
    }
}

fn primary_geometry() -> Option<MonitorGeometry> {
    match display::primary_monitor() {
        Ok(m) => {
            let rect =
                |r: arc_platform_windows::PxRect| RectPx::new(r.left, r.top, r.width(), r.height());
            Some(MonitorGeometry {
                bounds: rect(m.bounds),
                work: rect(m.work),
                scale: m.scale(),
            })
        }
        Err(err) => {
            tracing::error!(error = %err, "cannot read the primary monitor");
            None
        }
    }
}

/// Places the window for `layout`. Called from the `dock_set_layout` command
/// (main thread) and after display changes.
pub fn apply_layout(app: &AppHandle, layout: DockLayout) -> anyhow::Result<()> {
    let state = app.state::<AppState>();
    let (alignment, edge_offset) = {
        let config = state.config();
        (config.dock.alignment, config.dock.edge_offset)
    };
    let monitor = primary_geometry().ok_or_else(|| anyhow::anyhow!("no monitor"))?;
    let placement = place_dock(&monitor, &layout, alignment, edge_offset);

    let mut dock = state.dock();
    let raw = dock
        .hwnd
        .ok_or_else(|| anyhow::anyhow!("ARC Dock window is not created"))?;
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
    let first_show = !dock.shown;
    window::place_topmost(raw, w.x, w.y, w.width, w.height, first_show)?;
    if first_show {
        dock.shown = true;
        tracing::info!(
            elapsed_ms = state.started.elapsed().as_millis() as u64,
            dock = ?placement.dock,
            scale = monitor.scale,
            "ARC Dock visible"
        );
    }
    dock.layout = Some(layout);
    Ok(())
}

fn reposition(app: &AppHandle) {
    let layout = app.state::<AppState>().dock().layout.clone();
    if let Some(layout) = layout {
        if let Err(err) = apply_layout(app, layout) {
            tracing::warn!(error = %err, "failed to reposition ARC Dock");
        }
    }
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

/// Gives ARC Dock keyboard focus while one of its menus is open, so Esc and
/// arrow keys reach the menu and a click elsewhere closes it (window blur).
/// The Dock stays non-activating for ordinary clicks.
pub fn take_focus(app: &AppHandle) -> anyhow::Result<()> {
    let state = app.state::<AppState>();
    let mut dock = state.dock();
    let raw = dock
        .hwnd
        .ok_or_else(|| anyhow::anyhow!("ARC Dock window is not created"))?;
    let current = arc_platform_windows::taskbar::foreground();
    if current != Some(raw) {
        dock.focus_return = current;
    }
    dock.menu_focus = true;
    drop(dock);
    if let Err(err) = arc_platform_windows::taskbar::activate(raw) {
        state.dock().menu_focus = false;
        return Err(err.into());
    }
    Ok(())
}

/// The Dock is the active window although no menu is open: Windows handed
/// it the activation (it is topmost, first in z-order) after the active
/// window closed or hid. ARC Core then activates the next window itself.
pub fn holds_stray_focus(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let dock = state.dock();
    !dock.menu_focus
        && dock.hwnd.is_some()
        && arc_platform_windows::taskbar::foreground() == dock.hwnd
}

/// Ends a menu's focus. With `restore`, the previously active window gets
/// the focus back (menu dismissed with Esc or an action that opens nothing).
pub fn release_focus(app: &AppHandle, restore: bool) {
    let state = app.state::<AppState>();
    let (raw, previous) = {
        let mut dock = state.dock();
        dock.menu_focus = false;
        (dock.hwnd, dock.focus_return.take())
    };
    let dock_is_active = raw.is_some() && arc_platform_windows::taskbar::foreground() == raw;
    if restore && dock_is_active {
        if let Some(previous) = previous.filter(|h| arc_platform_windows::taskbar::exists(*h)) {
            if let Err(err) = arc_platform_windows::taskbar::activate(previous) {
                tracing::debug!(error = %err, "could not return focus after the Dock menu");
            }
        }
    }
}
