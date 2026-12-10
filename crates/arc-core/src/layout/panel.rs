//! Placement of ARC Panels (Expanded widget views) above the Dock
//! (ARCHITECTURE §9, ADR-0013).
//!
//! Rules, in order:
//! 1. A panel sits above the Dock, `gap` away from its top edge, centred on
//!    the widget that opened it.
//! 2. It never leaves the work area (`margin` kept from its edges). A panel
//!    taller than the room above the Dock is shortened; its content scrolls.
//! 3. It does not cover other open panels. Candidate positions are the
//!    preferred one and the places right or left of each panel it would
//!    overlap; the candidate closest to the preferred position wins, the
//!    right one on a tie. If none is free, the panel stays at the preferred
//!    position and covers the others (the newest panel is on top).
//!
//! Same inputs, same result: no state, no randomness.

use super::geometry::RectPx;

/// Inputs in physical pixels of one monitor.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelPlacement {
    /// Monitor work area (minus app bars).
    pub work: RectPx,
    /// Top edge of the Dock surface.
    pub dock_top: i32,
    /// Horizontal centre of the widget that opened the panel.
    pub anchor_x: i32,
    /// The panel's natural size.
    pub width: i32,
    pub height: i32,
    /// Space between the panel and the Dock or another panel.
    pub gap: i32,
    /// Space kept from the work-area edges.
    pub margin: i32,
}

/// Where the panel goes. `height` may be smaller than requested.
pub fn place_panel(request: &PanelPlacement, others: &[RectPx]) -> RectPx {
    let r = request;
    let left_limit = r.work.x + r.margin;
    let right_limit = r.work.right() - r.margin;
    let width = r.width.min(right_limit - left_limit).max(1);

    // Above the Dock; never above the work area.
    let bottom = r.dock_top.min(r.work.bottom()) - r.gap;
    let top_limit = r.work.y + r.margin;
    let height = r.height.min(bottom - top_limit).max(1);
    let y = bottom - height;

    let clamp_x = |x: i32| x.clamp(left_limit, (right_limit - width).max(left_limit));
    let preferred = clamp_x(r.anchor_x - width / 2);
    let at = |x: i32| RectPx::new(x, y, width, height);
    let free = |rect: &RectPx| !others.iter().any(|o| overlaps(rect, o, r.gap));

    if free(&at(preferred)) {
        return at(preferred);
    }
    let mut candidates: Vec<i32> = others
        .iter()
        .flat_map(|o| [o.right() + r.gap, o.x - r.gap - width])
        .filter(|&x| x >= left_limit && x + width <= right_limit)
        .collect();
    // Closest to the preferred place; on a tie the one to the right.
    candidates.sort_by_key(|&x| ((x - preferred).abs(), x < preferred));
    candidates
        .into_iter()
        .map(at)
        .find(free)
        .unwrap_or_else(|| at(preferred))
}

/// Overlap, counting `gap` as part of the other rectangle.
fn overlaps(a: &RectPx, b: &RectPx, gap: i32) -> bool {
    a.x < b.right() + gap
        && b.x - gap < a.right()
        && a.y < b.bottom() + gap
        && b.y - gap < a.bottom()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(anchor_x: i32, width: i32, height: i32) -> PanelPlacement {
        PanelPlacement {
            work: RectPx::new(0, 0, 1920, 1040),
            dock_top: 970,
            anchor_x,
            width,
            height,
            gap: 8,
            margin: 8,
        }
    }

    #[test]
    fn centres_above_the_anchor() {
        let p = place_panel(&request(960, 320, 200), &[]);
        assert_eq!(p, RectPx::new(800, 762, 320, 200));
    }

    #[test]
    fn stays_inside_the_work_area() {
        let left = place_panel(&request(20, 320, 200), &[]);
        assert_eq!(left.x, 8);
        let right = place_panel(&request(1910, 320, 200), &[]);
        assert_eq!(right.right(), 1912);
        let tall = place_panel(&request(960, 320, 5000), &[]);
        assert_eq!(tall.y, 8);
        assert_eq!(tall.bottom(), 962);
        let wide = place_panel(&request(960, 5000, 200), &[]);
        assert_eq!((wide.x, wide.right()), (8, 1912));
    }

    #[test]
    fn respects_work_area_offsets_on_other_monitors() {
        let mut r = request(-960, 320, 200);
        r.work = RectPx::new(-1920, 100, 1920, 1040);
        r.dock_top = 1070;
        let p = place_panel(&r, &[]);
        assert!(r.work.contains_rect(&p));
        assert_eq!(p.bottom(), 1062);
    }

    #[test]
    fn moves_beside_an_open_panel_closest_side_first() {
        let pinned = RectPx::new(800, 762, 320, 200);
        // Anchor slightly right of the pinned panel's centre: right side wins.
        let p = place_panel(&request(1000, 300, 200), &[pinned]);
        assert_eq!(p.x, 1128);
        // Anchor left of centre: left side is closer.
        let p = place_panel(&request(900, 300, 200), &[pinned]);
        assert_eq!(p.right(), 792);
    }

    #[test]
    fn tie_goes_right_and_result_is_deterministic() {
        let pinned = RectPx::new(810, 762, 300, 200);
        let a = place_panel(&request(960, 300, 200), &[pinned]);
        let b = place_panel(&request(960, 300, 200), &[pinned]);
        assert_eq!(a, b);
        assert_eq!(a.x, 1118);
    }

    #[test]
    fn falls_back_to_the_preferred_place_when_full() {
        let others = [
            RectPx::new(8, 762, 950, 200),
            RectPx::new(962, 762, 950, 200),
        ];
        let p = place_panel(&request(960, 320, 200), &others);
        assert_eq!(p.x, 800);
    }
}
