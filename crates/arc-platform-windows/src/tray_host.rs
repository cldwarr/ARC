//! ARC Tray, variant B: ARC hosts the notification area itself
//! (docs/windows-compatibility/system-tray.md §6, spike S7, ADR-0017).
//!
//! `Shell_NotifyIcon` delivers icons to the first top-level `Shell_TrayWnd`.
//! The host owns such a window, kept first among top-most windows, and
//! **forwards every `WM_COPYDATA` unchanged to Explorer's `Shell_TrayWnd`,
//! returning Explorer's answer** — tray icons and AppBar messages keep working
//! in Windows, and if ARC stops or crashes nothing is lost: the window goes
//! away and Explorer already has every icon. On start and stop the host
//! broadcasts `TaskbarCreated`, so running apps register their icons again.
//!
//! The window mirrors the rectangle of Explorer's taskbar (and a
//! `TrayNotifyWnd` child mirrors Explorer's), so apps that read the taskbar
//! position from `Shell_TrayWnd` still find it. Explorer is never stopped or
//! changed.
//!
//! One thread (`arc-tray-host`) owns the window. Its state lives in a
//! thread-local and is never borrowed while a message is forwarded (the
//! forward pumps sent messages, so the window procedure may re-enter).

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::thread::JoinHandle;

use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, SelectObject,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW,
    RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DI_NORMAL, DefWindowProcW, DestroyWindow,
    DispatchMessageW, DrawIconEx, FindWindowExW, GetCursorPos, GetMessageW, GetWindowRect,
    GetWindowThreadProcessId, HICON, HWND_BROADCAST, HWND_TOPMOST, IsWindow, MSG, MoveWindow,
    PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SMTO_ABORTIFHUNG,
    SWP_NOACTIVATE, SendMessageTimeoutW, SendNotifyMessageW, SetTimer, SetWindowPos,
    TranslateMessage, WM_CLOSE, WM_CONTEXTMENU, WM_COPYDATA, WM_DESTROY, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_TIMER, WM_USER, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{GUID, HSTRING, PCWSTR, PWSTR, w};

use crate::RawHwnd;

const SHELLTRAY_SIGNATURE: u32 = 0x3475_3423;
const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 0x1;
const NIF_ICON: u32 = 0x2;
const NIF_TIP: u32 = 0x4;
const NIF_STATE: u32 = 0x8;
const NIF_GUID: u32 = 0x20;
const NIS_HIDDEN: u32 = 0x1;
const NIN_SELECT: u32 = WM_USER;
const NIN_KEYSELECT: u32 = WM_USER + 1;

/// Keep first among top-most windows and mirror Explorer's taskbar.
const TIMER_TOP: usize = 1;
/// Report changes at most this often (apps such as Task Manager animate).
const TIMER_REPORT: usize = 2;
/// Remove icons whose window is gone (the app crashed).
const TIMER_PRUNE: usize = 3;
const TOP_MS: u32 = 1000;
const REPORT_MS: u32 = 120;
const PRUNE_MS: u32 = 5000;
/// Forwarding never waits longer for Explorer.
const FORWARD_TIMEOUT_MS: u32 = 2000;
/// Icons are rendered at this size (enough for 16–20 CSS px on 150 %).
const ICON_PX: i32 = 32;

/// Windows' own indicators that ARC draws itself: volume, network, power.
const SYSTEM_ICON_GUIDS: [u128; 3] = [
    0x7820ae73_23e3_4229_82c1_e41cb67d5b9c,
    0x7820ae74_23e3_4229_82c1_e41cb67d5b9c,
    0x7820ae75_23e3_4229_82c1_e41cb67d5b9c,
];

/// One notification-area icon.
#[derive(Debug, Clone, PartialEq)]
pub struct TrayIcon {
    /// Stable while the icon exists.
    pub key: u64,
    pub owner: RawHwnd,
    pub uid: u32,
    pub guid: Option<u128>,
    pub callback: u32,
    pub version: u32,
    pub tooltip: String,
    /// The app hid it (`NIS_HIDDEN`).
    pub hidden: bool,
    /// Shown on the taskbar, not in the overflow (Windows settings).
    pub promoted: bool,
    pub exe: Option<String>,
    pub png: Option<Arc<Vec<u8>>>,
    /// Changes whenever the image changes.
    pub revision: u32,
}

