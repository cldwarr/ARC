//! Native styling and placement of windows created by Tauri.
//!
//! Every function here receives a [`RawHwnd`] that belongs to this process and
//! must be called on the thread that owns the window (the Tauri main thread).

use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, HRGN, RGN_OR, SetWindowRgn,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, HWND_TOPMOST, SPI_SETWORKAREA, SW_HIDE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_NCACTIVATE,
    WM_NCDESTROY, WM_NCPAINT, WM_SETTINGCHANGE, WS_BORDER, WS_CAPTION, WS_DLGFRAME,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
    WS_SYSMENU, WS_THICKFRAME,
};

use crate::{PlatformError, RawHwnd};

fn hwnd(raw: RawHwnd) -> HWND {
    HWND(raw.0 as *mut c_void)
}

/// Makes a window behave like a taskbar surface (ADR-0008):
/// - `WS_EX_NOACTIVATE`: clicking it does not take focus from the user's app;
/// - `WS_EX_TOOLWINDOW`: not shown in Alt+Tab or the Windows taskbar;
/// - frameless like [`make_tool_window`]: the Dock still takes the focus
///   while one of its menus is open, and without this Windows paints a light
///   title bar over it for a frame on every activation change.
///
/// Must run on the window's own thread (the subclass is installed there).
pub fn make_non_activating_tool_window(raw: RawHwnd) -> Result<(), PlatformError> {
    // Tauri sets WS_EX_APPWINDOW on undecorated windows; it would make the
    // Dock count as a taskbar window (spike S3).
    set_frameless_styles(
        raw,
        (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize,
        WS_EX_APPWINDOW.0 as isize,
    )?;
    install_frameless_subclass(raw)
}

/// Turns the window into a plain popup (no frame styles) and adjusts its
/// extended styles, then applies the change.
fn set_frameless_styles(
    raw: RawHwnd,
    ex_add: isize,
    ex_remove: isize,
) -> Result<(), PlatformError> {
    let h = hwnd(raw);
    // SAFETY: `h` is a live top-level window of this process; reading and
    // writing window styles has no pointer arguments.
    unsafe {
        let frame = (WS_CAPTION.0
            | WS_BORDER.0
            | WS_DLGFRAME.0
            | WS_THICKFRAME.0
            | WS_SYSMENU.0
            | WS_MINIMIZEBOX.0
            | WS_MAXIMIZEBOX.0) as isize;
        let base = GetWindowLongPtrW(h, GWL_STYLE);
        SetWindowLongPtrW(h, GWL_STYLE, (base & !frame) | WS_POPUP.0 as isize);
        let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
        SetWindowLongPtrW(h, GWL_EXSTYLE, (style | ex_add) & !ex_remove);
        // Style changes take effect only after a frame change.
        SetWindowPos(
            h,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .map_err(|e| PlatformError::win32("SetWindowPos", e))
    }
}

/// Switches off non-client painting: even without frame styles, the default
/// handling of activation paints a light title bar with the window text for a
/// frame, before the WebView draws.
fn install_frameless_subclass(raw: RawHwnd) -> Result<(), PlatformError> {
    // SAFETY: `raw` is a live window of this process and this runs on its
    // thread; the subclass carries no data.
    if unsafe { SetWindowSubclass(hwnd(raw), Some(frameless_subclass_proc), FRAMELESS_ID, 0) }
        .as_bool()
    {
        Ok(())
    } else {
        Err(PlatformError::win32(
            "SetWindowSubclass",
            "returned FALSE (must run on the window's thread)",
        ))
    }
}

/// Keeps a window out of Alt+Tab and the Windows taskbar while it can still
/// take focus (ARC Panels need the keyboard: Esc, Tab, text input).
///
/// The window also becomes a plain popup without any frame styles. Tauri's
/// undecorated windows keep `WS_CAPTION` and only hide it; when such a window
/// is activated, Windows paints the (tool-window) title bar with its close
/// button over the content for a moment, or for good while it stays active.
pub fn make_tool_window(raw: RawHwnd) -> Result<(), PlatformError> {
    set_frameless_styles(
        raw,
        WS_EX_TOOLWINDOW.0 as isize,
        (WS_EX_APPWINDOW.0 | WS_EX_NOACTIVATE.0) as isize,
    )?;
    install_frameless_subclass(raw)
}

const FRAMELESS_ID: usize = 0x4152_4346; // "ARCF"

unsafe extern "system" fn frameless_subclass_proc(
    h: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    match msg {
        // lParam -1: update the active state without repainting the frame.
        // SAFETY: forwarding to the next procedure with a documented value.
        WM_NCACTIVATE => return unsafe { DefSubclassProc(h, msg, wparam, LPARAM(-1)) },
        // The window has no frame to paint.
        WM_NCPAINT => return LRESULT(0),
        WM_NCDESTROY => {
            // SAFETY: last message for this window; no data to reclaim.
            unsafe {
                let _ = RemoveWindowSubclass(h, Some(frameless_subclass_proc), id);
            }
        }
        _ => {}
    }
    // SAFETY: forwarding the unchanged message to the next procedure.
    unsafe { DefSubclassProc(h, msg, wparam, lparam) }
}

/// Moves, resizes and keeps the window topmost without activating it.
/// `show` also makes it visible (still without activation).
pub fn place_topmost(
    raw: RawHwnd,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    show: bool,
) -> Result<(), PlatformError> {
    let mut flags = SWP_NOACTIVATE;
    if show {
        flags |= SWP_SHOWWINDOW;
    }
    // SAFETY: `raw` is a live window of this process; no pointer arguments.
    unsafe { SetWindowPos(hwnd(raw), Some(HWND_TOPMOST), x, y, width, height, flags) }
        .map_err(|e| PlatformError::win32("SetWindowPos", e))
}

pub fn hide(raw: RawHwnd) {
    // SAFETY: `raw` is a live window of this process. The return value is the
    // previous visibility, not an error.
    let _ = unsafe { ShowWindow(hwnd(raw), SW_HIDE) };
}

/// A rounded rectangle in window-relative physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegionShape {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub radius: i32,
}

/// Restricts the window's visible and hit-testable area to the union of
/// `shapes`. Everything outside is not part of the window: it is not drawn
/// and clicks reach the windows below, in any process.
pub fn set_region(raw: RawHwnd, shapes: &[RegionShape]) -> Result<(), PlatformError> {
    // SAFETY: GDI region handles created here are either handed to the
    // system by a successful SetWindowRgn (which then owns them) or deleted
    // on every other path. `raw` is a live window of this process.
    unsafe {
        let combined = CreateRectRgn(0, 0, 0, 0);
        if combined.is_invalid() {
            return Err(PlatformError::win32("CreateRectRgn", "returned null"));
        }
        for s in shapes {
            let d = 2 * s.radius;
            // CreateRoundRectRgn excludes the right and bottom edges.
            let part = CreateRoundRectRgn(s.x, s.y, s.x + s.width + 1, s.y + s.height + 1, d, d);
            if part.is_invalid() {
                let _ = DeleteObject(combined.into());
                return Err(PlatformError::win32("CreateRoundRectRgn", "returned null"));
            }
            CombineRgn(Some(combined), Some(combined), Some(part), RGN_OR);
            let _ = DeleteObject(part.into());
        }
        if SetWindowRgn(hwnd(raw), Some(combined), true) == 0 {
            let _ = DeleteObject(combined.into());
            return Err(PlatformError::win32(
                "SetWindowRgn",
                windows::core::Error::from_thread(),
            ));
        }
    }
    Ok(())
}

/// Removes a region set by [`set_region`].
pub fn clear_region(raw: RawHwnd) {
    // SAFETY: a null region removes the window region; `raw` is a live window.
    let _ = unsafe { SetWindowRgn(hwnd(raw), None::<HRGN>, true) };
}

/// System material behind a transparent window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    /// No system material.
    None,
    /// Acrylic used by Windows for transient surfaces (flyouts, menus).
    Acrylic,
}

