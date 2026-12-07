/**
 * Pure geometry for the Dock window (CSS pixels). The window is the Dock body
 * plus transparent room for tooltips; ARC Core makes only the Dock and visible
 * overlays hit-testable (ADR-0008).
 */
import type { DockLayout } from "@contracts/DockLayout";
import type { RectDip } from "@contracts/RectDip";

export interface DockMetrics {
  /** Transparent room above the Dock for tooltips. */
  headroom: number;
  /** Transparent room left and right of the Dock for tooltips near the ends. */
  overhang: number;
  dockRadius: number;
  tooltipRadius: number;
}

export interface Size {
  width: number;
  height: number;
}

/** Layout for a Dock body of `dock` size, with an optional visible tooltip. */
export function computeLayout(dock: Size, metrics: DockMetrics, tooltip: RectDip | null): DockLayout {
  const width = Math.ceil(dock.width);
  const height = Math.ceil(dock.height);
  return {
    windowWidth: width + 2 * metrics.overhang,
    windowHeight: height + metrics.headroom,
    dock: { x: metrics.overhang, y: metrics.headroom, width, height },
    dockRadius: metrics.dockRadius,
    overlays: tooltip ? [{ rect: roundRect(tooltip), radius: metrics.tooltipRadius }] : [],
  };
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
  inset = 4,
): RectDip {
  const centred = anchor.x + anchor.width / 2 - tooltip.width / 2;
  const maxX = Math.max(inset, window.width - tooltip.width - inset);
  const x = Math.min(Math.max(centred, inset), maxX);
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
