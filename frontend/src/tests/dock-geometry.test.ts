import { describe, expect, it } from "vitest";
import { computeLayout, placeAbove, placeTooltip, sameLayout } from "../dock/geometry";

const metrics = { headroom: 48, overhang: 96, dockRadius: 18 };
/** The Dock where it sits in a window that already has the right size. */
const settled = { x: 96, y: 48, width: 300, height: 56 };

describe("computeLayout", () => {
  it("surrounds the Dock with headroom and overhang", () => {
    const layout = computeLayout({ ...settled, width: 300.4 }, metrics, []);
    expect(layout.dock).toEqual({ x: 96, y: 48, width: 301, height: 56 });
    expect(layout.windowWidth).toBe(301 + 192);
    expect(layout.windowHeight).toBe(56 + 48);
    expect(layout.dockRadius).toBe(18);
    expect(layout.overlays).toEqual([]);
  });

  it("adds a tooltip as an overlay with whole-pixel bounds", () => {
    const tooltip = { rect: { x: 10.6, y: 8.2, width: 50.1, height: 28 }, radius: 8 };
    const layout = computeLayout(settled, metrics, [tooltip]);
    expect(layout.overlays).toEqual([{ rect: { x: 10, y: 8, width: 51, height: 29 }, radius: 8 }]);
    expect(layout.windowHeight).toBe(104);
  });

  it("grows the window upwards for a tall menu and keeps it above the Dock", () => {
    // Menu 150px tall ending 8px above the Dock top, measured in the old window.
    const menu = { rect: { x: 120, y: 48 - 8 - 150, width: 200, height: 150 }, radius: 11 };
    const layout = computeLayout(settled, metrics, [menu]);
    expect(layout.dock.y).toBe(150 + 8 + 4);
    expect(layout.windowHeight).toBe(162 + 56);
    expect(layout.overlays[0]?.rect).toEqual({ x: 120, y: 4, width: 200, height: 150 });
  });

  it("translates overlays when the Dock is not yet where the layout puts it", () => {
    // The window is still too wide: the Dock is centred further right.
    const dock = { x: 150, y: 48, width: 300, height: 56 };
    const tooltip = { rect: { x: 160, y: 10, width: 40, height: 28 }, radius: 8 };
    const layout = computeLayout(dock, metrics, [tooltip]);
    expect(layout.overlays[0]?.rect.x).toBe(106);
  });
});

describe("placeAbove / placeTooltip", () => {
  const window = { width: 500, height: 104 };

  it("centres above the anchor", () => {
    const r = placeTooltip({ x: 200, y: 54, width: 44, height: 44 }, { width: 60, height: 28 }, window, 48, 8);
    expect(r).toEqual({ x: 192, y: 12, width: 60, height: 28 });
  });

  it("stays inside the window near the edges", () => {
    expect(placeAbove({ x: 0, y: 54, width: 44, height: 44 }, { width: 200, height: 28 }, 500)).toBe(4);
    expect(placeAbove({ x: 456, y: 54, width: 44, height: 44 }, { width: 200, height: 28 }, 500)).toBe(296);
  });

  it("never goes above the window top", () => {
    const r = placeTooltip({ x: 200, y: 20, width: 44, height: 44 }, { width: 60, height: 40 }, window, 20, 8);
    expect(r.y).toBe(0);
  });
});

describe("sameLayout", () => {
  it("compares by value", () => {
    const a = computeLayout(settled, metrics, []);
    const b = computeLayout(settled, metrics, []);
    expect(sameLayout(null, a)).toBe(false);
    expect(sameLayout(a, b)).toBe(true);
    expect(sameLayout(a, computeLayout({ ...settled, width: 301 }, metrics, []))).toBe(false);
  });
});

describe("computeLayout with a width step", () => {
  const stepped = { ...metrics, widthStep: 96 };

  it("rounds the window width up to the step and centres the Dock", () => {
    const layout = computeLayout({ x: 0, y: 48, width: 300, height: 56 }, stepped, []);
    expect(layout.windowWidth).toBe(576); // 300 + 192 = 492 → 6 × 96
    expect(layout.dock).toEqual({ x: 138, y: 48, width: 300, height: 56 });
  });

  it("keeps the window width when the Dock changes inside one step", () => {
    const a = computeLayout({ x: 0, y: 48, width: 300, height: 56 }, stepped, []);
    const b = computeLayout({ x: 0, y: 48, width: 344, height: 56 }, stepped, []);
    expect(b.windowWidth).toBe(a.windowWidth);
    expect(b.dock.x).toBe(116);
  });

  it("covers a fractional Dock with whole pixels", () => {
    const layout = computeLayout({ x: 0, y: 48, width: 300.5, height: 56 }, stepped, []);
    // Centred at 137.75 … 438.25.
    expect(layout.dock.x).toBe(137);
    expect(layout.dock.x + layout.dock.width).toBe(439);
  });
});
