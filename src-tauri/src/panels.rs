//! ARC Panels: Expanded widget views (ADR-0013).
//!
//! One window per widget instance, created the first time its panel opens
//! and kept (hidden) afterwards, so the next opening is instant. Each window
//! is sized to its panel; placement comes from `arc_core::layout::place_panel`
//! (above the Dock, inside the work area, beside other open panels).
//!
//! A panel takes the keyboard focus when it opens (Esc, Tab). An unpinned
//! panel closes when another window takes the focus (a click outside), when
//! its widget is clicked again, on Esc, or when another unpinned panel opens.
//! Pinned panels stay until closed explicitly.
//!
//! Focus alone misses clicks that change no focus (in the app that already
//! had it, on the desktop, on the Dock): while an unpinned panel is open a
//! low-level mouse watch reports every press, and one outside the panels and
//! the Dock closes them. Presses on the Dock are handled by the Dock page
//! (`panels_dismiss`), which knows which parts open panels.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use arc_contracts::{PanelRequest, PanelSize, PanelState, events};
use arc_core::layout::{PanelPlacement, RectPx, place_panel};
use arc_platform_windows::mouse_watch::{self, MouseWatch};
use arc_platform_windows::window::{self, RegionShape};
use arc_platform_windows::{RawHwnd, taskbar as win};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::dock;
use crate::widgets::WidgetsService;

pub const LABEL_PREFIX: &str = "panel-";
/// Space between a panel and the Dock or another panel (CSS px).
const GAP_DIP: f64 = 8.0;
/// Space kept from the work-area edges (CSS px).
const MARGIN_DIP: f64 = 8.0;
/// Hidden even if the page never reports the end of its closing animation.
const CLOSE_FALLBACK: Duration = Duration::from_millis(400);

pub fn label_for(instance: &str) -> String {
    format!("{LABEL_PREFIX}{instance}")
}

pub fn is_panel_label(label: &str) -> bool {
    label.starts_with(LABEL_PREFIX)
}

/// Where a panel opens: the Dock and widget that asked, in physical pixels.
#[derive(Debug, Clone)]
struct Target {
    work: RectPx,
    dock_top: i32,
    anchor_x: i32,
    scale: f64,
}

#[derive(Debug, Default)]
struct Panel {
    hwnd: Option<RawHwnd>,
    size: Option<PanelSize>,
    open: bool,
    pinned: bool,
    target: Option<Target>,
    rect: Option<RectPx>,
    /// The window that had the focus before the panel took it.
    focus_return: Option<RawHwnd>,
    close_gen: u64,
}

#[derive(Default)]
pub struct PanelsService {
    panels: Mutex<HashMap<String, Panel>>,
    /// Runs while an unpinned panel is open.
    watch: Mutex<Option<MouseWatch>>,
}

