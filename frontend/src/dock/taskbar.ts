/**
 * Pure helpers for the taskbar snapshot + delta stream (ARCHITECTURE §5.1).
 */
import type { TaskbarDelta } from "@contracts/TaskbarDelta";
import type { TaskbarItem } from "@contracts/TaskbarItem";
import type { TaskbarSnapshot } from "@contracts/TaskbarSnapshot";

/**
 * Applies `delta` to `snapshot`. Returns `null` when the delta does not
 * follow the snapshot's revision — the caller then requests a new snapshot.
 */
export function applyDelta(snapshot: TaskbarSnapshot, delta: TaskbarDelta): TaskbarSnapshot | null {
  if (delta.baseRev !== snapshot.rev) return null;
  const byKey = new Map<string, TaskbarItem>(snapshot.items.map((item) => [item.key, item]));
  for (const key of delta.removed) byKey.delete(key);
  for (const item of delta.upserted) byKey.set(item.key, item);
  const items: TaskbarItem[] = [];
  for (const key of delta.order) {
    const item = byKey.get(key);
    if (!item) return null; // inconsistent delta: resynchronize
    items.push(item);
  }
  const next: TaskbarSnapshot = { rev: delta.rev, items };
  if (delta.foreground !== undefined) next.foreground = delta.foreground;
  return next;
}

export type IndicatorState = "none" | "running" | "active";

/** E6: no windows → none; a window → running; the foreground one → active. */
export function indicatorState(item: TaskbarItem, foreground: number | undefined): IndicatorState {
  if (item.windows.length === 0) return "none";
  return item.windows.some((w) => w.id === foreground) ? "active" : "running";
}

export function needsAttention(item: TaskbarItem): boolean {
  return item.windows.some((w) => w.flashing);
}

/** «1 окно», «2 окна», «5 окон». */
export function windowsLabel(count: number): string {
  const mod10 = count % 10;
  const mod100 = count % 100;
  if (mod10 === 1 && mod100 !== 11) return `${count} окно`;
  if (mod10 >= 2 && mod10 <= 4 && (mod100 < 12 || mod100 > 14)) return `${count} окна`;
  return `${count} окон`;
}

/** Tooltip text: the app name, plus the window count when there are several. */
export function itemLabel(item: TaskbarItem): string {
  const name = item.available ? item.name : `${item.name} — недоступно`;
  return item.windows.length > 1 ? `${name} — ${windowsLabel(item.windows.length)}` : name;
}

/** Moves `key` to `index` within `keys` (drag-and-drop reordering). */
export function moveKey(keys: readonly string[], key: string, index: number): string[] {
  const rest = keys.filter((k) => k !== key);
  const clamped = Math.max(0, Math.min(index, rest.length));
  return [...rest.slice(0, clamped), key, ...rest.slice(clamped)];
}
