/** Recent values for the System Monitor panel's sparklines. Pure. */

/** 60 samples at the provider's 2 s period: the last two minutes. */
export const HISTORY_LENGTH = 60;

/** Appends `value`, dropping the oldest beyond `max`. Returns the same array. */
export function pushSample(history: number[], value: number, max = HISTORY_LENGTH): number[] {
  history.push(Math.min(100, Math.max(0, value)));
  if (history.length > max) history.splice(0, history.length - max);
  return history;
}

/**
 * SVG polyline points for percentages in a `width`×`height` box, newest at
 * the right edge, 0 % at the bottom. The line stays `inset` px inside the
 * box so a 2 px stroke is never clipped.
 */
export function sparklinePoints(
  values: readonly number[],
  width: number,
  height: number,
  slots = HISTORY_LENGTH,
  inset = 1,
): string {
  if (values.length === 0) return "";
  const step = slots > 1 ? width / (slots - 1) : 0;
  const start = width - (values.length - 1) * step;
  const span = height - 2 * inset;
  return values
    .map((v, i) => {
      const x = start + i * step;
      const y = inset + span * (1 - Math.min(100, Math.max(0, v)) / 100);
      return `${round(x)},${round(y)}`;
    })
    .join(" ");
}

/** The lowest and highest value in the history; null without data. */
export function historyRange(values: readonly number[]): { min: number; max: number } | null {
  if (values.length === 0) return null;
  return { min: Math.min(...values), max: Math.max(...values) };
}

function round(v: number): number {
  return Math.round(v * 10) / 10;
}