/// Applies a DWM system backdrop. Returns `Ok(false)` when this Windows build
/// does not support system backdrops (before Windows 11 22H2), so the caller
/// can use its CSS fallback (design extension E2).
pub fn set_backdrop(raw: RawHwnd, backdrop: Backdrop) -> Result<bool, PlatformError> {
    let h = hwnd(raw);
    let kind = match backdrop {
        Backdrop::None => DWMSBT_NONE,
        Backdrop::Acrylic => DWMSBT_TRANSIENTWINDOW,
    };
    // Extending the frame over the whole client area lets the backdrop show
    // through transparent web content.
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    // SAFETY: `margins` and `kind` live for the duration of each call; the
    // size passed matches the pointed-to type.
    unsafe {
        if let Err(err) = DwmExtendFrameIntoClientArea(h, &margins) {
            return Err(PlatformError::win32("DwmExtendFrameIntoClientArea", err));
        }
        match DwmSetWindowAttribute(
            h,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const kind).cast(),
            size_of_u32::<i32>(),
        ) {
            Ok(()) => Ok(true),
            // E_INVALIDARG: attribute unknown to this DWM version.
            Err(err) if err.code() == windows::Win32::Foundation::E_INVALIDARG => Ok(false),
            Err(err) => Err(PlatformError::win32("DwmSetWindowAttribute", err)),
        }
    }
}

