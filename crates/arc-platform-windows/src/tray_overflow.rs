//! Opens the hidden tray icons (the "Show hidden icons" chevron on the
//! Windows taskbar) through UI Automation, the accessibility path screen
//! readers use. Win+B only moves keyboard focus to the chevron; invoking it
//! opens the flyout. Needs COM on the calling thread (the ARC shell worker).

use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationInvokePattern, TreeScope_Descendants,
    UIA_ClassNamePropertyId, UIA_InvokePatternId,
};
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
use windows::core::{PCWSTR, w};

use crate::PlatformError;

/// UIA class of the plain buttons in the Windows 11 notification area: the
/// chevron and the input-language indicator.
const BUTTON_CLASS: &str = "SystemTray.NormalButton";

/// Start of the chevron's accessible name in the languages ARC ships for
/// (lowercase). While the flyout is open Windows appends the state
/// («Показать скрытые значки Скрыть»). Other languages fall back to Win+B.
const CHEVRON_NAMES: &[&str] = &[
    "show hidden icons",
    "показать скрытые значки",
    "показати приховані піктограми",
];

/// Whether an accessible name belongs to the chevron.
pub fn is_chevron_name(name: &str) -> bool {
    let name = name.trim().to_lowercase();
    CHEVRON_NAMES.iter().any(|known| name.starts_with(known))
}

/// Invokes the chevron. `Ok(false)` when the taskbar has none (all icons are
/// shown, or an unknown language); the caller then falls back to Win+B.
pub fn open_hidden_icons() -> Result<bool, PlatformError> {
    // SAFETY: FindWindowW only reads; a missing window is an error value.
    let Ok(tray) = (unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }) else {
        return Ok(false);
    };
    // SAFETY: COM is initialized on this thread (module contract). Every
    // interface is reference-counted by the bindings and released on drop.
    unsafe {
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| PlatformError::win32("CoCreateInstance(CUIAutomation)", e))?;
        let root = automation
            .ElementFromHandle(tray)
            .map_err(|e| PlatformError::win32("ElementFromHandle", e))?;
        let condition = automation
            .CreatePropertyCondition(UIA_ClassNamePropertyId, &VARIANT::from(BUTTON_CLASS))
            .map_err(|e| PlatformError::win32("CreatePropertyCondition", e))?;
        let buttons = root
            .FindAll(TreeScope_Descendants, &condition)
            .map_err(|e| PlatformError::win32("FindAll", e))?;
        for i in 0..buttons.Length().unwrap_or(0) {
            let Ok(button) = buttons.GetElement(i) else {
                continue;
            };
            let name = button
                .CurrentName()
                .ok()
                .and_then(|n| String::try_from(n).ok())
                .unwrap_or_default();
            if !is_chevron_name(&name) {
                continue;
            }
            let invoke: IUIAutomationInvokePattern = button
                .GetCurrentPatternAs(UIA_InvokePatternId)
                .map_err(|e| PlatformError::win32("GetCurrentPattern(Invoke)", e))?;
            invoke
                .Invoke()
                .map_err(|e| PlatformError::win32("Invoke", e))?;
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_the_chevron_only() {
        assert!(is_chevron_name("Показать скрытые значки"));
        assert!(is_chevron_name(" Show hidden icons "));
        assert!(is_chevron_name("Показать скрытые значки Скрыть"));
        assert!(is_chevron_name("Show hidden icons\r\nHide"));
        assert!(!is_chevron_name(
            "Индикатор ввода в области уведомлений Русский"
        ));
        assert!(!is_chevron_name(""));
    }
}
