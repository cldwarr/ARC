//! Top-level windows as the Windows taskbar sees them: enumeration, the
//! "belongs on the taskbar" filter, application identity and window actions.
//!
//! Identity uses COM (`SHGetPropertyStoreForWindow`), so [`describe`] must
//! run on a thread with COM initialized (see [`crate::worker::ComApartment`]).

use std::ffi::c_void;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_AppUserModel_ID, PKEY_FileDescription, PKEY_Link_TargetParsingPath,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{IShellItem2, SHCreateItemFromParsingName};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GA_ROOT, GA_ROOTOWNER, GW_OWNER, GWL_EXSTYLE, GetAncestor,
    GetClassNameW, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, PostMessageW, SC_CLOSE, SW_MINIMIZE, SW_RESTORE, SetForegroundWindow,
    ShowWindowAsync, WM_SYSCOMMAND, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, HSTRING, PWSTR, w};

use crate::{PlatformError, RawHwnd};

fn hwnd(raw: RawHwnd) -> HWND {
    HWND(raw.0 as *mut c_void)
}

fn raw(h: HWND) -> RawHwnd {
    RawHwnd(h.0 as isize)
}

/// Converts a handle to the 32-bit window id used by the contracts. Window
/// handles have 32 significant bits on 64-bit Windows (shared with 32-bit
/// processes), so the truncation is lossless.
pub fn window_id(raw: RawHwnd) -> u32 {
    raw.0 as u32
}

/// The handle for a window id (sign-extended, as Windows does).
pub fn from_window_id(id: u32) -> RawHwnd {
    RawHwnd(id as i32 as isize)
}

/// AppsFolder id of File Explorer.
pub const EXPLORER_AUMID: &str = "Microsoft.Windows.Explorer";

/// What [`describe`] reports for a taskbar window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub hwnd: RawHwnd,
    pub title: String,
    pub minimized: bool,
    pub class_name: String,
    pub process_id: u32,
    pub exe_path: Option<String>,
    /// Explicit window AUMID, else the AUMID of the packaged process.
    pub aumid: Option<String>,
    /// True when the AUMID comes from an app package (`GetApplicationUserModelId`)
    /// rather than being set on the window; package AUMIDs resolve through
    /// `shell:AppsFolder`, explicit ones often do not.
    pub packaged: bool,
}

