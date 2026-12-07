//! The `arc-shell-events` thread (ADR-0006).
//!
//! WinEvent hooks (`WINEVENT_OUTOFCONTEXT`) and the shell hook window deliver
//! their notifications through the message loop of the thread that
//! registered them. This module owns that thread: it registers the hooks,
//! blocks in `GetMessageW` (no CPU while idle), and hands every relevant
//! event to a sink without doing any work itself. Window details are read by
//! the consumer, never inside a hook callback.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    HPOWERNOTIFY, RegisterPowerSettingNotification, UnregisterPowerSettingNotification,
};
use windows::Win32::System::SystemServices::{
    GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CHILDID_SELF, CreateWindowExW, DefWindowProcW, DeregisterShellHookWindow, DestroyWindow,
    DispatchMessageW, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE,
    EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GetMessageW, HSHELL_WINDOWACTIVATED,
    HSHELL_WINDOWCREATED, HSHELL_WINDOWDESTROYED, MSG, OBJID_WINDOW, PostThreadMessageW,
    RegisterClassW, RegisterShellHookWindow, RegisterWindowMessageW, TranslateMessage,
    WINDOW_EX_STYLE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_QUIT, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_WINDOW_HANDLE, PBT_APMPOWERSTATUSCHANGE, PBT_POWERSETTINGCHANGE, WM_ENDSESSION,
    WM_HOTKEY, WM_POWERBROADCAST,
};
use windows::core::w;

use crate::RawHwnd;

/// A raw notification about a top-level window. Carries only the handle; the
/// consumer decides what it means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellEvent {
    /// The window may have appeared, changed or need re-evaluation.
    Changed(RawHwnd),
    /// The window was destroyed.
    Destroyed(RawHwnd),
    /// The foreground window changed.
    Foreground(RawHwnd),
    /// The window asked for attention (`FlashWindowEx`).
    Flash(RawHwnd),
    /// Explorer (re)created the taskbar (`TaskbarCreated`), e.g. after a restart.
    TaskbarCreated,
    /// The user pressed the ARC Guard recovery hotkey ([`RECOVERY_HOTKEY`]).
    RecoveryHotkey,
    /// The session is ending (log off, restart, shut down). Delivered from
    /// `WM_ENDSESSION`; the process may be terminated right after the sink
    /// returns, so the sink must finish its work synchronously.
    EndSession,
    /// AC/battery state or the battery charge changed.
    PowerChanged,
}

/// The ARC Guard recovery hotkey, as shown to the user.
pub const RECOVERY_HOTKEY: &str = "Ctrl+Alt+Shift+T";
const RECOVERY_HOTKEY_ID: i32 = 0x4152; // "AR"
const VK_T: u32 = 0x54;

static HOTKEY_REGISTERED: AtomicBool = AtomicBool::new(false);
static TASKBAR_CREATED_MESSAGE: AtomicU32 = AtomicU32::new(0);

/// Whether [`RECOVERY_HOTKEY`] is registered (another app may own it).
pub fn recovery_hotkey_registered() -> bool {
    HOTKEY_REGISTERED.load(Ordering::Relaxed)
}

/// Receives events on the hook thread. Must return quickly; returning
/// `false` means the event was dropped (the consumer then resynchronizes).
pub type EventSink = Box<dyn Fn(ShellEvent) -> bool + Send + 'static>;

thread_local! {
    static SINK: RefCell<Option<EventSink>> = const { RefCell::new(None) };
}

static SHELLHOOK_MESSAGE: AtomicU32 = AtomicU32::new(0);

// winuser.h values not exported by the `windows` crate (`HSHELL_HIGHBIT | n`).
const HSHELL_RUDEAPPACTIVATED: u32 = 0x8004;
const HSHELL_FLASH: u32 = 0x8006;

fn deliver(event: ShellEvent) {
    SINK.with(|sink| {
        if let Some(sink) = sink.borrow().as_ref() {
            let _ = sink(event);
        }
    });
}

