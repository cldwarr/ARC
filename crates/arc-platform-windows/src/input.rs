//! Synthesized input: Windows shortcuts sent exactly as if the user pressed
//! them. This is the documented `SendInput` path; ARC does not reach into
//! Explorer to open its surfaces.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    VIRTUAL_KEY, VK_LWIN,
};

use crate::PlatformError;

/// Windows surfaces that have a documented Win+key shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowsSurface {
    /// Start menu: Win.
    Start,
    /// Quick settings (network, volume, battery): Win+A.
    QuickSettings,
    /// Notification center and calendar: Win+N.
    Notifications,
    /// Focus on the notification area (tray): Win+B.
    NotificationArea,
}

/// Opens a Windows surface with its keyboard shortcut. ARC Launcher will
/// replace the Start menu path in a later phase.
pub fn open(surface: WindowsSurface) -> Result<(), PlatformError> {
    let letter = |c: u8| Some(VIRTUAL_KEY(u16::from(c)));
    let second = match surface {
        WindowsSurface::Start => None,
        WindowsSurface::QuickSettings => letter(b'A'),
        WindowsSurface::Notifications => letter(b'N'),
        WindowsSurface::NotificationArea => letter(b'B'),
    };
    let key = |vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let mut inputs = vec![key(VK_LWIN, KEYBD_EVENT_FLAGS(0))];
    if let Some(vk) = second {
        inputs.push(key(vk, KEYBD_EVENT_FLAGS(0)));
        inputs.push(key(vk, KEYEVENTF_KEYUP));
    }
    inputs.push(key(VK_LWIN, KEYEVENTF_KEYUP));
    // SAFETY: `inputs` is a valid array of INPUT structures and the size
    // argument matches INPUT.
    let sent = unsafe {
        SendInput(
            &inputs,
            i32::try_from(std::mem::size_of::<INPUT>()).unwrap_or(0),
        )
    };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        // Typically blocked by UIPI when a higher-integrity window is in front.
        Err(PlatformError::win32(
            "SendInput",
            windows::core::Error::from_thread(),
        ))
    }
}

/// Opens the Windows Start menu (a Win key press).
pub fn open_start_menu() -> Result<(), PlatformError> {
    open(WindowsSurface::Start)
}