/// All top-level windows, in Z-order.
pub fn enumerate() -> Vec<RawHwnd> {
    unsafe extern "system" fn collect(h: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` is the `&mut Vec` passed below, alive for the call.
        let out = unsafe { &mut *(lparam.0 as *mut Vec<RawHwnd>) };
        out.push(raw(h));
        BOOL(1)
    }
    let mut out: Vec<RawHwnd> = Vec::with_capacity(256);
    // SAFETY: the callback only runs during EnumWindows and gets a pointer to
    // `out`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut out as *mut _ as isize)) };
    out
}

pub fn exists(raw: RawHwnd) -> bool {
    // SAFETY: IsWindow accepts any value.
    unsafe { IsWindow(Some(hwnd(raw))).as_bool() }
}

/// The window's rectangle in screen pixels.
pub fn rect(raw: RawHwnd) -> Option<crate::PxRect> {
    let mut r = windows::Win32::Foundation::RECT::default();
    // SAFETY: `r` is a valid out pointer; stale handles just fail.
    unsafe { GetWindowRect(hwnd(raw), &mut r) }.ok()?;
    Some(crate::PxRect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    })
}

fn ex_style(h: HWND) -> u32 {
    // SAFETY: reading a window long of a (possibly stale) handle is harmless.
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 }
}

fn is_cloaked(h: HWND) -> bool {
    let mut cloaked: u32 = 0;
    // SAFETY: the out pointer and size describe a valid u32.
    let ok = unsafe {
        DwmGetWindowAttribute(
            h,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        )
    };
    ok.is_ok() && cloaked != 0
}

/// Whether the Windows taskbar would show a button for this window:
/// visible, top-level, not cloaked (other virtual desktop, suspended app),
/// and either `WS_EX_APPWINDOW` or an unowned, activatable, non-tool window.
pub fn is_taskbar_window(raw: RawHwnd) -> bool {
    let h = hwnd(raw);
    // SAFETY: all calls accept stale handles and only read window state.
    unsafe {
        if !IsWindowVisible(h).as_bool() || GetAncestor(h, GA_ROOT) != h {
            return false;
        }
        let ex = ex_style(h);
        if ex & WS_EX_APPWINDOW.0 == 0 {
            if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
                return false;
            }
            if GetWindow(h, GW_OWNER).is_ok_and(|owner| !owner.is_invalid()) {
                return false;
            }
        }
    }
    !is_cloaked(h)
}

/// The window that owns `raw` at the top of its owner chain (e.g. Notepad
/// for its "Save as" dialog).
pub fn root_owner(raw_hwnd: RawHwnd) -> RawHwnd {
    // SAFETY: GetAncestor accepts any handle.
    let root = unsafe { GetAncestor(hwnd(raw_hwnd), GA_ROOTOWNER) };
    if root.is_invalid() {
        raw_hwnd
    } else {
        raw(root)
    }
}

pub fn foreground() -> Option<RawHwnd> {
    // SAFETY: no arguments.
    let h = unsafe { GetForegroundWindow() };
    (!h.is_invalid()).then(|| raw(h))
}

fn window_text(h: HWND) -> String {
    // SAFETY: the buffer length passed matches the buffer.
    unsafe {
        let len = GetWindowTextLengthW(h);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let copied = GetWindowTextW(h, &mut buf);
        String::from_utf16_lossy(&buf[..copied.max(0) as usize])
    }
}

fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: the buffer length passed matches the buffer.
    let len = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..len.max(0) as usize])
}

struct ProcessHandle(HANDLE);

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        // SAFETY: the handle came from OpenProcess and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn open_process(pid: u32) -> Option<ProcessHandle> {
    // SAFETY: limited query access only; failure (protected processes) is fine.
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
        .ok()
        .map(ProcessHandle)
}

fn process_image(process: &ProcessHandle) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `len` holds the buffer capacity and receives the written length.
    unsafe {
        QueryFullProcessImageNameW(
            process.0,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

fn package_aumid(process: &ProcessHandle) -> Option<String> {
    let mut buf = vec![0u16; 512];
    let mut len = buf.len() as u32;
    // SAFETY: `len` holds the buffer capacity in characters; on success the
    // buffer holds a null-terminated AUMID of `len` characters (terminator
    // included). Unpackaged processes return APPMODEL_ERROR_NO_APPLICATION.
    let err =
        unsafe { GetApplicationUserModelId(process.0, &mut len, Some(PWSTR(buf.as_mut_ptr()))) };
    if err.0 != 0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end])).filter(|s| !s.is_empty())
}

/// The AUMID an application set on the window (`PKEY_AppUserModel_ID`).
fn window_aumid(h: HWND) -> Option<String> {
    // SAFETY: COM is initialized on this thread (module contract). The
    // PROPVARIANT is cleared after use and the string freed with the COM
    // allocator exactly once.
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        let mut value = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let text = PropVariantToStringAlloc(&value);
        let _ = PropVariantClear(&mut value);
        let text = text.ok()?;
        let result = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const c_void));
        result.filter(|s| !s.is_empty())
    }
}

/// The window title.
pub fn title(raw_hwnd: RawHwnd) -> String {
    window_text(hwnd(raw_hwnd))
}

pub fn is_minimized(raw_hwnd: RawHwnd) -> bool {
    // SAFETY: reads window state only.
    unsafe { IsIconic(hwnd(raw_hwnd)).as_bool() }
}

/// Describes a window. `None` if it vanished.
pub fn describe(raw_hwnd: RawHwnd) -> Option<WindowInfo> {
    let h = hwnd(raw_hwnd);
    if !exists(raw_hwnd) {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: `pid` is a valid out pointer.
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    let class = class_name(h);

    let mut identity_pid = pid;
    let mut aumid = window_aumid(h);
    // UWP apps live in an ApplicationFrameHost frame; the app itself owns
    // the CoreWindow inside it.
    if class == "ApplicationFrameWindow" {
        // SAFETY: searching the frame's children by class; null is fine.
        let core = unsafe { FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None) };
        if let Ok(core) = core {
            let mut core_pid = 0u32;
            // SAFETY: `core_pid` is a valid out pointer.
            unsafe { GetWindowThreadProcessId(core, Some(&mut core_pid)) };
            if core_pid != 0 {
                identity_pid = core_pid;
            }
        }
    }

    let process = open_process(identity_pid);
    let exe_path = process.as_ref().and_then(process_image);
    let package = process.as_ref().and_then(package_aumid);
    let packaged = aumid.is_none() && package.is_some();
    if aumid.is_none() {
        aumid = package;
    }
    // Folder windows set no AUMID; the Windows taskbar groups them under
    // Explorer's AppsFolder entry, and so does ARC (spike S3).
    if aumid.is_none()
        && exe_path
            .as_deref()
            .is_some_and(|p| p.to_lowercase().ends_with("\\explorer.exe"))
    {
        aumid = Some(EXPLORER_AUMID.to_owned());
    }

    Some(WindowInfo {
        hwnd: raw_hwnd,
        // SAFETY: reads window state only.
        minimized: unsafe { IsIconic(h).as_bool() },
        title: window_text(h),
        class_name: class,
        process_id: identity_pid,
        exe_path,
        aumid,
        packaged,
    })
}

/// The "File description" of an executable (e.g. «Google Chrome»), which is
/// what the Windows taskbar shows for unpackaged apps. Needs COM.
pub fn file_description(path: &str) -> Option<String> {
    let name = HSTRING::from(path);
    // SAFETY: COM is initialized on this thread; the returned string is
    // freed with the COM allocator exactly once.
    unsafe {
        let item: IShellItem2 = SHCreateItemFromParsingName(&name, None).ok()?;
        let text = item.GetString(&PKEY_FileDescription).ok()?;
        let result = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const c_void));
        result
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
    }
}

/// The executable an AppsFolder entry starts (`System.Link.TargetParsingPath`),
/// e.g. `C:Windowsxplorer.exe` for `Microsoft.Windows.Explorer`. Packaged
/// apps have none. Needs COM.
pub fn apps_folder_target(aumid: &str) -> Option<String> {
    let name = HSTRING::from(format!("shell:AppsFolder\\{aumid}"));
    // SAFETY: COM is initialized on this thread; the returned string is
    // freed with the COM allocator exactly once.
    unsafe {
        let item: IShellItem2 = SHCreateItemFromParsingName(&name, None).ok()?;
        let text = item.GetString(&PKEY_Link_TargetParsingPath).ok()?;
        let result = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const c_void));
        result.filter(|s| !s.is_empty())
    }
}

/// Brings a window to the front, restoring it if minimized. Works because
/// the request follows a click the user made in ARC, which allows ARC to
/// set the foreground window.
pub fn activate(raw_hwnd: RawHwnd) -> Result<(), PlatformError> {
    let h = hwnd(raw_hwnd);
    // SAFETY: plain window calls; ShowWindowAsync never blocks on a hung app.
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        if SetForegroundWindow(h).as_bool() {
            Ok(())
        } else {
            Err(PlatformError::win32(
                "SetForegroundWindow",
                "the window could not be brought to the front",
            ))
        }
    }
}

pub fn minimize(raw_hwnd: RawHwnd) -> Result<(), PlatformError> {
    // SAFETY: asynchronous, never blocks on a hung app.
    let _ = unsafe { ShowWindowAsync(hwnd(raw_hwnd), SW_MINIMIZE) };
    Ok(())
}

/// Asks the window to close, exactly like "Close window" on the Windows
/// taskbar (the app may still ask to save).
pub fn close(raw_hwnd: RawHwnd) -> Result<(), PlatformError> {
    // SAFETY: posting a standard system command; asynchronous.
    unsafe {
        PostMessageW(
            Some(hwnd(raw_hwnd)),
            WM_SYSCOMMAND,
            WPARAM(SC_CLOSE as usize),
            LPARAM(0),
        )
    }
    .map_err(|e| PlatformError::win32("PostMessageW", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_ids_round_trip_with_sign_extension() {
        for value in [0x0001_0A2Bisize, 0x7FFF_FFFF, -2, -0x0123_4567] {
            let id = window_id(RawHwnd(value));
            assert_eq!(from_window_id(id), RawHwnd(value));
        }
    }

    #[test]
    fn foreground_is_a_window_or_none() {
        if let Some(fg) = foreground() {
            assert!(exists(fg));
        }
    }

    #[test]
    fn enumeration_finds_windows_and_filter_is_stable() {
        let all = enumerate();
        assert!(!all.is_empty(), "a desktop session has top-level windows");
        // The filter must never panic on any handle, including stale ones.
        for h in &all {
            let _ = is_taskbar_window(*h);
        }
        assert!(!is_taskbar_window(RawHwnd(0)));
    }
}
