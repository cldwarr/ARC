/**
 * Pure geometry for the Dock window (CSS pixels). The window is the Dock body
 * plus transparent room for tooltips and menus; ARC Core makes only the Dock
 * and visible overlays hit-testable (ADR-0008).
 */
import type { DockLayout } from "@contracts/DockLayout";
import type { DockOverlay } from "@contracts/DockOverlay";
import type { RectDip } from "@contracts/RectDip";

export interface DockMetrics {
  /** Minimum transparent room above the Dock (tooltips). */
  headroom: number;
  /** Transparent room left and right of the Dock for overlays near the ends. */
  overhang: number;
  dockRadius: number;
  /**
   * The window width grows and shrinks in steps of this many pixels, so most
   * changes of the Dock width only change the window region. Resizing the
   * window shows one stale WebView frame; changing the region does not.
   * 1 = exact fit.
   */
  widthStep?: number;
}

export interface Size {
  width: number;
  height: number;
}

/** Room kept between the topmost overlay and the window edge. */
const OVERLAY_INSET = 4;

/**
 * Layout for the Dock body and visible overlays, all measured in the current
 * viewport. The window grows upwards when an overlay (a menu) needs more
 * room than the headroom; overlays are translated into the new window's
 * coordinates, where the Dock sits at (overhang, headroom').
 */
export function computeLayout(
  dock: RectDip,
  metrics: DockMetrics,
  overlays: readonly DockOverlay[],
): DockLayout {
  const fit = Math.ceil(dock.width);
  const height = Math.ceil(dock.height);
  const rising = overlays.reduce((max, o) => Math.max(max, dock.y - o.rect.y), 0);
  const headroom = Math.max(metrics.headroom, Math.ceil(rising) + OVERLAY_INSET);
  const step = Math.max(1, Math.round(metrics.widthStep ?? 1));
  const windowWidth = Math.ceil((fit + 2 * metrics.overhang) / step) * step;
  // Where CSS centres the Dock in a window of that width, widened to whole
  // pixels so the region never cuts the hairline.
  const centredX = (windowWidth - dock.width) / 2;
  const dockX = Math.floor(centredX);
  const width = Math.ceil(centredX + dock.width) - dockX;
  const dx = centredX - dock.x;
  const dy = headroom - dock.y;
  return {
    windowWidth,
    windowHeight: height + headroom,
    dock: { x: dockX, y: headroom, width, height },
    dockRadius: metrics.dockRadius,
    overlays: overlays.map((o) => ({
      rect: roundRect({ x: o.rect.x + dx, y: o.rect.y + dy, width: o.rect.width, height: o.rect.height }),
      radius: o.radius,
    })),
  };
}

/**
 * Left edge of a popup of `size` centred above `anchor`, kept inside
 * `viewportWidth` with a small inset.
 */
export function placeAbove(anchor: RectDip, size: Size, viewportWidth: number, inset = OVERLAY_INSET): number {
  const centred = anchor.x + anchor.width / 2 - size.width / 2;
  const maxX = Math.max(inset, viewportWidth - size.width - inset);
  return Math.min(Math.max(centred, inset), maxX);
}

/**
 * Places a tooltip centred above `anchor`, kept inside the window with a
 * small inset so it never touches the window edge.
 */
export function placeTooltip(
  anchor: RectDip,
  tooltip: Size,
  window: Size,
  dockTop: number,
  gap: number,
  inset = OVERLAY_INSET,
): RectDip {
  const x = placeAbove(anchor, tooltip, window.width, inset);
  const y = Math.max(0, dockTop - gap - tooltip.height);
  return { x, y, width: tooltip.width, height: tooltip.height };
}

function roundRect(r: RectDip): RectDip {
  const x = Math.floor(r.x);
  const y = Math.floor(r.y);
  return { x, y, width: Math.ceil(r.x + r.width) - x, height: Math.ceil(r.y + r.height) - y };
}

export function sameLayout(a: DockLayout | null, b: DockLayout): boolean {
  return a !== null && JSON.stringify(a) === JSON.stringify(b);
}