impl PanelsService {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Panel>> {
        self.panels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

pub fn start(app: &AppHandle) {
    app.manage(PanelsService::default());
}

fn service(app: &AppHandle) -> Option<tauri::State<'_, PanelsService>> {
    app.try_state::<PanelsService>()
}

/// Sends `event` to every panel window that exists.
pub fn emit_to_panels<S: Serialize + Clone>(app: &AppHandle, event: &str, payload: &S) {
    let Some(service) = service(app) else { return };
    let labels: Vec<String> = service
        .lock()
        .iter()
        .filter(|(_, p)| p.hwnd.is_some())
        .map(|(id, _)| label_for(id))
        .collect();
    for label in labels {
        let _ = app.emit_to(label.as_str(), event, payload.clone());
    }
}

/// Whether `h` is one of the panel windows.
pub fn owns(app: &AppHandle, h: RawHwnd) -> bool {
    service(app).is_some_and(|s| s.lock().values().any(|p| p.hwnd == Some(h)))
}

fn instance_of(label: &str) -> Option<&str> {
    label.strip_prefix(LABEL_PREFIX)
}

fn announce_open(app: &AppHandle, panels: &HashMap<String, Panel>) {
    update_watch(app, panels);
    let mut open: Vec<String> = panels
        .iter()
        .filter(|(_, p)| p.open)
        .map(|(id, _)| id.clone())
        .collect();
    open.sort();
    dock::emit_to_docks(app, events::PANELS_OPEN, &open);
}

fn send_state(app: &AppHandle, instance: &str, panel: &Panel) {
    let max_height = panel.target.as_ref().map_or(0.0, |t| {
        let room = f64::from(t.dock_top.min(t.work.bottom()) - t.work.y);
        (room / t.scale - GAP_DIP - MARGIN_DIP).max(0.0)
    });
    let state = PanelState {
        open: panel.open,
        pinned: panel.pinned,
        max_height,
    };
    let _ = app.emit_to(label_for(instance).as_str(), events::PANEL_STATE, state);
}

/// A compact widget was clicked in the Dock `dock_label`: opens its panel,
/// or closes it if it is open.
/// Creates the widget's panel window if it does not exist yet (hidden).
///
/// Must not run on the main thread: building a WebView inside a synchronous
/// command or event handler deadlocks on Windows (tauri `WebviewWindowBuilder`
/// docs, wry#583). `panel_toggle` calls it from an async command and then
/// runs [`toggle`] on the main thread. No lock is held while building.
pub fn ensure_window(app: &AppHandle, instance: &str) -> anyhow::Result<()> {
    if !has_panel(app, instance) {
        anyhow::bail!("{instance} has no panel");
    }
    let Some(service) = service(app) else {
        anyhow::bail!("panels are not started");
    };
    if service
        .lock()
        .get(instance)
        .is_some_and(|p| p.hwnd.is_some())
    {
        return Ok(());
    }
    let hwnd = create(app, instance)?;
    service.lock().entry(instance.to_owned()).or_default().hwnd = Some(hwnd);
    Ok(())
}

pub fn toggle(app: &AppHandle, dock_label: &str, request: PanelRequest) -> anyhow::Result<()> {
    let instance = request.instance.clone();
    if !has_panel(app, &instance) {
        anyhow::bail!("widget instance {instance} has no expanded view");
    }
    let Some(service) = service(app) else {
        anyhow::bail!("panels are not started");
    };
    if service.lock().get(&instance).is_some_and(|p| p.open) {
        close(app, &instance, true);
        return Ok(());
    }
    let (dock_rect, monitor) =
        dock::window_frame(app, dock_label).ok_or_else(|| anyhow::anyhow!("no Dock window"))?;
    let scale = monitor.scale();
    let target = Target {
        work: RectPx::new(
            monitor.work.left,
            monitor.work.top,
            monitor.work.width(),
            monitor.work.height(),
        ),
        dock_top: (f64::from(dock_rect.top) + request.dock_top * scale).round() as i32,
        anchor_x: (f64::from(dock_rect.left)
            + (request.anchor.x + request.anchor.width / 2.0) * scale)
            .round() as i32,
        scale,
    };

    // Only one unpinned panel at a time.
    let others: Vec<String> = service
        .lock()
        .iter()
        .filter(|(id, p)| p.open && !p.pinned && **id != instance)
        .map(|(id, _)| id.clone())
        .collect();
    for id in others {
        close(app, &id, false);
    }

    let previous = win::foreground().filter(|h| !owns(app, *h) && !dock::owns(app, *h));
    let has_window = {
        let mut panels = service.lock();
        let panel = panels.entry(instance.clone()).or_default();
        panel.open = true;
        panel.target = Some(target);
        panel.close_gen = panel.close_gen.wrapping_add(1);
        if previous.is_some() {
            panel.focus_return = previous;
        }
        panel.hwnd.is_some()
    };
    if !has_window {
        anyhow::bail!("panel window for {instance} was not created");
    }
    // A new page reports its size once loaded (`set_size`), and the panel
    // opens then; `show` waits for that.
    show(app, &instance);
    Ok(())
}

/// Widgets with an Expanded view, and the built-in ARC Quick panels.
fn has_panel(app: &AppHandle, instance: &str) -> bool {
    crate::quick::is_quick(instance) || app.state::<WidgetsService>().has_expanded(instance)
}

fn create(app: &AppHandle, instance: &str) -> anyhow::Result<RawHwnd> {
    let theme = app
        .state::<crate::state::AppState>()
        .config()
        .appearance
        .theme;
    let label = label_for(instance);
    let window = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("panel.html".into()))
        .title("ARC Panel")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .theme(dock::native_theme(theme))
        .inner_size(320.0, 240.0)
        .additional_browser_args(crate::webview::browser_args())
        .build()?;
    let raw = RawHwnd(window.hwnd()?.0 as isize);
    // On the window's own thread (a subclass can only be set there). Queued
    // before the panel can be shown: `toggle` is dispatched after this.
    app.run_on_main_thread(move || {
        if let Err(err) = window::make_tool_window(raw) {
            tracing::warn!(error = %err, "could not make the panel a frameless tool window");
        }
    })?;
    tracing::info!(label, "ARC Panel window created");
    Ok(raw)
}