unsafe extern "system" fn win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    // Only whole windows; NAMECHANGE also fires for every caret and control.
    if hwnd.is_invalid() || id_object != OBJID_WINDOW.0 || id_child != CHILDID_SELF as i32 {
        return;
    }
    let raw = RawHwnd(hwnd.0 as isize);
    deliver(match event {
        EVENT_SYSTEM_FOREGROUND => ShellEvent::Foreground(raw),
        EVENT_OBJECT_DESTROY => ShellEvent::Destroyed(raw),
        _ => ShellEvent::Changed(raw),
    });
}

unsafe extern "system" fn shell_hook_proc(
    h: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let hook_msg = SHELLHOOK_MESSAGE.load(Ordering::Relaxed);
    if hook_msg != 0 && msg == hook_msg {
        let target = RawHwnd(lparam.0);
        match wparam.0 as u32 {
            HSHELL_FLASH => deliver(ShellEvent::Flash(target)),
            HSHELL_WINDOWCREATED => deliver(ShellEvent::Changed(target)),
            HSHELL_WINDOWDESTROYED => deliver(ShellEvent::Destroyed(target)),
            HSHELL_WINDOWACTIVATED | HSHELL_RUDEAPPACTIVATED => {
                deliver(ShellEvent::Foreground(target));
            }
            _ => {}
        }
        return LRESULT(0);
    }
    let created_msg = TASKBAR_CREATED_MESSAGE.load(Ordering::Relaxed);
    if created_msg != 0 && msg == created_msg {
        deliver(ShellEvent::TaskbarCreated);
        return LRESULT(0);
    }
    match msg {
        WM_HOTKEY if wparam.0 == RECOVERY_HOTKEY_ID as usize => {
            deliver(ShellEvent::RecoveryHotkey);
            return LRESULT(0);
        }
        // wParam is TRUE when the session really ends.
        WM_ENDSESSION if wparam.0 != 0 => {
            deliver(ShellEvent::EndSession);
            return LRESULT(0);
        }
        WM_POWERBROADCAST
            if matches!(
                wparam.0 as u32,
                PBT_APMPOWERSTATUSCHANGE | PBT_POWERSETTINGCHANGE
            ) =>
        {
            deliver(ShellEvent::PowerChanged);
            return LRESULT(1);
        }
        _ => {}
    }
    // SAFETY: default handling for every other message.
    unsafe { DefWindowProcW(h, msg, wparam, lparam) }
}

/// Events ARC listens to. Each is hooked separately so the system never
/// calls back for high-frequency events ARC ignores (location changes).
const WIN_EVENTS: [u32; 9] = [
    EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZESTART,
    EVENT_SYSTEM_MINIMIZEEND,
    EVENT_OBJECT_SHOW,
    EVENT_OBJECT_HIDE,
    EVENT_OBJECT_DESTROY,
    EVENT_OBJECT_NAMECHANGE,
    EVENT_OBJECT_CLOAKED,
    EVENT_OBJECT_UNCLOAKED,
];

