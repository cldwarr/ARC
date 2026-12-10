//! Shell items: display names, icons and launching.
//!
//! All functions use COM and must run on a thread where COM is initialized as
//! a single-threaded apartment — in ARC that is the [`crate::worker::ShellWorker`].

use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    GetObjectW, HBITMAP, HGDIOBJ, ReleaseDC,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::{
    IShellItem, IShellItemImageFactory, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC,
    SHCreateItemFromParsingName, SHELLEXECUTEINFOW, SIGDN_NORMALDISPLAY, SIIGBF_ICONONLY,
    ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR};

use crate::PlatformError;

/// Something the shell can resolve, show an icon for, and open.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ShellTarget {
    /// A file-system path; environment variables are expanded.
    Path(String),
    /// An AppUserModelID, resolved through `shell:AppsFolder`.
    AppUserModelId(String),
}

impl ShellTarget {
    /// The shell parsing name for this target.
    pub fn parsing_name(&self) -> Result<String, PlatformError> {
        match self {
            Self::Path(path) => expand_environment(path),
            Self::AppUserModelId(id) => Ok(format!("shell:AppsFolder\\{id}")),
        }
    }

    fn item<T: windows::core::Interface>(&self) -> Result<T, PlatformError> {
        let name = HSTRING::from(self.parsing_name()?);
        // SAFETY: `name` is a valid null-terminated wide string for the call;
        // no bind context is passed.
        unsafe { SHCreateItemFromParsingName::<_, _, T>(&name, None) }
            .map_err(|e| PlatformError::win32("SHCreateItemFromParsingName", e))
    }
}

fn expand_environment(input: &str) -> Result<String, PlatformError> {
    let source = HSTRING::from(input);
    // SAFETY: first call with no buffer returns the required length in UTF-16
    // units (including the terminator); the second fills a buffer of that size.
    unsafe {
        let needed = ExpandEnvironmentStringsW(&source, None);
        if needed == 0 {
            return Err(PlatformError::win32(
                "ExpandEnvironmentStringsW",
                windows::core::Error::from_thread(),
            ));
        }
        let mut buffer = vec![0u16; needed as usize];
        let written = ExpandEnvironmentStringsW(&source, Some(&mut buffer));
        if written == 0 || written as usize > buffer.len() {
            return Err(PlatformError::win32(
                "ExpandEnvironmentStringsW",
                windows::core::Error::from_thread(),
            ));
        }
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Ok(String::from_utf16_lossy(&buffer[..len]))
    }
}

/// The name Windows shows for the target (localized), e.g. «Проводник».
/// Fails when the target does not exist — used as the availability check.
pub fn display_name(target: &ShellTarget) -> Result<String, PlatformError> {
    let item: IShellItem = target.item()?;
    // SAFETY: on success the shell allocates the string with the COM
    // allocator; it is copied and freed exactly once.
    unsafe {
        let raw = item
            .GetDisplayName(SIGDN_NORMALDISPLAY)
            .map_err(|e| PlatformError::win32("IShellItem::GetDisplayName", e))?;
        let name = raw.to_string();
        CoTaskMemFree(Some(raw.as_ptr().cast()));
        name.map_err(|e| PlatformError::win32("IShellItem::GetDisplayName", e))
    }
}

/// The target's icon as a PNG of `size`×`size` pixels with straight alpha.
pub fn icon_png(target: &ShellTarget, size: u32) -> Result<Vec<u8>, PlatformError> {
    let factory: IShellItemImageFactory = target.item()?;
    let side = i32::try_from(size).unwrap_or(256);
    // SAFETY: the returned HBITMAP is owned by us and deleted by `Bitmap`.
    let bitmap = unsafe { factory.GetImage(SIZE { cx: side, cy: side }, SIIGBF_ICONONLY) }
        .map(Bitmap)
        .map_err(|e| PlatformError::win32("IShellItemImageFactory::GetImage", e))?;
    let (width, height, rgba) = bitmap.to_rgba()?;
    encode_png(width, height, &rgba)
}

struct Bitmap(HBITMAP);

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: we own the bitmap handle and delete it exactly once.
        let _ = unsafe { DeleteObject(HGDIOBJ(self.0.0)) };
    }
}

