/**
 * Pure helpers for dropping onto ARC Dock: files from Explorer (pin) and
 * widgets from ARC Studio (add). Positions are CSS pixels in the Dock window.
 */

/** File types ARC Core can pin (see `pin_target_for_file`). */
const PINNABLE = [".exe", ".lnk", ".url", ".appref-ms"];

/** Whether ARC Core can pin `path` (by its extension, case-insensitive). */
export function isPinnable(path: string): boolean {
  const lower = path.toLowerCase();
  return PINNABLE.some((ext) => lower.endsWith(ext));
}

/** The paths among `paths` that can be pinned. */
export function pinnablePaths(paths: readonly string[]): string[] {
  return paths.filter(isPinnable);
}

/**
 * Where a drop at `x` lands among items whose horizontal centres are
 * `centres` (left to right): before the first item whose centre is right of
 * `x`, or after the last one.
 */
export function dropIndex(centres: readonly number[], x: number): number {
  const index = centres.findIndex((c) => x < c);
  return index === -1 ? centres.length : index;
}

/** Whether the point (`x`, `y`) lies in `rect`, grown by `margin` on every side. */
export function insideRect(
  rect: { left: number; top: number; right: number; bottom: number },
  x: number,
  y: number,
  margin = 0,
): boolean {
  return (
    x >= rect.left - margin &&
    x <= rect.right + margin &&
    y >= rect.top - margin &&
    y <= rect.bottom + margin
  );
}
