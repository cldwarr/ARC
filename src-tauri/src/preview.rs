//! ARC Dock window previews (ARCHITECTURE §4, ADR-0012).
//!
//! One `preview` window per ARC, as wide as the monitor of the Dock that
//! asked and only as tall as a preview row. Its WebView draws the card
//! (material, titles, close buttons) and reports where the thumbnails go;
//! DWM draws the live thumbnails there. A window region keeps everything
//! outside the card invisible and click-through, like the Dock.
//!
//! Motion: the card fades in when the preview opens (CSS). DWM thumbnails
//! are not part of the page, so ARC Core steps their opacity in the same
//! time: the one place where Rust drives an animation (ADR-0012). Moving
//! from one app to another swaps the content without animating again.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use arc_contracts::{
    PreviewContent, PreviewLayout, PreviewRequest, PreviewWindow, TaskbarItem, WindowId, events,
};
use arc_platform_windows::thumbnail::Thumbnail;
use arc_platform_windows::window::{self, RegionShape};
use arc_platform_windows::{PxRect, RawHwnd, taskbar as win};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::dock;

pub const LABEL: &str = "preview";
/// Height of the preview window in CSS pixels: the tallest card plus room.
const HEIGHT_DIP: f64 = 260.0;
/// Space between the Dock and the card (matches `--arc-tooltip-gap`).
const GAP_DIP: f64 = 8.0;
/// The pointer may cross the gap between the Dock and the card.
const HIDE_GRACE: Duration = Duration::from_millis(280);
/// Thumbnail fade-in, matching the card's `--arc-dur-fast`.
const FADE: Duration = Duration::from_millis(120);
const FADE_STEPS: u32 = 8;

struct Placed {
    id: WindowId,
    thumb: Thumbnail,
    rect: PxRect,
}

#[derive(Default)]
struct Inner {
    hwnd: Option<RawHwnd>,
    visible: bool,
    seq: u32,
    key: Option<String>,
    scale: f64,
    /// The card plays its appear animation for the content `seq`.
    appear: bool,
    /// Registered for the latest content; placed when its layout arrives.
    pending: Vec<(WindowId, Thumbnail)>,
    placed: Vec<Placed>,
    over_dock: bool,
    over_preview: bool,
    hide_gen: u64,
}

pub struct PreviewService {
    inner: Arc<Mutex<Inner>>,
}

impl PreviewService {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Creates the (hidden) preview window, so the first preview opens without
/// waiting for a WebView to start.
pub fn start(app: &AppHandle) {
    app.manage(PreviewService {
        inner: Arc::new(Mutex::new(Inner::default())),
    });
    match create(app) {
        Ok(hwnd) => app.state::<PreviewService>().lock().hwnd = Some(hwnd),
        Err(err) => tracing::error!(error = %err, "window previews unavailable"),
    }
}

fn create(app: &AppHandle) -> anyhow::Result<RawHwnd> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("preview.html".into()))
        .title("ARC Dock preview")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .inner_size(800.0, HEIGHT_DIP)
        .additional_browser_args(crate::webview::browser_args())
        .build()?;
    let raw = RawHwnd(window.hwnd()?.0 as isize);
    window::make_non_activating_tool_window(raw)?;
    window::set_region(raw, &[])?;
    Ok(raw)
}

fn running_item(app: &AppHandle, key: &str) -> Option<TaskbarItem> {
    app.state::<crate::taskbar::TaskbarService>()
        .snapshot()
        .items
        .into_iter()
        .find(|i| i.key == key && !i.windows.is_empty())
}

/// The pointer rests on a running app in the Dock `dock_label`.
pub fn show(app: &AppHandle, dock_label: &str, request: PreviewRequest) {
    let Some(item) = running_item(app, &request.key) else {
        decline(app);
        return;
    };
    let Some((dock_rect, monitor)) = dock::window_frame(app, dock_label) else {
        decline(app);
        return;
    };
    let scale = monitor.scale();
    let height = (HEIGHT_DIP * scale).round() as i32;
    let left = monitor.bounds.left;
    let width = monitor.bounds.width();
    let dock_top = f64::from(dock_rect.top) + request.dock_top * scale;
    let top = (dock_top - GAP_DIP * scale).floor() as i32 - height;
    let anchor_screen =
        f64::from(dock_rect.left) + (request.anchor.x + request.anchor.width / 2.0) * scale;

    let service = app.state::<PreviewService>();
    let mut inner = service.lock();
    let Some(hwnd) = inner.hwnd else { return };
    inner.over_dock = true;
    inner.hide_gen = inner.hide_gen.wrapping_add(1);
    if inner.visible && inner.key.as_deref() == Some(item.key.as_str()) {
        return;
    }

    let mut pending = Vec::new();
    let mut windows = Vec::new();
    for w in &item.windows {
        match Thumbnail::register(hwnd, win::from_window_id(w.id)) {
            Ok(thumb) => {
                let aspect = thumb
                    .source_size()
                    .map(|(sw, sh)| f64::from(sw) / f64::from(sh));
                windows.push(PreviewWindow {
                    id: w.id,
                    title: w.title.clone(),
                    minimized: w.minimized,
                    aspect,
                });
                pending.push((w.id, thumb));
            }
            Err(err) => tracing::debug!(error = %err, id = w.id, "no thumbnail for window"),
        }
    }
    if windows.is_empty() {
        drop(inner);
        decline(app);
        return;
    }

    let appear = !inner.visible;
    inner.seq = inner.seq.wrapping_add(1);
    inner.key = Some(item.key.clone());
    inner.scale = scale;
    inner.appear = appear;
    inner.pending = pending;
    let content = PreviewContent {
        seq: inner.seq,
        key: item.key.clone(),
        app_name: item.name.clone(),
        icon: item.icon.clone(),
        icon_version: item.icon_version.clone(),
        windows,
        anchor_x: (anchor_screen - f64::from(left)) / scale,
        appear,
    };
    if appear {
        // Nothing is drawn until the card reports its place (empty region).
        let _ = window::set_region(hwnd, &[]);
        inner.placed.clear();
    }
    if let Err(err) = window::place_topmost(hwnd, left, top, width, height, appear) {
        tracing::warn!(error = %err, "could not place the preview window");
        drop(inner);
        decline(app);
        return;
    }
    inner.visible = true;
    drop(inner);
    if let Err(err) = app.emit_to(LABEL, events::PREVIEW_CONTENT, content) {
        tracing::debug!(error = %err, "preview content not delivered");
    }
}

