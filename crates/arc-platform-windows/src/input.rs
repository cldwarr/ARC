//! Synthesized input.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    VK_LWIN,
};

use crate::PlatformError;

/// Opens the Windows Start menu by sending a Win key press, exactly as if the
/// user pressed it. This is the documented `SendInput` path; ARC does not
/// reach into Explorer. ARC Launcher will replace this in a later phase.
pub fn open_start_menu() -> Result<(), PlatformError> {
    let key = |flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_LWIN,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)];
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
