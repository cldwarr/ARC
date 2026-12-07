use arc_contracts::{DockAlignment, DockLayout, RectDip};

use super::geometry::{MonitorGeometry, RectPx, to_px};

/// A hit-testable shape inside the Dock window, in window-relative physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoundedRect {
    pub rect: RectPx,
    pub radius: i32,
}

/// Where the Dock window goes and which parts of it are visible/clickable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockPlacement {
    /// The native window, in screen coordinates.
    pub window: RectPx,
    /// The Dock body, in screen coordinates.
    pub dock: RectPx,
    /// Window region (window-relative): the Dock body first, then overlays.
    pub region: Vec<RoundedRect>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum LayoutError {
    #[error("{0} is not a finite, non-negative number")]
    NotFinite(&'static str),
    #[error("window size exceeds {max} DIP")]
    TooLarge { max: f64 },
    #[error("{0} lies outside the window")]
    OutsideWindow(&'static str),
    #[error("more than {max} overlays")]
    TooManyOverlays { max: usize },
}

/// Rejects geometry the frontend should never send. Called before
/// [`place_dock`]; layout requests come from a WebView and are not trusted.
pub fn validate_layout(layout: &DockLayout) -> Result<(), LayoutError> {
    let finite = |v: f64, name| {
        if v.is_finite() && v >= 0.0 {
            Ok(())
        } else {
            Err(LayoutError::NotFinite(name))
        }
    };
    finite(layout.window_width, "windowWidth")?;
    finite(layout.window_height, "windowHeight")?;
    finite(layout.dock_radius, "dockRadius")?;
    if layout.window_width > DockLayout::MAX_WINDOW_DIP
        || layout.window_height > DockLayout::MAX_WINDOW_DIP
    {
        return Err(LayoutError::TooLarge {
            max: DockLayout::MAX_WINDOW_DIP,
        });
    }
    if layout.overlays.len() > DockLayout::MAX_OVERLAYS {
        return Err(LayoutError::TooManyOverlays {
            max: DockLayout::MAX_OVERLAYS,
        });
    }

    let inside = |r: &RectDip, name| {
        for v in [r.x, r.y, r.width, r.height] {
            finite(v, name)?;
        }
        // Half a pixel of slack absorbs sub-pixel rounding in the browser.
        let fits = r.x + r.width <= layout.window_width + 0.5
            && r.y + r.height <= layout.window_height + 0.5;
        if fits {
            Ok(())
        } else {
            Err(LayoutError::OutsideWindow(name))
        }
    };
    inside(&layout.dock, "dock")?;
    for overlay in &layout.overlays {
        inside(&overlay.rect, "overlay")?;
        finite(overlay.radius, "overlay radius")?;
    }
    Ok(())
}

/// Places the Dock on `monitor`.
///
/// The Dock body (not the whole window) is aligned inside the monitor work
/// area and kept `edge_offset_dip` above its bottom edge. With Start/End
/// alignment the same offset is used as the side margin. A Dock wider than
/// the work area is pinned to the work area's left margin; avoiding that is
/// the frontend's overflow handling (ARCHITECTURE §9).
pub fn place_dock(
    monitor: &MonitorGeometry,
    layout: &DockLayout,
    alignment: DockAlignment,
    edge_offset_dip: u32,
) -> DockPlacement {
    let s = monitor.scale;
    let work = monitor.work;
    let margin = to_px(f64::from(edge_offset_dip), s);

    let dock_w = to_px(layout.dock.width, s);
    let dock_h = to_px(layout.dock.height, s);

    let centered = work.x + (work.width - dock_w) / 2;
    let preferred = match alignment {
        DockAlignment::Start => work.x + margin,
        DockAlignment::Center => centered,
        DockAlignment::End => work.right() - margin - dock_w,
    };
    let dock_x = preferred.max(work.x + margin.min((work.width - dock_w).max(0)));
    let dock_y = work.bottom() - margin - dock_h;

    let offset_x = to_px(layout.dock.x, s);
    let offset_y = to_px(layout.dock.y, s);
    let window = RectPx::new(
        dock_x - offset_x,
        dock_y - offset_y,
        to_px(layout.window_width, s),
        to_px(layout.window_height, s),
    );

    let mut region = vec![RoundedRect {
        rect: RectPx::new(offset_x, offset_y, dock_w, dock_h),
        radius: to_px(layout.dock_radius, s),
    }];
    region.extend(layout.overlays.iter().map(|o| RoundedRect {
        rect: RectPx::new(
            to_px(o.rect.x, s),
            to_px(o.rect.y, s),
            to_px(o.rect.width, s),
            to_px(o.rect.height, s),
        ),
        radius: to_px(o.radius, s),
    }));

    DockPlacement {
        window,
        dock: RectPx::new(dock_x, dock_y, dock_w, dock_h),
        region,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_contracts::DockOverlay;

    /// The developer's primary monitor: 3440×1440, taskbar 48 px.
    fn ultrawide() -> MonitorGeometry {
        MonitorGeometry {
            bounds: RectPx::new(0, 0, 3440, 1440),
            work: RectPx::new(0, 0, 3440, 1392),
            scale: 1.0,
        }
    }

    /// The developer's secondary monitor, left of the primary.
    fn left_monitor() -> MonitorGeometry {
        MonitorGeometry {
            bounds: RectPx::new(-1920, 358, 1920, 1080),
            work: RectPx::new(-1920, 358, 1920, 1032),
            scale: 1.0,
        }
    }

    fn layout(window_w: f64, window_h: f64, dock: RectDip) -> DockLayout {
        DockLayout {
            window_width: window_w,
            window_height: window_h,
            dock,
            dock_radius: 18.0,
            overlays: vec![],
        }
    }

    fn rect(x: f64, y: f64, width: f64, height: f64) -> RectDip {
        RectDip {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn centered_dock_sits_above_the_taskbar() {
        let l = layout(600.0, 104.0, rect(100.0, 44.0, 400.0, 60.0));
        let p = place_dock(&ultrawide(), &l, DockAlignment::Center, 8);
        assert_eq!(p.dock, RectPx::new(1520, 1324, 400, 60));
        assert_eq!(p.dock.bottom(), 1392 - 8);
        assert_eq!(p.window, RectPx::new(1420, 1280, 600, 104));
        assert_eq!(p.region[0].rect, RectPx::new(100, 44, 400, 60));
        assert_eq!(p.region[0].radius, 18);
    }

    #[test]
    fn start_and_end_alignment_use_the_edge_offset_as_margin() {
        let l = layout(400.0, 60.0, rect(0.0, 0.0, 400.0, 60.0));
        let start = place_dock(&ultrawide(), &l, DockAlignment::Start, 8);
        let end = place_dock(&ultrawide(), &l, DockAlignment::End, 8);
        assert_eq!(start.dock.x, 8);
        assert_eq!(end.dock.right(), 3440 - 8);
    }

    #[test]
    fn negative_coordinates_of_a_left_monitor_are_handled() {
        let l = layout(400.0, 60.0, rect(0.0, 0.0, 400.0, 60.0));
        let p = place_dock(&left_monitor(), &l, DockAlignment::Center, 8);
        assert_eq!(p.dock.x, -1920 + (1920 - 400) / 2);
        assert_eq!(p.dock.bottom(), 358 + 1032 - 8);
        assert!(left_monitor().work.contains_rect(&p.dock));
    }

    #[test]
    fn geometry_scales_with_dpi() {
        let monitor = MonitorGeometry {
            bounds: RectPx::new(0, 0, 2560, 1440),
            work: RectPx::new(0, 0, 2560, 1380),
            scale: 1.5,
        };
        let mut l = layout(500.0, 100.0, rect(50.0, 40.0, 400.0, 60.0));
        l.overlays.push(DockOverlay {
            rect: rect(10.0, 0.0, 120.0, 32.0),
            radius: 8.0,
        });
        let p = place_dock(&monitor, &l, DockAlignment::Center, 8);
        assert_eq!(p.dock.width, 600);
        assert_eq!(p.dock.height, 90);
        assert_eq!(p.dock.bottom(), 1380 - 12);
        assert_eq!(p.window.width, 750);
        assert_eq!(
            p.region[1],
            RoundedRect {
                rect: RectPx::new(15, 0, 180, 48),
                radius: 12
            }
        );
    }

    #[test]
    fn dock_wider_than_work_area_is_kept_inside_on_the_left() {
        let narrow = MonitorGeometry {
            bounds: RectPx::new(0, 0, 300, 600),
            work: RectPx::new(0, 0, 300, 560),
            scale: 1.0,
        };
        let l = layout(400.0, 60.0, rect(0.0, 0.0, 400.0, 60.0));
        let p = place_dock(&narrow, &l, DockAlignment::Center, 8);
        assert_eq!(p.dock.x, 0);
    }

    #[test]
    fn valid_layout_passes_validation() {
        let mut l = layout(600.0, 104.0, rect(100.0, 44.0, 400.0, 60.0));
        l.overlays.push(DockOverlay {
            rect: rect(0.0, 0.0, 100.0, 30.0),
            radius: 8.0,
        });
        assert_eq!(validate_layout(&l), Ok(()));
    }

    #[test]
    fn hostile_layouts_are_rejected() {
        let ok = layout(600.0, 104.0, rect(100.0, 44.0, 400.0, 60.0));

        let mut nan = ok.clone();
        nan.dock.width = f64::NAN;
        assert!(matches!(
            validate_layout(&nan),
            Err(LayoutError::NotFinite(_))
        ));

        let mut negative = ok.clone();
        negative.dock.x = -5.0;
        assert!(matches!(
            validate_layout(&negative),
            Err(LayoutError::NotFinite(_))
        ));

        let mut huge = ok.clone();
        huge.window_width = 1e9;
        assert!(matches!(
            validate_layout(&huge),
            Err(LayoutError::TooLarge { .. })
        ));

        let mut outside = ok.clone();
        outside.dock.width = 900.0;
        assert!(matches!(
            validate_layout(&outside),
            Err(LayoutError::OutsideWindow(_))
        ));

        let mut many = ok;
        many.overlays = vec![
            DockOverlay {
                rect: rect(0.0, 0.0, 1.0, 1.0),
                radius: 0.0
            };
            5
        ];
        assert!(matches!(
            validate_layout(&many),
            Err(LayoutError::TooManyOverlays { .. })
        ));
    }
}