/// The preview window laid out the card for `layout.seq`.
pub fn layout(app: &AppHandle, layout: PreviewLayout) {
    let service = app.state::<PreviewService>();
    let mut inner = service.lock();
    let Some(hwnd) = inner.hwnd else { return };
    if !inner.visible || layout.seq != inner.seq {
        return;
    }
    let scale = inner.scale;
    let px = |v: f64| (v * scale).round() as i32;
    let card = RegionShape {
        x: px(layout.card.x),
        y: px(layout.card.y),
        width: px(layout.card.width),
        height: px(layout.card.height),
        radius: px(layout.radius),
    };
    if let Err(err) = window::set_region(hwnd, &[card]) {
        tracing::warn!(error = %err, "could not shape the preview window");
    }

    let fade = std::mem::take(&mut inner.appear);
    let mut pending = std::mem::take(&mut inner.pending);
    // Old thumbnails go now: the new card is already painted.
    inner.placed.clear();
    for slot in layout.slots {
        let Some(at) = pending.iter().position(|(id, _)| *id == slot.id) else {
            continue;
        };
        let (id, thumb) = pending.swap_remove(at);
        let rect = PxRect {
            left: px(slot.rect.x),
            top: px(slot.rect.y),
            right: px(slot.rect.x + slot.rect.width),
            bottom: px(slot.rect.y + slot.rect.height),
        };
        if let Err(err) = thumb.update(rect, if fade { 0 } else { 255 }) {
            tracing::debug!(error = %err, id, "thumbnail not placed");
        }
        inner.placed.push(Placed { id, thumb, rect });
    }
    if fade {
        let shared = Arc::clone(&service.inner);
        let seq = inner.seq;
        std::thread::spawn(move || fade_in(&shared, seq));
    }
}

fn fade_in(inner: &Mutex<Inner>, seq: u32) {
    for step in 1..=FADE_STEPS {
        std::thread::sleep(FADE / FADE_STEPS);
        let inner = inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !inner.visible || inner.seq != seq {
            return;
        }
        let opacity = (255 * step / FADE_STEPS) as u8;
        for p in &inner.placed {
            let _ = p.thumb.update(p.rect, opacity);
        }
    }
}

/// The pointer left the Dock's running apps.
pub fn leave_dock(app: &AppHandle) {
    let service = app.state::<PreviewService>();
    service.lock().over_dock = false;
    schedule_hide(app, &service);
}

/// The pointer entered (`true`) or left the preview card.
pub fn hover(app: &AppHandle, inside: bool) {
    let service = app.state::<PreviewService>();
    let mut inner = service.lock();
    inner.over_preview = inside;
    if inside {
        inner.hide_gen = inner.hide_gen.wrapping_add(1);
        return;
    }
    drop(inner);
    schedule_hide(app, &service);
}

fn schedule_hide(app: &AppHandle, service: &PreviewService) {
    let generation = {
        let mut inner = service.lock();
        if !inner.visible {
            return;
        }
        inner.hide_gen = inner.hide_gen.wrapping_add(1);
        inner.hide_gen
    };
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(HIDE_GRACE);
        let service = app.state::<PreviewService>();
        let mut inner = service.lock();
        if inner.hide_gen == generation && !inner.over_dock && !inner.over_preview {
            hide_locked(&app, &mut inner);
        }
    });
}

/// Hides at once (a click, a menu, a drag).
pub fn hide(app: &AppHandle) {
    let service = app.state::<PreviewService>();
    let mut inner = service.lock();
    inner.over_dock = false;
    inner.over_preview = false;
    hide_locked(app, &mut inner);
}

fn hide_locked(app: &AppHandle, inner: &mut Inner) {
    if !inner.visible {
        return;
    }
    inner.visible = false;
    inner.key = None;
    inner.seq = inner.seq.wrapping_add(1);
    inner.pending.clear();
    inner.placed.clear();
    if let Some(hwnd) = inner.hwnd {
        window::hide(hwnd);
        let _ = window::set_region(hwnd, &[]);
    }
    let _ = app.emit_to(LABEL, events::PREVIEW_HIDDEN, ());
    dock::emit_to_docks(app, events::PREVIEW_HIDDEN, &());
}

/// Whether `id` is one of the windows the preview shows (the preview window
/// may act only on those).
pub fn shows(app: &AppHandle, id: WindowId) -> bool {
    app.state::<PreviewService>()
        .lock()
        .placed
        .iter()
        .any(|p| p.id == id)
}

/// Nothing to preview for the app under the pointer: hide, and tell the
/// Docks even when nothing was shown, so their next hover waits again.
fn decline(app: &AppHandle) {
    let service = app.state::<PreviewService>();
    let mut inner = service.lock();
    inner.over_dock = false;
    if inner.visible {
        hide_locked(app, &mut inner);
    } else {
        drop(inner);
        dock::emit_to_docks(app, events::PREVIEW_HIDDEN, &());
    }
}