impl Bitmap {
    /// Reads the 32-bit DIB as top-down RGBA with straight (not premultiplied) alpha.
    fn to_rgba(&self) -> Result<(u32, u32, Vec<u8>), PlatformError> {
        let mut info = BITMAP::default();
        // SAFETY: `info` is a BITMAP and the size passed matches it.
        let got = unsafe {
            GetObjectW(
                HGDIOBJ(self.0.0),
                i32::try_from(std::mem::size_of::<BITMAP>()).unwrap_or(0),
                Some((&raw mut info).cast()),
            )
        };
        if got == 0 || info.bmWidth <= 0 || info.bmHeight <= 0 {
            return Err(PlatformError::win32("GetObjectW", "invalid bitmap"));
        }
        let (w, h) = (info.bmWidth, info.bmHeight);

        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>()).unwrap_or(0),
                biWidth: w,
                biHeight: -h, // negative: top-down rows
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (w as usize) * (h as usize) * 4];
        // SAFETY: the screen DC is released below; `pixels` holds exactly
        // w*h 32-bit pixels as described by `header`.
        let lines = unsafe {
            let dc = GetDC(None);
            let lines = GetDIBits(
                dc,
                self.0,
                0,
                h as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut header,
                DIB_RGB_COLORS,
            );
            ReleaseDC(None, dc);
            lines
        };
        if lines != h {
            return Err(PlatformError::win32("GetDIBits", "could not read all rows"));
        }

        bgra_premultiplied_to_rgba(&mut pixels);
        Ok((w as u32, h as u32, pixels))
    }
}

/// Converts shell bitmaps (BGRA, premultiplied alpha) to RGBA with straight
/// alpha. Legacy icons without an alpha channel report alpha 0 everywhere;
/// those are treated as fully opaque.
fn bgra_premultiplied_to_rgba(pixels: &mut [u8]) {
    let has_alpha = pixels.chunks_exact(4).any(|p| p[3] != 0);
    for p in pixels.chunks_exact_mut(4) {
        p.swap(0, 2);
        if !has_alpha {
            p[3] = 255;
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

pub(crate) fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, PlatformError> {
    let mut out = Vec::with_capacity(rgba.len() / 2);
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| PlatformError::win32("png", e))?;
    writer
        .write_image_data(rgba)
        .map_err(|e| PlatformError::win32("png", e))?;
    writer
        .finish()
        .map_err(|e| PlatformError::win32("png", e))?;
    Ok(out)
}

/// Opens the target with its default verb, like a double-click in Explorer.
///
/// The launched app may take the foreground: ARC received the click that
/// caused the launch, and allows the transfer explicitly.
pub fn launch(target: &ShellTarget) -> Result<(), PlatformError> {
    let file = HSTRING::from(target.parsing_name()?);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(std::mem::size_of::<SHELLEXECUTEINFOW>()).unwrap_or(0),
        // NOASYNC: this thread may end its COM work right after the call.
        // FLAG_NO_UI: errors are reported to ARC's log, not as shell dialogs.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` and the string it points to outlive the call.
    unsafe {
        // Best effort: failing only means Windows may flash the app's taskbar
        // button instead of bringing it to the front.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        ShellExecuteExW(&mut info).map_err(|e| PlatformError::win32("ShellExecuteExW", e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_variables_are_expanded() {
        let expanded = ShellTarget::Path("%WINDIR%\\explorer.exe".into())
            .parsing_name()
            .expect("expand");
        assert!(!expanded.contains('%'));
        assert!(expanded.to_ascii_lowercase().ends_with("\\explorer.exe"));
    }

    #[test]
    fn aumid_maps_to_apps_folder() {
        let name = ShellTarget::AppUserModelId("Microsoft.Windows.Explorer".into())
            .parsing_name()
            .expect("parsing name");
        assert_eq!(name, "shell:AppsFolder\\Microsoft.Windows.Explorer");
    }

    #[test]
    fn premultiplied_pixels_are_unpremultiplied() {
        // B, G, R, A: 50 % alpha with premultiplied red 100 -> straight 200.
        let mut px = vec![0, 0, 100, 128, 10, 20, 30, 255];
        bgra_premultiplied_to_rgba(&mut px);
        assert_eq!(&px[..4], &[199, 0, 0, 128]);
        assert_eq!(&px[4..], &[30, 20, 10, 255]);
    }

    #[test]
    fn bitmaps_without_alpha_become_opaque() {
        let mut px = vec![1, 2, 3, 0, 4, 5, 6, 0];
        bgra_premultiplied_to_rgba(&mut px);
        assert_eq!(px, vec![3, 2, 1, 255, 6, 5, 4, 255]);
    }
}