/// Places an open panel and shows it with the focus.
fn show(app: &AppHandle, instance: &str) {
    let Some(service) = service(app) else { return };
    let mut panels = service.lock();
    if !place(&mut panels, instance) {
        return;
    }
    let Some(panel) = panels.get(instance) else {
        return;
    };
    let Some(hwnd) = panel.hwnd else { return };
    tracing::debug!(instance, rect = ?panel.rect, "showing ARC Panel");
    send_state(app, instance, panel);
    if let Err(err) = win::activate(hwnd) {
        tracing::debug!(error = %err, instance, "panel did not get the focus");
    }
    announce_open(app, &panels);
}

/// Computes and applies the panel's rectangle. False if it cannot be shown
/// yet (no size reported, no window, not open).
fn place(panels: &mut HashMap<String, Panel>, instance: &str) -> bool {
    let others: Vec<RectPx> = panels
        .iter()
        .filter(|(id, p)| p.open && *id != instance)
        .filter_map(|(_, p)| p.rect)
        .collect();
    let Some(panel) = panels.get_mut(instance) else {
        return false;
    };
    let (Some(hwnd), Some(size), Some(target), true) =
        (panel.hwnd, panel.size, panel.target.as_ref(), panel.open)
    else {
        return false;
    };
    let px = |v: f64| (v * target.scale).round() as i32;
    let rect = place_panel(
        &PanelPlacement {
            work: target.work,
            dock_top: target.dock_top,
            anchor_x: target.anchor_x,
            width: px(size.width),
            height: px(size.height),
            gap: px(GAP_DIP),
            margin: px(MARGIN_DIP),
        },
        &others,
    );
    let shape = RegionShape {
        x: 0,
        y: 0,
        width: rect.width,
        height: rect.height,
        radius: px(size.radius),
    };
    if let Err(err) = window::set_region(hwnd, &[shape]) {
        tracing::warn!(error = %err, instance, "could not shape the panel window");
    }
    if let Err(err) = window::place_topmost(hwnd, rect.x, rect.y, rect.width, rect.height, true) {
        tracing::warn!(error = %err, instance, "could not place the panel window");
        return false;
    }
    panel.rect = Some(rect);
    true
}

/// The panel page reported its natural size.
pub fn set_size(app: &AppHandle, label: &str, size: PanelSize) {
    let Some(instance) = instance_of(label) else {
        return;
    };
    let Some(service) = service(app) else { return };
    let first_open = {
        let mut panels = service.lock();
        let Some(panel) = panels.get_mut(instance) else {
            return;
        };
        let first = panel.size.is_none() || panel.rect.is_none();
        if panel.size == Some(size) {
            return;
        }
        panel.size = Some(size);
        if !panel.open {
            return;
        }
        if !first {
            place(&mut panels, instance);
            return;
        }
        true
    };
    if first_open {
        show(app, instance);
    }
}

pub fn set_pinned(app: &AppHandle, label: &str, pinned: bool) {
    let Some(instance) = instance_of(label) else {
        return;
    };
    let Some(service) = service(app) else { return };
    let panels = &mut service.lock();
    if let Some(panel) = panels.get_mut(instance) {
        panel.pinned = pinned;
        tracing::debug!(instance, pinned, "panel pin changed");
        send_state(app, instance, panel);
    }
    update_watch(app, panels);
}

/// Starts closing: the page animates out, then reports [`hidden`]. With
/// `restore_focus`, the window that had the focus before gets it back.
pub fn close(app: &AppHandle, instance: &str, restore_focus: bool) {
    tracing::debug!(instance, restore_focus, "closing ARC Panel");
    let Some(service) = service(app) else { return };
    let generation = {
        let mut panels = service.lock();
        let Some(panel) = panels.get_mut(instance) else {
            return;
        };
        if !panel.open {
            return;
        }
        panel.open = false;
        panel.close_gen = panel.close_gen.wrapping_add(1);
        send_state(app, instance, panel);
        let generation = panel.close_gen;
        let focus = panel.focus_return.take();
        let holds_focus = panel.hwnd.is_some() && win::foreground() == panel.hwnd;
        announce_open(app, &panels);
        drop(panels);
        if restore_focus && holds_focus {
            if let Some(previous) = focus.filter(|h| win::exists(*h)) {
                let _ = win::activate(previous);
            }
        }
        generation
    };
    let app = app.clone();
    let instance = instance.to_owned();
    std::thread::spawn(move || {
        std::thread::sleep(CLOSE_FALLBACK);
        // On the main thread: `ShowWindow` from here would wait for it while
        // holding the panels lock, and the main thread may be waiting for that.
        let handle = app.clone();
        let _ = handle.run_on_main_thread(move || {
            hide_if_closed(&app, &instance, Some(generation));
        });
    });
}

