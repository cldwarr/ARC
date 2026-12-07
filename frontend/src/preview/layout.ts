/**
 * Window preview geometry (ADR-0012). Pure, so it is tested without a DOM.
 *
 * DWM stretches a thumbnail to its destination rectangle, so every slot
 * must have the source window's aspect ratio; `fitSlot` letterboxes it.
 */

export interface PreviewMetrics {
  /** Thumbnail height before any shrinking. */
  thumbHeight: number;
  thumbMin: number;
  thumbMax: number;
  gap: number;
  padding: number;
  /** Free margin kept to each side of the window. */
  margin: number;
}

export const DEFAULT_ASPECT = 16 / 10;

export interface TileSize {
  width: number;
  height: number;
}

/** Tile thumbnail boxes for the given aspect ratios, shrunk to fit `available`. */
export function tileSizes(aspects: (number | undefined)[], available: number, m: PreviewMetrics): TileSize[] {
  const widths = aspects.map((a) => clamp(m.thumbHeight * sane(a), m.thumbMin, m.thumbMax));
  const fixed = 2 * m.padding + Math.max(0, aspects.length - 1) * m.gap;
  const total = fixed + widths.reduce((s, w) => s + w, 0);
  const room = available - 2 * m.margin;
  const k = total > room && total > fixed ? Math.max((room - fixed) / (total - fixed), 0.2) : 1;
  return widths.map((w) => ({ width: Math.floor(w * k), height: Math.floor(m.thumbHeight * k) }));
}

/** The largest rectangle of `aspect` centred in `box`. */
export function fitSlot(
  box: { x: number; y: number; width: number; height: number },
  aspect: number | undefined,
): { x: number; y: number; width: number; height: number } {
  const a = sane(aspect);
  let width = box.width;
  let height = width / a;
  if (height > box.height) {
    height = box.height;
    width = height * a;
  }
  return {
    x: box.x + (box.width - width) / 2,
    y: box.y + (box.height - height) / 2,
    width,
    height,
  };
}

/** Left edge of a card of `width` centred on `anchorX`, kept inside the window. */
export function cardLeft(anchorX: number, width: number, windowWidth: number, margin: number): number {
  const centred = anchorX - width / 2;
  return clamp(centred, margin, Math.max(margin, windowWidth - width - margin));
}

function sane(aspect: number | undefined): number {
  return aspect !== undefined && Number.isFinite(aspect) && aspect > 0.2 && aspect < 8 ? aspect : DEFAULT_ASPECT;
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.min(Math.max(v, lo), hi);
}