impl TrayIcon {
    /// Stable across restarts: `guid:<hex>` or `<exe file name>|<uid>`.
    pub fn pin_id(&self) -> String {
        match self.guid {
            Some(g) => format!("guid:{g:032x}"),
            None => format!(
                "{}|{}",
                self.exe.as_deref().map(file_name).unwrap_or_default(),
                self.uid
            ),
        }
    }
}

/// How the user clicked an icon in ARC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayClick {
    Left,
    Right,
    Double,
    Middle,
    /// The pointer entered the icon.
    Hover,
    /// Enter or Space on a focused icon.
    Key,
}

/// `NOTIFYICONDATAW` as it travels in `WM_COPYDATA` (32-bit handles).
#[repr(C)]
#[derive(Clone, Copy)]
struct Nid32 {
    cb_size: u32,
    hwnd: u32,
    uid: u32,
    flags: u32,
    callback: u32,
    hicon: u32,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    version: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid: GUID,
    balloon_icon: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TrayData {
    signature: u32,
    message: u32,
    nid: Nid32,
}

type Report = std::rc::Rc<dyn Fn(Vec<TrayIcon>)>;

struct Host {
    hwnd: HWND,
    notify: HWND,
    explorer: Option<HWND>,
    icons: Vec<TrayIcon>,
    dirty: bool,
    taskbar_created: u32,
    report: Report,
    /// Windows "show on taskbar" settings, refreshed with the prune timer.
    promotions: Vec<Promotion>,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    /// The host itself is broadcasting `TaskbarCreated` (it reaches its own window too).
    static BROADCASTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Tells every app to register its icons again (with ARC first, or with
/// Explorer once the host is gone).
fn broadcast_taskbar_created(message: u32) {
    BROADCASTING.with(|b| b.set(true));
    // SAFETY: a notification; windows of this thread get it synchronously.
    let _ = unsafe { SendNotifyMessageW(HWND_BROADCAST, message, WPARAM(0), LPARAM(0)) };
    BROADCASTING.with(|b| b.set(false));
}

fn with_host<R>(f: impl FnOnce(&mut Host) -> R) -> Option<R> {
    HOST.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}

fn hwnd_of(value: u32) -> HWND {
    // 32-bit handle values are sign-extended (WOW64 rules).
    HWND(value as i32 as isize as *mut _)
}

fn key_of(owner: u32, uid: u32, guid: Option<u128>) -> u64 {
    let mut h = DefaultHasher::new();
    match guid {
        Some(g) => g.hash(&mut h),
        None => (owner, uid).hash(&mut h),
    }
    h.finish()
}

fn wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn owner_pid(owner: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: plain query; a stale handle yields 0.
    unsafe { GetWindowThreadProcessId(owner, Some(&mut pid)) };
    pid
}

/// Explorer's `Shell_TrayWnd`: the first one that is not `own`.
fn explorer_tray(own: HWND) -> Option<HWND> {
    let mut after: Option<HWND> = None;
    for _ in 0..8 {
        // SAFETY: plain window lookup.
        let next =
            unsafe { FindWindowExW(None, after, w!("Shell_TrayWnd"), PCWSTR::null()) }.ok()?;
        if next != own {
            return Some(next);
        }
        after = Some(next);
    }
    None
}

fn bgra_to_rgba(pixels: &mut [u8]) {
    let has_alpha = pixels.chunks_exact(4).any(|p| p[3] != 0);
    for p in pixels.chunks_exact_mut(4) {
        p.swap(0, 2);
        if !has_alpha {
            if p[..3].iter().any(|c| *c != 0) {
                p[3] = 255;
            }
            continue;
        }
        let a = u16::from(p[3]);
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = ((u16::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

/// The icon as a PNG at ICON_PX.
fn render(icon: HICON) -> Option<Vec<u8>> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: ICON_PX,
            biHeight: -ICON_PX,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: a memory DC and DIB section owned here and freed below; the
    // icon handle is valid while its sender waits for this message.
    let mut pixels = unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, bmp.into());
        let drawn = DrawIconEx(dc, 0, 0, icon, ICON_PX, ICON_PX, 0, None, DI_NORMAL);
        let len = (ICON_PX * ICON_PX * 4) as usize;
        let pixels = std::slice::from_raw_parts(bits as *const u8, len).to_vec();
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        drawn.ok()?;
        pixels
    };
    bgra_to_rgba(&mut pixels);
    crate::shell::encode_png(ICON_PX as u32, ICON_PX as u32, &pixels).ok()
}

fn record(host: &mut Host, data: &TrayData) {
    let nid = data.nid;
    let guid = (nid.flags & NIF_GUID != 0)
        .then(|| nid.guid.to_u128())
        .filter(|g| *g != 0);
    if guid.is_some_and(|g| SYSTEM_ICON_GUIDS.contains(&g)) {
        return;
    }
    let key = key_of(nid.hwnd, nid.uid, guid);
    match data.message {
        NIM_DELETE => {
            let before = host.icons.len();
            host.icons.retain(|i| i.key != key);
            host.dirty |= host.icons.len() != before;
        }
        NIM_ADD | NIM_MODIFY | NIM_SETVERSION => {
            let index = match host.icons.iter().position(|i| i.key == key) {
                Some(i) => i,
                None => {
                    let owner = hwnd_of(nid.hwnd);
                    host.icons.push(TrayIcon {
                        key,
                        owner: RawHwnd(owner.0 as isize),
                        uid: nid.uid,
                        guid,
                        callback: 0,
                        version: 0,
                        tooltip: String::new(),
                        hidden: false,
                        promoted: false,
                        exe: crate::taskbar::process_path(owner_pid(owner)),
                        png: None,
                        revision: 0,
                    });
                    host.icons.len() - 1
                }
            };
            let icon = &mut host.icons[index];
            if data.message == NIM_SETVERSION {
                icon.version = nid.version;
                return;
            }
            if nid.hwnd != 0 {
                icon.owner = RawHwnd(hwnd_of(nid.hwnd).0 as isize);
            }
            if nid.flags & NIF_MESSAGE != 0 {
                icon.callback = nid.callback;
            }
            if nid.flags & NIF_TIP != 0 {
                icon.tooltip = wide(&nid.tip);
            }
            if nid.flags & NIF_STATE != 0 && nid.state_mask & NIS_HIDDEN != 0 {
                icon.hidden = nid.state & NIS_HIDDEN != 0;
            }
            if nid.flags & NIF_ICON != 0 && nid.hicon != 0 {
                if let Some(png) = render(HICON(hwnd_of(nid.hicon).0)) {
                    if icon.png.as_deref() != Some(&png) {
                        icon.png = Some(Arc::new(png));
                        icon.revision = icon.revision.wrapping_add(1);
                    }
                }
            }
            host.dirty = true;
        }
        _ => {}
    }
}

/// Forwards a `WM_COPYDATA` to Explorer and returns its answer.
fn forward(explorer: Option<HWND>, wparam: WPARAM, lparam: LPARAM, fallback: isize) -> LRESULT {
    let Some(explorer) = explorer else {
        return LRESULT(fallback);
    };
    let mut result = 0usize;
    // SAFETY: the COPYDATASTRUCT stays valid for this message; the system
    // marshals it to Explorer.
    let sent = unsafe {
        SendMessageTimeoutW(
            explorer,
            WM_COPYDATA,
            wparam,
            lparam,
            SMTO_ABORTIFHUNG,
            FORWARD_TIMEOUT_MS,
            Some(&mut result),
        )
    };
    if sent.0 == 0 {
        tracing::debug!("Explorer did not answer a forwarded tray message");
        return LRESULT(fallback);
    }
    LRESULT(result as isize)
}

/// Mirrors Explorer's taskbar rectangles and stays first among top-most windows.
fn keep_on_top(host: &mut Host) {
    // SAFETY: our own windows; Explorer's are only read.
    unsafe {
        if host.explorer.is_none_or(|h| !IsWindow(Some(h)).as_bool()) {
            host.explorer = explorer_tray(host.hwnd);
        }
        let mut rect = RECT::default();
        let have = host
            .explorer
            .is_some_and(|e| GetWindowRect(e, &mut rect).is_ok());
        let (x, y, w, h) = if have {
            (
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
            )
        } else {
            (0, 0, 0, 0)
        };
        let _ = SetWindowPos(host.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
        if let Some(notify) = host
            .explorer
            .and_then(|e| FindWindowExW(Some(e), None, w!("TrayNotifyWnd"), PCWSTR::null()).ok())
        {
            let mut n = RECT::default();
            if GetWindowRect(notify, &mut n).is_ok() {
                let _ = MoveWindow(
                    host.notify,
                    n.left - x,
                    n.top - y,
                    n.right - n.left,
                    n.bottom - n.top,
                    false,
                );
            }
        }
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            // SAFETY: Windows passes a valid COPYDATASTRUCT with WM_COPYDATA.
            let cds = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
            let mut fallback = 0;
            if cds.dwData == 1 && cds.cbData as usize >= 8 && !cds.lpData.is_null() {
                // SAFETY: copies at most our layout from the message buffer;
                // older, shorter layouts stay zero-padded.
                let mut data: TrayData = unsafe { std::mem::zeroed() };
                let n = (cds.cbData as usize).min(std::mem::size_of::<TrayData>());
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        cds.lpData as *const u8,
                        (&raw mut data).cast::<u8>(),
                        n,
                    );
                }
                if data.signature == SHELLTRAY_SIGNATURE {
                    with_host(|host| record(host, &data));
                    fallback = 1;
                }
            }
            let explorer = with_host(|host| host.explorer).flatten();
            forward(explorer, wparam, lparam, fallback)
        }
        WM_TIMER => {
            match wparam.0 {
                TIMER_TOP => {
                    with_host(keep_on_top);
                }
                TIMER_REPORT => report_now(),
                TIMER_PRUNE => {
                    with_host(|host| {
                        let before = host.icons.len();
                        // SAFETY: plain validity check.
                        host.icons.retain(|i| {
                            unsafe { IsWindow(Some(HWND(i.owner.0 as *mut _))) }.as_bool()
                        });
                        host.dirty |= host.icons.len() != before;
                        let promotions = promoted_icons();
                        if promotions != host.promotions {
                            host.promotions = promotions;
                            host.dirty = true;
                        }
                    });
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            // SAFETY: our own window.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => {
            let created = with_host(|h| h.taskbar_created).unwrap_or(0);
            if created != 0 && msg == created {
                if BROADCASTING.with(std::cell::Cell::get) {
                    return LRESULT(0);
                }
                // Explorer restarted: find its new tray; apps re-register by
                // themselves and reach us first.
                with_host(|host| {
                    host.explorer = None;
                    keep_on_top(host);
                });
                tracing::info!("Explorer restarted; ARC tray host follows the new taskbar");
                return LRESULT(0);
            }
            // SAFETY: default handling.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

/// Sends the snapshot if something changed.
fn report_now() {
    let snapshot = with_host(|host| {
        if !host.dirty {
            return None;
        }
        host.dirty = false;
        for icon in &mut host.icons {
            icon.promoted = is_promoted(&host.promotions, icon);
        }
        Some((
            std::rc::Rc::clone(&host.report),
            host.icons
                .iter()
                .filter(|i| !i.hidden)
                .cloned()
                .collect::<Vec<_>>(),
        ))
    })
    .flatten();
    // The callback runs without the state borrowed.
    if let Some((report, icons)) = snapshot {
        report(icons);
    }
}

// ---- Windows "show on taskbar" settings ---------------------------------------

/// One entry of `HKCU\Control Panel\NotifyIconSettings` (Windows 11).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Promotion {
    exe: String,
    uid: Option<u32>,
    guid: Option<u128>,
    promoted: bool,
}

const SETTINGS_KEY: &str = r"Control Panel\NotifyIconSettings";

fn reg_string(key: &HSTRING, name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: `buf` holds `size` bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    (status == ERROR_SUCCESS).then(|| wide(&buf))
}

fn reg_dword(key: &HSTRING, name: PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4u32;
    // SAFETY: `value` holds 4 bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    (status == ERROR_SUCCESS).then_some(value)
}

fn parse_guid(text: &str) -> Option<u128> {
    let hex: String = text.chars().filter(char::is_ascii_hexdigit).collect();
    (hex.len() == 32)
        .then(|| u128::from_str_radix(&hex, 16).ok())
        .flatten()
}

fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
        .to_lowercase()
}

fn promoted_icons() -> Vec<Promotion> {
    let mut out = Vec::new();
    let mut root = HKEY::default();
    // SAFETY: the key is closed below.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(SETTINGS_KEY),
            None,
            KEY_READ,
            &mut root,
        )
    };
    if status != ERROR_SUCCESS {
        return out;
    }
    for index in 0..512 {
        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        // SAFETY: `name` holds `len` characters.
        let status = unsafe {
            RegEnumKeyExW(
                root,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            break;
        }
        let sub = HSTRING::from(format!("{SETTINGS_KEY}\\{}", wide(&name)));
        let Some(exe) = reg_string(&sub, w!("ExecutablePath")) else {
            continue;
        };
        out.push(Promotion {
            exe: file_name(&exe),
            uid: reg_dword(&sub, w!("UID")),
            guid: reg_string(&sub, w!("IconGuid"))
                .as_deref()
                .and_then(parse_guid),
            promoted: reg_dword(&sub, w!("IsPromoted")) == Some(1),
        });
    }
    // SAFETY: opened above.
    let _ = unsafe { RegCloseKey(root) };
    out
}

/// Pure: whether Windows shows `icon` on the taskbar (not in the overflow).
fn is_promoted(settings: &[Promotion], icon: &TrayIcon) -> bool {
    let exe = icon.exe.as_deref().map(file_name);
    settings.iter().any(|p| {
        p.promoted
            && match (icon.guid, p.guid) {
                (Some(a), Some(b)) => a == b,
                (None, None) => exe.as_deref() == Some(p.exe.as_str()) && p.uid == Some(icon.uid),
                _ => false,
            }
    })
}

// ---- clicks -------------------------------------------------------------------

/// Pure: the callback messages Explorer sends for a click, in order.
fn click_messages(click: TrayClick, version: u32) -> Vec<u32> {
    let v4 = version >= 4;
    let mut out = match click {
        TrayClick::Left => vec![WM_LBUTTONDOWN, WM_LBUTTONUP],
        TrayClick::Right => vec![WM_RBUTTONDOWN, WM_RBUTTONUP],
        TrayClick::Double => vec![WM_LBUTTONDBLCLK],
        TrayClick::Middle => vec![WM_MBUTTONDOWN, WM_MBUTTONUP],
        TrayClick::Hover => vec![WM_MOUSEMOVE],
        TrayClick::Key => vec![],
    };
    if v4 {
        match click {
            TrayClick::Left => out.push(NIN_SELECT),
            TrayClick::Right => out.push(WM_CONTEXTMENU),
            TrayClick::Key => out.push(NIN_KEYSELECT),
            _ => {}
        }
    } else if click == TrayClick::Key {
        out = vec![WM_LBUTTONDOWN, WM_LBUTTONUP];
    }
    out
}

/// Sends `icon`'s app the messages of a click at the pointer, as Explorer
/// does. The app may take the foreground (to show its window or
/// menu): ARC received the click, so it can pass that right on.
pub fn click(icon: &TrayIcon, kind: TrayClick) {
    if icon.callback == 0 {
        return;
    }
    let owner = HWND(icon.owner.0 as *mut _);
    // SAFETY: plain calls; a stale owner makes them fail harmlessly.
    unsafe {
        if !IsWindow(Some(owner)).as_bool() {
            return;
        }
        if kind != TrayClick::Hover {
            let _ = AllowSetForegroundWindow(owner_pid(owner));
        }
        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        let (x, y) = (point.x, point.y);
        for message in click_messages(kind, icon.version) {
            let (wparam, lparam) = if icon.version >= 4 {
                let xy = (x as u16 as usize) | ((y as u16 as usize) << 16);
                (
                    xy,
                    (message as usize & 0xffff) | ((icon.uid as usize & 0xffff) << 16),
                )
            } else {
                (icon.uid as usize, message as usize)
            };
            let _ = SendNotifyMessageW(
                owner,
                icon.callback,
                WPARAM(wparam),
                LPARAM(lparam as isize),
            );
        }
    }
}

// ---- lifetime -----------------------------------------------------------------

/// The running host. Dropping it removes ARC's `Shell_TrayWnd` and hands every
/// icon back to Explorer.
#[derive(Debug)]
pub struct TrayHost {
    hwnd: Arc<AtomicIsize>,
    thread: Option<JoinHandle<()>>,
}

impl TrayHost {
    /// Starts hosting. `report` gets every visible icon whenever they change
    /// (on the host thread; keep it short).
    pub fn start(report: impl Fn(Vec<TrayIcon>) + Send + 'static) -> std::io::Result<Self> {
        let hwnd = Arc::new(AtomicIsize::new(0));
        let shared = Arc::clone(&hwnd);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<bool>();
        let thread = std::thread::Builder::new()
            .name("arc-tray-host".into())
            .spawn(move || run(std::rc::Rc::new(report), &shared, &ready_tx))?;
        let ok = ready_rx.recv().unwrap_or(false);
        let host = Self {
            hwnd,
            thread: Some(thread),
        };
        if ok {
            Ok(host)
        } else {
            drop(host);
            Err(std::io::Error::other(
                "the tray host window was not created",
            ))
        }
    }
}

impl Drop for TrayHost {
    fn drop(&mut self) {
        let hwnd = self.hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            // SAFETY: posts to the host's own window.
            let _ =
                unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(report: Report, hwnd_out: &AtomicIsize, ready: &std::sync::mpsc::Sender<bool>) {
    // SAFETY: window creation and the message loop on this thread; the
    // window is destroyed before the thread ends.
    unsafe {
        let Ok(instance) = GetModuleHandleW(None) else {
            let _ = ready.send(false);
            return;
        };
        for class in [w!("Shell_TrayWnd"), w!("TrayNotifyWnd")] {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(if class == w!("Shell_TrayWnd") {
                    wndproc
                } else {
                    child_proc
                }),
                hInstance: instance.into(),
                lpszClassName: class,
                ..Default::default()
            };
            // Already registered on an earlier start: fine.
            let _ = RegisterClassExW(&wc);
        }
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("Shell_TrayWnd"),
            w!(""),
            WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        ) else {
            let _ = ready.send(false);
            return;
        };
        let notify = CreateWindowExW(
            Default::default(),
            w!("TrayNotifyWnd"),
            w!(""),
            WS_CHILD,
            0,
            0,
            0,
            0,
            Some(hwnd),
            None,
            Some(instance.into()),
            None,
        )
        .unwrap_or_default();
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        HOST.with(|cell| {
            *cell.borrow_mut() = Some(Host {
                hwnd,
                notify,
                explorer: explorer_tray(hwnd),
                icons: Vec::new(),
                dirty: true,
                taskbar_created,
                promotions: promoted_icons(),
                report,
            });
        });
        with_host(keep_on_top);
        hwnd_out.store(hwnd.0 as isize, Ordering::Release);
        let _ = ready.send(true);
        tracing::info!("ARC tray host started");

        // Apps register their icons again, now with ARC first.
        broadcast_taskbar_created(taskbar_created);
        SetTimer(Some(hwnd), TIMER_TOP, TOP_MS, None);
        SetTimer(Some(hwnd), TIMER_REPORT, REPORT_MS, None);
        SetTimer(Some(hwnd), TIMER_PRUNE, PRUNE_MS, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        hwnd_out.store(0, Ordering::Release);
        HOST.with(|cell| cell.borrow_mut().take());
        // Safety net: Explorer already has every icon through forwarding.
        broadcast_taskbar_created(taskbar_created);
        tracing::info!("ARC tray host stopped; icons handed back to Explorer");
    }
}

extern "system" fn child_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: default handling.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(exe: &str, uid: u32, guid: Option<u128>) -> TrayIcon {
        TrayIcon {
            key: 1,
            owner: RawHwnd(0),
            uid,
            guid,
            callback: 0x8001,
            version: 0,
            tooltip: String::new(),
            hidden: false,
            promoted: false,
            exe: Some(format!(r"C:\Apps\{exe}")),
            png: None,
            revision: 0,
        }
    }

    #[test]
    fn promotion_matches_exe_and_uid_or_guid() {
        let settings = vec![
            Promotion {
                exe: "steam.exe".into(),
                uid: Some(1),
                guid: None,
                promoted: true,
            },
            Promotion {
                exe: "discord.exe".into(),
                uid: None,
                guid: Some(7),
                promoted: true,
            },
            Promotion {
                exe: "chrome.exe".into(),
                uid: Some(4),
                guid: None,
                promoted: false,
            },
        ];
        assert!(is_promoted(&settings, &icon("Steam.exe", 1, None)));
        assert!(!is_promoted(&settings, &icon("steam.exe", 2, None)));
        assert!(is_promoted(&settings, &icon("Discord.exe", 3, Some(7))));
        assert!(!is_promoted(&settings, &icon("chrome.exe", 4, None)));
    }

    #[test]
    fn clicks_follow_the_icon_version() {
        assert_eq!(
            click_messages(TrayClick::Left, 0),
            [WM_LBUTTONDOWN, WM_LBUTTONUP]
        );
        assert_eq!(
            click_messages(TrayClick::Left, 4),
            [WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT]
        );
        assert_eq!(
            click_messages(TrayClick::Right, 4),
            [WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU]
        );
        assert_eq!(click_messages(TrayClick::Key, 4), [NIN_KEYSELECT]);
        assert_eq!(
            click_messages(TrayClick::Key, 0),
            [WM_LBUTTONDOWN, WM_LBUTTONUP]
        );
    }

    #[test]
    fn guids_parse_from_registry_text() {
        assert_eq!(
            parse_guid("{7820AE73-23E3-4229-82C1-E41CB67D5B9C}"),
            Some(0x7820ae73_23e3_4229_82c1_e41cb67d5b9c)
        );
        assert_eq!(parse_guid("nope"), None);
    }
}