/// The page finished its closing animation.
pub fn hidden(app: &AppHandle, label: &str) {
    if let Some(instance) = instance_of(label) {
        hide_if_closed(app, instance, None);
    }
}

fn hide_if_closed(app: &AppHandle, instance: &str, generation: Option<u64>) {
    let Some(service) = service(app) else { return };
    let mut panels = service.lock();
    let Some(panel) = panels.get_mut(instance) else {
        return;
    };
    if panel.open || generation.is_some_and(|g| g != panel.close_gen) {
        return;
    }
    if let Some(hwnd) = panel.hwnd {
        window::hide(hwnd);
    }
    panel.rect = None;
}

/// The page asks to close (Esc, the close button).
pub fn close_from_page(app: &AppHandle, label: &str) {
    if let Some(instance) = instance_of(label) {
        close(app, instance, true);
    }
}

/// Watches mouse presses while an unpinned panel is open, and only then.
fn update_watch(app: &AppHandle, panels: &HashMap<String, Panel>) {
    let wanted = panels.values().any(|p| p.open && !p.pinned);
    let Some(service) = service(app) else { return };
    let mut watch = service
        .watch
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if wanted == watch.is_some() {
        return;
    }
    if wanted {
        let handle = app.clone();
        match MouseWatch::start(move |x, y| {
            // The hook must return at once: decide on the main thread.
            let app = handle.clone();
            let _ = handle.run_on_main_thread(move || on_press(&app, x, y));
        }) {
            Ok(started) => {
                tracing::debug!("watching clicks outside ARC Panels");
                *watch = Some(started);
            }
            Err(err) => tracing::warn!(error = %err, "clicks outside ARC Panels are not watched"),
        }
    } else {
        let stopped = watch.take();
        drop(watch);
        drop(stopped);
        tracing::debug!("stopped watching clicks outside ARC Panels");
    }
}

/// A mouse button went down at (`x`, `y`): outside the panels and the Dock,
/// unpinned panels close.
fn on_press(app: &AppHandle, x: i32, y: i32) {
    if let Some(hit) = mouse_watch::root_window_at(x, y) {
        if owns(app, hit) || dock::owns(app, hit) {
            return;
        }
    }
    tracing::debug!(x, y, "click outside the open ARC Panels");
    close_unpinned(app);
}

/// Another window took the focus: unpinned panels close (a click outside).
pub fn on_foreground(app: &AppHandle, h: RawHwnd) {
    // While the focus moves, Windows briefly reports no foreground window.
    if h.0 == 0 || owns(app, h) || dock::owns(app, h) {
        return;
    }
    tracing::debug!(hwnd = h.0, "another window took the focus");
    close_unpinned(app);
}

/// Closes every unpinned panel (the Dock hides, a full-screen app opens).
pub fn close_unpinned(app: &AppHandle) {
    let Some(service) = service(app) else { return };
    let open: Vec<String> = service
        .lock()
        .iter()
        .filter(|(_, p)| p.open && !p.pinned)
        .map(|(id, _)| id.clone())
        .collect();
    for id in open {
        close(app, &id, false);
    }
}

/// Widget instances changed: panels of removed instances go away.
pub fn retain(app: &AppHandle, instances: &[String]) {
    let Some(service) = service(app) else { return };
    let gone: Vec<String> = service
        .lock()
        .keys()
        .filter(|id| !instances.contains(id) && !crate::quick::is_quick(id))
        .cloned()
        .collect();
    for id in gone {
        let removed = service.lock().remove(&id);
        if let Some(window) = app.get_webview_window(&label_for(&id)) {
            let _ = window.destroy();
        }
        if removed.is_some_and(|p| p.open) {
            announce_open(app, &service.lock());
        }
    }
}

/// The instance a panel window shows, if `label` is a panel.
pub fn instance_for_label(label: &str) -> Option<&str> {
    instance_of(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_round_trip() {
        let label = label_for("media-1");
        assert!(is_panel_label(&label));
        assert_eq!(instance_for_label(&label), Some("media-1"));
        assert!(!is_panel_label("dock-display1"));
    }
}
