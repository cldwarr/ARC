/// A rectangle in physical pixels, in virtual-screen coordinates (may be
/// negative on monitors left of or above the primary one).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RectPx {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl RectPx {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn right(&self) -> i32 {
        self.x + self.width
    }

    pub const fn bottom(&self) -> i32 {
        self.y + self.height
    }

    pub const fn contains_rect(&self, other: &Self) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }
}

/// One monitor as reported by the platform layer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorGeometry {
    /// Full monitor area.
    pub bounds: RectPx,
    /// Monitor area minus app bars, including the Windows taskbar.
    pub work: RectPx,
    /// DPI scale: 1.0 at 96 DPI, 1.5 at 144 DPI.
    pub scale: f64,
}

/// Device-independent pixels to physical pixels.
pub(crate) fn to_px(dip: f64, scale: f64) -> i32 {
    let value = (dip * scale).round();
    // Inputs are validated to be finite and bounded, so this never saturates
    // in practice; clamping keeps the conversion total.
    value.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_are_computed() {
        let r = RectPx::new(-1920, 358, 1920, 1080);
        assert_eq!(r.right(), 0);
        assert_eq!(r.bottom(), 1438);
    }

    #[test]
    fn dip_to_px_rounds() {
        assert_eq!(to_px(10.0, 1.25), 13); // 12.5 rounds away from zero
        assert_eq!(to_px(44.0, 1.5), 66);
        assert_eq!(to_px(7.2, 1.0), 7);
    }
}
