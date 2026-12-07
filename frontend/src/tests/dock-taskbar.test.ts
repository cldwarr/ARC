import { describe, expect, it } from "vitest";
import type { TaskbarItem } from "@contracts/TaskbarItem";
import type { TaskbarSnapshot } from "@contracts/TaskbarSnapshot";
import {
  applyDelta,
  indicatorState,
  itemLabel,
  moveKey,
  needsAttention,
  windowsLabel,
} from "../dock/taskbar";

function item(key: string, windows: number[] = [], extra: Partial<TaskbarItem> = {}): TaskbarItem {
  return {
    key,
    name: key,
    icon: `app/${key}`,
    iconVersion: "v",
    available: true,
    windows: windows.map((id) => ({ id, title: "", minimized: false, flashing: false })),
    ...extra,
  };
}

const base: TaskbarSnapshot = { rev: 4, items: [item("a", [1]), item("b"), item("c", [3])], foreground: 1 };

describe("applyDelta", () => {
  it("applies upserts, removals, order and foreground", () => {
    const next = applyDelta(base, {
      baseRev: 4,
      rev: 5,
      upserted: [item("b", [7]), item("d", [8])],
      removed: ["c"],
      order: ["d", "a", "b"],
      foreground: 7,
    });
    expect(next?.rev).toBe(5);
    expect(next?.items.map((i) => i.key)).toEqual(["d", "a", "b"]);
    expect(next?.items[2]?.windows[0]?.id).toBe(7);
    expect(next?.foreground).toBe(7);
  });

  it("clears the foreground when the delta has none", () => {
    const next = applyDelta(base, { baseRev: 4, rev: 5, upserted: [], removed: [], order: ["a", "b", "c"] });
    expect(next?.foreground).toBeUndefined();
  });

  it("refuses a delta for another revision", () => {
    expect(applyDelta(base, { baseRev: 3, rev: 4, upserted: [], removed: [], order: [] })).toBeNull();
  });

  it("refuses an order that names unknown items", () => {
    expect(applyDelta(base, { baseRev: 4, rev: 5, upserted: [], removed: [], order: ["zzz"] })).toBeNull();
  });
});

describe("indicators", () => {
  it("follows E6", () => {
    expect(indicatorState(item("x"), 1)).toBe("none");
    expect(indicatorState(item("x", [2]), 1)).toBe("running");
    expect(indicatorState(item("x", [2, 1]), 1)).toBe("active");
    expect(indicatorState(item("x", [2]), undefined)).toBe("running");
  });

  it("flags attention when a window flashes", () => {
    const flashing = item("x", [1]);
    expect(needsAttention(flashing)).toBe(false);
    flashing.windows[0]!.flashing = true;
    expect(needsAttention(flashing)).toBe(true);
  });
});

describe("labels", () => {
  it("uses Russian plural forms", () => {
    expect([1, 2, 4, 5, 11, 12, 21, 22, 25, 111].map(windowsLabel)).toEqual([
      "1 окно",
      "2 окна",
      "4 окна",
      "5 окон",
      "11 окон",
      "12 окон",
      "21 окно",
      "22 окна",
      "25 окон",
      "111 окон",
    ]);
  });

  it("adds the window count and availability", () => {
    expect(itemLabel(item("Chrome", [1, 2, 3]))).toBe("Chrome — 3 окна");
    expect(itemLabel(item("Notes", [], { available: false }))).toBe("Notes — недоступно");
  });
});

describe("moveKey", () => {
  it("moves a key to a new index", () => {
    expect(moveKey(["a", "b", "c", "d"], "a", 2)).toEqual(["b", "c", "a", "d"]);
    expect(moveKey(["a", "b", "c"], "c", 0)).toEqual(["c", "a", "b"]);
    expect(moveKey(["a", "b", "c"], "b", 99)).toEqual(["a", "c", "b"]);
  });
});
