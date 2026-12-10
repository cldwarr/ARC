/**
 * Hover magnification and the "water" surface of ARC Dock (design extension
 * E15). Pure functions: the Dock feeds in resting positions and the pointer,
 * and applies what comes out. All lengths are CSS pixels.
 *
 * - Icons near the pointer grow from their bottom edge along a bell curve.
 * - Every item moves aside by half the growth of the items before and after
 *   it, so the row widens evenly at both ends and nothing ever jumps.
 * - The Dock's top edge rises under the pointer like a swell of water, high
 *   enough to hold the tallest magnified icon, with slight troughs beside it.
 */

export interface MagnifyItem {
  /** Resting centre along the row. */
  center: number;
  /** Resting width of the item's cell. */
  width: number;
  /** Icon size, for items whose icon grows; 0 for items that only move aside. */
  icon: number;
}

export interface MagnifyParams {
  /** Scale of an icon right under the pointer, at full strength. */
  maxScale: number;
  /** Width of the bell curve (its standard deviation). */
  spread: number;
}

export interface MagnifyFrame {
  scales: number[];
  shifts: number[];
  /** How far each icon rises above its resting top edge. */
  lifts: number[];
  /** The row grows by this much at each end. */
  grow: number;
  /** The tallest rise of any icon. */
  lift: number;
}

/** exp(-u²/2): 1 at the centre, ~0.6 one spread away, ~0.01 at three. */
export function bell(u: number): number {
  return Math.exp(-(u * u) / 2);
}

/**
 * Scales and shifts for `items` with the pointer at `pointer` (null: none).
 * `strength` 0…1 fades the effect in and out; values outside are clamped, so
 * a springy strength never shrinks icons below their size.
 */
export function magnify(
  items: readonly MagnifyItem[],
  pointer: number | null,
  params: MagnifyParams,
  strength = 1,
): MagnifyFrame {
  const k = Math.min(Math.max(strength, 0), 1.5);
  const gain = Math.max(params.maxScale - 1, 0) * k;
  const spread = Math.max(params.spread, 1);
  const scales = items.map((item) =>
    pointer === null || item.icon <= 0 ? 1 : 1 + gain * bell((item.center - pointer) / spread),
  );
  // Each cell widens with its icon; the item itself stays centred.
  const extras = items.map((item, i) => item.width * ((scales[i] ?? 1) - 1));
  const total = extras.reduce((a, b) => a + b, 0);
  let before = 0;
  const shifts = extras.map((extra) => {
    const after = total - before - extra;
    const shift = (before - after) / 2;
    before += extra;
    return shift;
  });
  const lifts = items.map((item, i) => item.icon * ((scales[i] ?? 1) - 1));
  return { scales, shifts, lifts, grow: total / 2, lift: Math.max(0, ...lifts) };
}

/** Depth of the troughs beside the swell, as a share of its height. */
const TROUGH = 0.18;
/** The troughs are this much wider than the swell. */
const TROUGH_WIDTH = 2.4;

/**
 * Height profile of the swell: 1 at the centre, falling to small troughs
 * (about −7 %) two to three widths away, then flat. Surface tension, roughly.
 */
export function swell(u: number): number {
  const wide = Math.exp(-(u * u) / (2 * TROUGH_WIDTH * TROUGH_WIDTH));
  return (bell(u) - TROUGH * wide) / (1 - TROUGH);
}

export interface SurfaceShape {
  /** Resting box of the Dock body (local coordinates, usually 0,0,w,h). */
  width: number;
  height: number;
  radius: number;
  /** Extra width at each end (from [`magnify`]). */
  grow: number;
  /** Centre of the swell along the row. */
  crest: number;
  /** Height of the swell; negative values dip (clamped to `maxDip`). */
  rise: number;
  /** Width of the swell (standard deviation). */
  spread: number;
  /** Deepest dip allowed below the resting top edge. */
  maxDip: number;
  /** Half the stroke width: the outline sits inside the box. */
  inset: number;
}

/** Top edge height at `x` (y grows downwards; the resting edge is at 0). */
export function surfaceTop(shape: SurfaceShape, x: number): number {
  const h = shape.rise * swell((x - shape.crest) / Math.max(shape.spread, 1));
  return -Math.max(h, -shape.maxDip);
}

const SAMPLE_STEP = 3;

function num(n: number): string {
  return String(Math.round(n * 100) / 100);
}

/**
 * SVG path of the Dock body: a rounded rectangle, widened by `grow` at each
 * end, whose top edge follows [`surfaceTop`]. Corners are quadratic curves.
 */
export function surfacePath(shape: SurfaceShape): string {
  const i = shape.inset;
  const left = -shape.grow + i;
  const right = shape.width + shape.grow - i;
  const bottom = shape.height - i;
  const r = Math.max(0, Math.min(shape.radius - i, (right - left) / 2, (bottom - i) / 2));
  const top = (x: number): number => surfaceTop(shape, x) + i;
  const parts: string[] = [];
  parts.push(`M${num(left)} ${num(bottom - r)}`);
  parts.push(`L${num(left)} ${num(top(left) + r)}`);
  parts.push(`Q${num(left)} ${num(top(left))} ${num(left + r)} ${num(top(left + r))}`);
  const steps = Math.max(1, Math.ceil((right - left - 2 * r) / SAMPLE_STEP));
  for (let s = 1; s <= steps; s++) {
    const x = left + r + ((right - left - 2 * r) * s) / steps;
    parts.push(`L${num(x)} ${num(top(x))}`);
  }
  parts.push(`Q${num(right)} ${num(top(right))} ${num(right)} ${num(top(right) + r)}`);
  parts.push(`L${num(right)} ${num(bottom - r)}`);
  parts.push(`Q${num(right)} ${num(bottom)} ${num(right - r)} ${num(bottom)}`);
  parts.push(`L${num(left + r)} ${num(bottom)}`);
  parts.push(`Q${num(left)} ${num(bottom)} ${num(left)} ${num(bottom - r)}`);
  parts.push("Z");
  return parts.join("");
}

/** A damped spring, stepped once per frame. */
export interface Spring {
  value: number;
  velocity: number;
}

/**
 * Advances `s` towards `target` by `dt` seconds. `omega` is the natural
 * frequency (rad/s), `zeta` the damping ratio (< 1 overshoots). Long frames
 * are split so the step stays stable.
 */
export function stepSpring(s: Spring, target: number, dt: number, omega: number, zeta: number): void {
  let left = Math.min(Math.max(dt, 0), 0.1);
  while (left > 0) {
    const h = Math.min(left, 1 / 120);
    const accel = omega * omega * (target - s.value) - 2 * zeta * omega * s.velocity;
    s.velocity += accel * h;
    s.value += s.velocity * h;
    left -= h;
  }
}

/** Whether a spring has come to rest at `target`. */
export function settled(s: Spring, target: number, epsilon = 0.01): boolean {
  return Math.abs(s.value - target) < epsilon && Math.abs(s.velocity) < epsilon * 10;
}
