import { describe, expect, it } from "vitest";
import { DEFAULT_ASPECT, cardLeft, fitSlot, tileSizes } from "../preview/layout";

const m = { thumbHeight: 128, thumbMin: 96, thumbMax: 240, gap: 8, padding: 8, margin: 16 };

describe("preview tiles", () => {
  it("sizes by aspect within the limits", () => {
    const [wide, tall, unknown] = tileSizes([16 / 9, 0.5, undefined], 2000, m);
    expect(wide).toEqual({ width: 227, height: 128 });
    expect(tall).toEqual({ width: 96, height: 128 });
    expect(unknown?.width).toBe(Math.floor(128 * DEFAULT_ASPECT));
  });

  it("shrinks everything to fit narrow windows", () => {
    const sizes = tileSizes(Array(10).fill(16 / 9), 1000, m);
    const total = 2 * m.padding + 9 * m.gap + sizes.reduce((s, t) => s + t.width, 0);
    expect(total).toBeLessThanOrEqual(1000 - 2 * m.margin);
    expect(sizes[0]?.height).toBeLessThan(128);
  });

  it("letterboxes slots to the source aspect", () => {
    expect(fitSlot({ x: 0, y: 0, width: 96, height: 128 }, 16 / 9)).toEqual({
      x: 0,
      y: 37,
      width: 96,
      height: 54,
    });
    const s = fitSlot({ x: 10, y: 0, width: 240, height: 128 }, 4);
    expect(s.width / s.height).toBeCloseTo(4);
  });

  it("centres the card on the tile and keeps it on screen", () => {
    expect(cardLeft(500, 200, 1920, 16)).toBe(400);
    expect(cardLeft(20, 200, 1920, 16)).toBe(16);
    expect(cardLeft(1910, 200, 1920, 16)).toBe(1704);
  });
});
