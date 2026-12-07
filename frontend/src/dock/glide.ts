/**
 * Pure helpers for gliding Dock items when the Dock changes width
 * (FLIP: measure, change, play the difference back).
 *
 * Positions are measured from the point of the Dock that stays put on screen
 * when the Dock grows or shrinks: its centre, or its start / end edge. The
 * Dock window itself moves to keep that point in place, so screen movement
 * of an item equals the change of this offset.
 */
import type { DockAlignment } from "@contracts/DockAlignment";

export interface Span {
  x: number;
  width: number;
}

/** The screen-fixed anchor of the Dock along x. */
export function anchorPoint(dock: Span, alignment: DockAlignment): number {
  if (alignment === "start") return dock.x;
  if (alignment === "end") return dock.x + dock.width;
  return dock.x + dock.width / 2;
}

/** Centre of `item` relative to the Dock's anchor (scale does not move a centre). */
export function itemOffset(item: Span, dock: Span, alignment: DockAlignment): number {
  return item.x + item.width / 2 - anchorPoint(dock, alignment);
}

/**
 * How far each item that existed before and after must start from its new
 * place so it appears to glide from the old one. Changes under `min` pixels
 * are ignored.
 */
export function glideDeltas(
  before: ReadonlyMap<string, number>,
  after: ReadonlyMap<string, number>,
  min = 0.5,
): Map<string, number> {
  const deltas = new Map<string, number>();
  for (const [key, now] of after) {
    const then = before.get(key);
    if (then === undefined) continue;
    const delta = then - now;
    if (Math.abs(delta) >= min) deltas.set(key, delta);
  }
  return deltas;
}

/**
 * Horizontal offset that keeps a dragged item under the pointer, clamped so
 * it never leaves the Dock's inner box.
 */
export function dragOffset(
  pointerX: number,
  grabX: number,
  naturalLeft: number,
  width: number,
  bounds: { left: number; right: number },
): number {
  const left = Math.min(Math.max(pointerX - grabX, bounds.left), bounds.right - width);
  return left - naturalLeft;
}
