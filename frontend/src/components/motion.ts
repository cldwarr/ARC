/**
 * Motion (design extension E5). Durations and easings come from tokens.css;
 * with reduced motion the durations are 0 and nothing animates. Only
 * opacity and the individual `translate` / `scale` properties are animated,
 * so placement set through `transform`, `left` or `top` is never disturbed.
 */

export type Duration = "fast" | "base" | "slow" | "spring" | "bounce";
export type Easing = "standard" | "emphasized" | "spring";

function token(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}

/**
 * Milliseconds in a CSS time value. The production CSS minifier rewrites
 * `320ms` as `.32s`, so both units must be understood. Invalid → NaN.
 */
export function parseTime(value: string): number {
  const v = value.trim();
  const n = Number.parseFloat(v);
  if (!Number.isFinite(n)) return Number.NaN;
  if (v.endsWith("ms")) return n;
  if (v.endsWith("s")) return n * 1000;
  return n;
}

/** Milliseconds of a time token (e.g. `--arc-tooltip-delay`); NaN if unset. */
export function timeToken(name: string): number {
  return parseTime(token(name));
}

/** Milliseconds for a duration token; 0 with reduced motion. */
export function duration(d: Duration): number {
  const ms = timeToken(`--arc-dur-${d}`);
  return Number.isFinite(ms) && ms > 0 ? ms : 0;
}

/**
 * Plays `keyframes` on `el`. Returns null (and does nothing) when motion is
 * reduced. The first keyframe applies at once, so an entering element never
 * flashes in its final state.
 */
export function animate(
  el: Element,
  keyframes: Keyframe[],
  d: Duration,
  easing: Easing = "standard",
): Animation | null {
  const ms = duration(d);
  if (ms === 0) return null;
  return el.animate(keyframes, {
    duration: ms,
    easing: token(`--arc-ease-${easing}`) || "ease",
    fill: "backwards",
  });
}

/** Runs `done` when `animation` finishes or is cancelled; at once without one. */
export function afterAnimation(animation: Animation | null, done: () => void): void {
  if (!animation) {
    done();
    return;
  }
  let called = false;
  const once = (): void => {
    if (called) return;
    called = true;
    done();
  };
  animation.addEventListener("finish", once);
  animation.addEventListener("cancel", once);
}