/// The running hook thread. Dropping it unhooks everything and joins.
#[derive(Debug)]
pub struct ShellEvents {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl ShellEvents {
    pub fn start(sink: EventSink) -> std::io::Result<Self> {
        let (ready_tx, ready_rx) = mpsc::channel::<u32>();
        let thread = std::thread::Builder::new()
            .name("arc-shell-events".into())
            .spawn(move || run(sink, ready_tx))?;
        let thread_id = ready_rx
            .recv()
            .map_err(|_| std::io::Error::other("arc-shell-events failed to start"))?;
        Ok(Self {
            thread_id,
            thread: Some(thread),
        })
    }
}

impl Drop for ShellEvents {
    fn drop(&mut self) {
        // SAFETY: posting WM_QUIT to our own thread's queue ends its loop.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(sink: EventSink, ready: mpsc::Sender<u32>) {
    SINK.with(|slot| *slot.borrow_mut() = Some(sink));

    // SAFETY: hooks are registered and later removed on this thread; the
    // callback is a plain function valid for the program's lifetime.
    let hooks: Vec<HWINEVENTHOOK> = WIN_EVENTS
        .iter()
        .filter_map(|&event| {
            let hook = unsafe {
                SetWinEventHook(
                    event,
                    event,
                    None,
                    Some(win_event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            };
            if hook.is_invalid() {
                tracing::warn!(event, "SetWinEventHook failed");
                None
            } else {
                Some(hook)
            }
        })
        .collect();

    let shell_window = create_shell_hook_window();

    // SAFETY: no arguments.
    let thread_id = unsafe { GetCurrentThreadId() };
    let _ = ready.send(thread_id);
    tracing::info!(
        hooks = hooks.len(),
        shell_hook = shell_window.is_some(),
        "arc-shell-events started"
    );

    let mut msg = MSG::default();
    // SAFETY: standard message loop; `msg` is a valid out pointer. GetMessageW
    // returns 0 on WM_QUIT and -1 on error, both end the loop.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // SAFETY: undo every registration made above, on the same thread.
    unsafe {
        for hook in hooks {
            let _ = UnhookWinEvent(hook);
        }
    }
    if let Some(window) = shell_window {
        window.destroy();
    }
    SINK.with(|slot| slot.borrow_mut().take());
    tracing::info!("arc-shell-events stopped");
}

/// A hidden window registered for shell hook messages (window created,
/// destroyed, activated, flashing). Never shown.
fn create_shell_hook_window() -> Option<HookWindow> {
    // SAFETY: class registration and window creation with static strings; the
    // window procedure is a plain function valid for the program's lifetime.
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class_name = w!("ARC.ShellHook");
        let class = WNDCLASSW {
            lpfnWndProc: Some(shell_hook_proc),
            hInstance: instance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        // Registering twice (a restarted thread) fails harmlessly.
        let _ = RegisterClassW(&class);
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0),
            class_name,
            w!("ARC shell hook"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .ok()?;
        let message = RegisterWindowMessageW(w!("SHELLHOOK"));
        SHELLHOOK_MESSAGE.store(message, Ordering::Relaxed);
        if !RegisterShellHookWindow(window).as_bool() {
            tracing::warn!("RegisterShellHookWindow failed; flashing windows will not be shown");
        }
        TASKBAR_CREATED_MESSAGE.store(
            crate::native_taskbar::taskbar_created_message(),
            Ordering::Relaxed,
        );

        let hotkey = RegisterHotKey(
            Some(window),
            RECOVERY_HOTKEY_ID,
            MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
            VK_T,
        );
        HOTKEY_REGISTERED.store(hotkey.is_ok(), Ordering::Relaxed);
        if let Err(err) = hotkey {
            tracing::warn!(error = %err, hotkey = RECOVERY_HOTKEY, "recovery hotkey is not available");
        }

        // AC/battery switches are broadcast to top-level windows; the charge
        // level needs an explicit subscription.
        let power = [GUID_BATTERY_PERCENTAGE_REMAINING, GUID_ACDC_POWER_SOURCE]
            .iter()
            .filter_map(|guid| {
                RegisterPowerSettingNotification(
                    HANDLE(window.0),
                    guid,
                    DEVICE_NOTIFY_WINDOW_HANDLE,
                )
                .ok()
            })
            .collect();
        Some(HookWindow { window, power })
    }
}

/// The hidden window and the registrations made on it.
struct HookWindow {
    window: HWND,
    power: Vec<HPOWERNOTIFY>,
}

impl HookWindow {
    /// Undoes every registration; called on the thread that made them.
    fn destroy(self) {
        // SAFETY: all handles were created on this thread for this window.
        unsafe {
            if HOTKEY_REGISTERED.swap(false, Ordering::Relaxed) {
                let _ = UnregisterHotKey(Some(self.window), RECOVERY_HOTKEY_ID);
            }
            for handle in self.power {
                let _ = UnregisterPowerSettingNotification(handle);
            }
            let _ = DeregisterShellHookWindow(self.window);
            let _ = DestroyWindow(self.window);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[test]
    fn starts_and_stops_cleanly() {
        let seen = Arc::new(Mutex::new(0usize));
        let counter = Arc::clone(&seen);
        let events = ShellEvents::start(Box::new(move |_| {
            *counter.lock().expect("lock") += 1;
            true
        }))
        .expect("start");
        drop(events); // unhooks and joins; must not hang
    }

    #[test]
    fn can_restart_after_stop() {
        for _ in 0..2 {
            let events = ShellEvents::start(Box::new(|_| true)).expect("start");
            drop(events);
        }
    }
}
