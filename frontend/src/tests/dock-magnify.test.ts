import { describe, expect, it } from "vitest";
import {
  type MagnifyItem,
  type SurfaceShape,
  bell,
  magnify,
  settled,
  stepSpring,
  surfacePath,
  surfaceTop,
  swell,
} from "../dock/magnify";

const PITCH = 48;
const row = (n: number, icon = 32): MagnifyItem[] =>
  Array.from({ length: n }, (_, i) => ({ center: PITCH / 2 + i * PITCH, width: 44, icon }));
const params = { maxScale: 1.6, spread: 60 };

describe("hover magnification", () => {
  it("leaves everything at rest without a pointer or strength", () => {
    for (const frame of [magnify(row(5), null, params), magnify(row(5), 100, params, 0)]) {
      expect(frame.scales.every((s) => s === 1)).toBe(true);
      expect(frame.shifts.every((s) => s === 0)).toBe(true);
      expect(frame.grow).toBe(0);
      expect(frame.lift).toBe(0);
    }
  });

  it("grows the icon under the pointer most, neighbours less, like an arc", () => {
    const items = row(7);
    const frame = magnify(items, items[3]?.center ?? 0, params);
    expect(frame.scales[3]).toBeCloseTo(1.6);
    expect(frame.scales[2]).toBeCloseTo(frame.scales[4] ?? 0);
    expect(frame.scales[2]).toBeLessThan(frame.scales[3] ?? 0);
    expect(frame.scales[1]).toBeLessThan(frame.scales[2] ?? 0);
    expect(frame.lift).toBeCloseTo(32 * 0.6);
  });

  it("moves items aside symmetrically and widens both ends equally", () => {
    const items = row(7);
    const frame = magnify(items, items[3]?.center ?? 0, params);
    expect(frame.shifts[3]).toBeCloseTo(0);
    expect(frame.shifts[2]).toBeLessThan(0);
    expect(frame.shifts[4]).toBeGreaterThan(0);
    expect(frame.shifts[2]).toBeCloseTo(-(frame.shifts[4] ?? 0));
    // The outermost item moves by the row's growth minus half its own.
    const extra0 = 44 * ((frame.scales[0] ?? 1) - 1);
    expect(-(frame.shifts[0] ?? 0) + extra0 / 2).toBeCloseTo(frame.grow);
  });

  it("never jumps when the pointer crosses an icon centre", () => {
    const items = row(6);
    const at = (x: number) => magnify(items, x, params).shifts;
    const a = at(119.9);
    const b = at(120.1);
    a.forEach((s, i) => expect(Math.abs(s - (b[i] ?? 0))).toBeLessThan(0.2));
  });

  it("only moves items without an icon", () => {
    const items: MagnifyItem[] = [...row(3), { center: 3 * PITCH + 60, width: 140, icon: 0 }];
    const frame = magnify(items, items[2]?.center ?? 0, params);
    expect(frame.scales[3]).toBe(1);
    expect(frame.lifts[3]).toBe(0);
    expect(frame.shifts[3]).toBeGreaterThan(0);
  });

  it("scales linearly with strength and never shrinks icons", () => {
    const items = row(5);
    const full = magnify(items, 120, params, 1);
    const half = magnify(items, 120, params, 0.5);
    expect(half.grow).toBeCloseTo(full.grow / 2);
    expect(half.lift).toBeCloseTo(full.lift / 2);
    const negative = magnify(items, 120, params, -0.3);
    expect(negative.scales.every((s) => s === 1)).toBe(true);
  });
});

describe("water surface", () => {
  const shape: SurfaceShape = {
    width: 400,
    height: 54,
    radius: 16,
    grow: 0,
    crest: 200,
    rise: 0,
    spread: 70,
    maxDip: 4,
    inset: 0.5,
  };

  it("is flat at rest", () => {
    for (const x of [0, 100, 200, 399]) expect(surfaceTop(shape, x)).toBeCloseTo(0);
  });

  it("rises to the crest and dips a little beside it", () => {
    const raised = { ...shape, rise: 20 };
    expect(surfaceTop(raised, 200)).toBeCloseTo(-20);
    expect(surfaceTop(raised, 260)).toBeLessThan(0);
    const trough = Math.max(...[150, 175, 200, 225].map((d) => surfaceTop(raised, 200 + d)));
    expect(trough).toBeGreaterThan(0);
    expect(trough).toBeLessThanOrEqual(4);
    expect(swell(0)).toBeCloseTo(1);
    expect(bell(1)).toBeCloseTo(Math.exp(-0.5));
  });

  it("dips no deeper than allowed when the strength overshoots below zero", () => {
    const dipped = { ...shape, rise: -40 };
    expect(surfaceTop(dipped, 200)).toBeCloseTo(4);
  });

  it("draws a closed path that widens with the row", () => {
    const d = surfacePath({ ...shape, grow: 30, rise: 18 });
    expect(d.startsWith("M-29.5 ")).toBe(true);
    expect(d.endsWith("Z")).toBe(true);
    expect(d).toContain("Q429.5 ");
    expect(d).not.toContain("NaN");
  });
});

describe("springs", () => {
  it("settles on the target", () => {
    const s = { value: 0, velocity: 0 };
    for (let i = 0; i < 120; i++) stepSpring(s, 1, 1 / 60, 20, 0.8);
    expect(settled(s, 1)).toBe(true);
  });

  it("overshoots when underdamped (the slosh)", () => {
    const s = { value: 0, velocity: 0 };
    let peak = 0;
    for (let i = 0; i < 60; i++) {
      stepSpring(s, 1, 1 / 60, 17, 0.5);
      peak = Math.max(peak, s.value);
    }
    expect(peak).toBeGreaterThan(1.05);
  });

  it("stays stable across a long frame", () => {
    const s = { value: 0, velocity: 0 };
    stepSpring(s, 1, 2, 26, 0.82);
    expect(Number.isFinite(s.value)).toBe(true);
    expect(Math.abs(s.value)).toBeLessThan(2);
  });
});