/// Tells DWM whether the window content is dark, which also selects the dark
/// tint of the system backdrop.
pub fn set_dark_mode(raw: RawHwnd, dark: bool) -> Result<(), PlatformError> {
    let value: i32 = i32::from(dark);
    // SAFETY: `value` lives for the call; the size matches its type.
    unsafe {
        DwmSetWindowAttribute(
            hwnd(raw),
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const value).cast(),
            size_of_u32::<i32>(),
        )
    }
    .map_err(|e| PlatformError::win32("DwmSetWindowAttribute", e))
}

fn size_of_u32<T>() -> u32 {
    u32::try_from(std::mem::size_of::<T>()).unwrap_or(u32::MAX)
}

/// What Windows told a watched window (display changes and app-bar
/// notifications).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowNotice {
    /// Resolution or monitor topology changed (`WM_DISPLAYCHANGE`).
    Topology,
    /// The work area changed, e.g. the taskbar moved or auto-hide toggled.
    WorkArea,
    /// The window's monitor DPI changed (`WM_DPICHANGED`).
    Dpi,
    /// Another app bar moved or changed state (`ABN_POSCHANGED`, `ABN_STATECHANGE`).
    AppBarChanged,
    /// A full-screen app opened (`true`) or closed (`false`) (`ABN_FULLSCREENAPP`).
    FullScreen(bool),
}

type NoticeCallback = Box<dyn Fn(WindowNotice) + Send + Sync + 'static>;

const SUBCLASS_ID: usize = 0x4152_4344; // "ARCD"

/// Calls `callback` when Windows reports display changes or app-bar
/// notifications (see [`crate::appbar`]) to `raw`.
/// Event-driven: these messages are broadcast to top-level windows, so no
/// polling is needed. The callback runs on the window's thread inside the
/// window procedure: it must be quick and must not re-enter the window
/// synchronously (post work instead). The subscription ends when the window
/// is destroyed.
pub fn watch_window(
    raw: RawHwnd,
    callback: impl Fn(WindowNotice) + Send + Sync + 'static,
) -> Result<(), PlatformError> {
    let boxed: Box<NoticeCallback> = Box::new(Box::new(callback));
    let data = Box::into_raw(boxed);
    // SAFETY: `data` is a leaked Box that `notice_subclass_proc` reclaims
    // exactly once on WM_NCDESTROY (or here if registration fails).
    unsafe {
        if SetWindowSubclass(
            hwnd(raw),
            Some(notice_subclass_proc),
            SUBCLASS_ID,
            data as usize,
        )
        .as_bool()
        {
            Ok(())
        } else {
            drop(Box::from_raw(data));
            Err(PlatformError::win32("SetWindowSubclass", "returned FALSE"))
        }
    }
}

unsafe extern "system" fn notice_subclass_proc(
    h: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    let callback = data as *const NoticeCallback;
    let change = match msg {
        WM_DISPLAYCHANGE => Some(WindowNotice::Topology),
        WM_SETTINGCHANGE if wparam.0 == SPI_SETWORKAREA.0 as usize => Some(WindowNotice::WorkArea),
        WM_DPICHANGED => Some(WindowNotice::Dpi),
        crate::appbar::CALLBACK_MESSAGE => match wparam.0 {
            crate::appbar::ABN_FULLSCREENAPP => Some(WindowNotice::FullScreen(lparam.0 != 0)),
            crate::appbar::ABN_POSCHANGED | crate::appbar::ABN_STATECHANGE => {
                Some(WindowNotice::AppBarChanged)
            }
            _ => None,
        },
        _ => None,
    };
    if let Some(change) = change {
        // SAFETY: `callback` came from `watch_display_changes` and stays valid
        // until WM_NCDESTROY below. A panic must not unwind into the OS.
        let call = std::panic::AssertUnwindSafe(|| unsafe { (*callback)(change) });
        if std::panic::catch_unwind(call).is_err() {
            tracing::error!("display change callback panicked");
        }
    }
    if msg == WM_NCDESTROY {
        // An app bar must be removed before its window goes away, or the
        // shell may keep its reserved space.
        crate::appbar::remove(RawHwnd(h.0 as isize));
        // SAFETY: last message for this window; reclaim the Box exactly once.
        unsafe {
            let _ = RemoveWindowSubclass(h, Some(notice_subclass_proc), id);
            drop(Box::from_raw(data as *mut NoticeCallback));
        }
    }
    // SAFETY: forwarding the unchanged message to the next procedure.
    unsafe { DefSubclassProc(h, msg, wparam, lparam) }
}
