//! Live window previews through DWM thumbnails (ARCHITECTURE §4). DWM draws
//! the source window's content into a rectangle of an ARC window, on top of
//! that window's own content, and keeps it live. ARC never reads the pixels.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DwmQueryThumbnailSourceSize,
    DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};
use windows::core::BOOL;

use crate::{PlatformError, PxRect, RawHwnd};

fn hwnd(raw: RawHwnd) -> HWND {
    HWND(raw.0 as *mut std::ffi::c_void)
}

/// A registered thumbnail; unregistered on drop.
#[derive(Debug)]
pub struct Thumbnail(isize);

// SAFETY: a DWM thumbnail id is a plain handle; the DWM thumbnail functions
// may be called from any thread of the process that registered it.
unsafe impl Send for Thumbnail {}

impl Thumbnail {
    /// Shows `source` inside `destination` (an ARC window). Hidden until the
    /// first [`Thumbnail::update`].
    pub fn register(destination: RawHwnd, source: RawHwnd) -> Result<Self, PlatformError> {
        // SAFETY: both handles are plain values; DWM validates them.
        let id = unsafe { DwmRegisterThumbnail(hwnd(destination), hwnd(source)) }
            .map_err(|e| PlatformError::win32("DwmRegisterThumbnail", e))?;
        Ok(Self(id))
    }

    /// The source window's size in physical pixels.
    pub fn source_size(&self) -> Option<(i32, i32)> {
        // SAFETY: `self.0` is a live thumbnail id.
        let size = unsafe { DwmQueryThumbnailSourceSize(self.0) }.ok()?;
        (size.cx > 0 && size.cy > 0).then_some((size.cx, size.cy))
    }

    /// Places the thumbnail at `rect` (destination client pixels) with
    /// `opacity` (0–255). DWM stretches the source to `rect`, so callers
    /// give it the source aspect ratio.
    pub fn update(&self, rect: PxRect, opacity: u8) -> Result<(), PlatformError> {
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION
                | DWM_TNP_OPACITY
                | DWM_TNP_VISIBLE
                | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            },
            rcSource: RECT::default(),
            opacity,
            fVisible: BOOL(1),
            fSourceClientAreaOnly: BOOL(0),
        };
        // SAFETY: `props` is a valid structure for the duration of the call.
        unsafe { DwmUpdateThumbnailProperties(self.0, &props) }
            .map_err(|e| PlatformError::win32("DwmUpdateThumbnailProperties", e))
    }
}

impl Drop for Thumbnail {
    fn drop(&mut self) {
        // SAFETY: the id was registered by this value and is released once.
        let _ = unsafe { DwmUnregisterThumbnail(self.0) };
    }
}
