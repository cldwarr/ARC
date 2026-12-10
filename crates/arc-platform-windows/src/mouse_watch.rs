//! Mouse presses anywhere on screen, while ARC needs them: an open ARC Panel
//! closes on a click outside it even when no window changes focus (a click
//! in the app that already had the focus, or on the desktop).
//!
//! A low-level mouse hook (`WH_MOUSE_LL`) on its own thread. It only reads
//! where a button went down and never swallows the input; the callback must
//! return at once (Windows drops slow hooks), so it only hands the point on.

use std::cell::RefCell;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GA_ROOT, GetAncestor, GetMessageW, MSG, MSLLHOOKSTRUCT,
    PostThreadMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_MOUSE_LL,
    WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN, WM_XBUTTONDOWN, WindowFromPoint,
};

use crate::RawHwnd;

type OnPress = Box<dyn Fn(i32, i32)>;

thread_local! {
    static ON_PRESS: RefCell<Option<OnPress>> = const { RefCell::new(None) };
}

/// The top-level window under a screen point (physical pixels), honouring
/// window regions: a click in a transparent, cut-away part of a window
/// reports the window below.
pub fn root_window_at(x: i32, y: i32) -> Option<RawHwnd> {
    // SAFETY: plain window queries.
    unsafe {
        let hit = WindowFromPoint(POINT { x, y });
        if hit.0.is_null() {
            return None;
        }
        let root = GetAncestor(hit, GA_ROOT);
        let h = if root.0.is_null() { hit } else { root };
        Some(RawHwnd(h.0 as isize))
    }
}

/// Watches presses until dropped.
#[derive(Debug)]
pub struct MouseWatch {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl MouseWatch {
    /// `on_press(x, y)` runs on the hook thread for every button press;
    /// keep it short (post the point elsewhere).
    pub fn start(on_press: impl Fn(i32, i32) + Send + 'static) -> std::io::Result<Self> {
        let (tx, rx) = std::sync::mpsc::channel::<Option<u32>>();
        let thread = std::thread::Builder::new()
            .name("arc-mouse-watch".into())
            .spawn(move || run(Box::new(on_press), &tx))?;
        match rx.recv().ok().flatten() {
            Some(thread_id) => Ok(Self {
                thread_id,
                thread: Some(thread),
            }),
            None => {
                let _ = thread.join();
                Err(std::io::Error::other("the mouse hook was not installed"))
            }
        }
    }
}

impl Drop for MouseWatch {
    fn drop(&mut self) {
        // SAFETY: posts to the watch thread's own queue.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(on_press: OnPress, ready: &std::sync::mpsc::Sender<Option<u32>>) {
    ON_PRESS.with(|cell| *cell.borrow_mut() = Some(on_press));
    // SAFETY: the hook is installed and removed on this thread, which pumps
    // messages (low-level hooks are called through the queue).
    unsafe {
        let module = GetModuleHandleW(None).ok();
        let Ok(hook) = SetWindowsHookExW(WH_MOUSE_LL, Some(hook_proc), module.map(Into::into), 0)
        else {
            let _ = ready.send(None);
            return;
        };
        let _ = ready.send(Some(GetCurrentThreadId()));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = UnhookWindowsHookEx(hook);
    }
    ON_PRESS.with(|cell| cell.borrow_mut().take());
}

extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let press = matches!(
        wparam.0 as u32,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
    );
    if code >= 0 && press {
        // SAFETY: for WH_MOUSE_LL, lparam points to an MSLLHOOKSTRUCT.
        let pt = unsafe { (*(lparam.0 as *const MSLLHOOKSTRUCT)).pt };
        ON_PRESS.with(|cell| {
            if let Ok(cb) = cell.try_borrow() {
                if let Some(cb) = cb.as_ref() {
                    cb(pt.x, pt.y);
                }
            }
        });
    }
    // SAFETY: passes the event on unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
