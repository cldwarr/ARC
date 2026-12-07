import { describe, expect, it } from "vitest";
import { computeLayout, placeTooltip, sameLayout } from "../dock/geometry";

const metrics = { headroom: 48, overhang: 96, dockRadius: 18, tooltipRadius: 8 };

describe("computeLayout", () => {
  it("surrounds the Dock with headroom and overhang", () => {
    const layout = computeLayout({ width: 300.4, height: 56 }, metrics, null);
    expect(layout.dock).toEqual({ x: 96, y: 48, width: 301, height: 56 });
    expect(layout.windowWidth).toBe(301 + 192);
    expect(layout.windowHeight).toBe(56 + 48);
    expect(layout.dockRadius).toBe(18);
    expect(layout.overlays).toEqual([]);
  });

  it("adds a visible tooltip as an overlay with whole-pixel bounds", () => {
    const layout = computeLayout({ width: 300, height: 56 }, metrics, {
      x: 10.6,
      y: 8.2,
      width: 50.1,
      height: 28,
    });
    expect(layout.overlays).toEqual([{ rect: { x: 10, y: 8, width: 51, height: 29 }, radius: 8 }]);
  });
});

describe("placeTooltip", () => {
  const window = { width: 500, height: 104 };

  it("centres the tooltip above its anchor", () => {
    const r = placeTooltip({ x: 200, y: 54, width: 44, height: 44 }, { width: 60, height: 28 }, window, 48, 8);
    expect(r).toEqual({ x: 192, y: 12, width: 60, height: 28 });
  });

  it("keeps the tooltip inside the window near the edges", () => {
    const left = placeTooltip({ x: 0, y: 54, width: 44, height: 44 }, { width: 200, height: 28 }, window, 48, 8);
    expect(left.x).toBe(4);
    const right = placeTooltip({ x: 456, y: 54, width: 44, height: 44 }, { width: 200, height: 28 }, window, 48, 8);
    expect(right.x).toBe(500 - 200 - 4);
  });

  it("never goes above the window top", () => {
    const r = placeTooltip({ x: 200, y: 20, width: 44, height: 44 }, { width: 60, height: 40 }, window, 20, 8);
    expect(r.y).toBe(0);
  });
});

describe("sameLayout", () => {
  it("compares by value", () => {
    const a = computeLayout({ width: 300, height: 56 }, metrics, null);
    const b = computeLayout({ width: 300, height: 56 }, metrics, null);
    expect(sameLayout(null, a)).toBe(false);
    expect(sameLayout(a, b)).toBe(true);
    expect(sameLayout(a, computeLayout({ width: 301, height: 56 }, metrics, null))).toBe(false);
  });
});
