import { describe, expect, it } from "vitest";
import { historyRange, pushSample, sparklinePoints } from "../widgets/builtin/history";

describe("system monitor history", () => {
  it("keeps the newest samples and clamps them", () => {
    const h: number[] = [];
    for (let i = 0; i < 5; i += 1) pushSample(h, i * 50, 3);
    expect(h).toEqual([100, 100, 100]);
    pushSample(h, -5, 3);
    expect(h).toEqual([100, 100, 0]);
  });

  it("draws newest at the right, 0 % at the bottom, inside the stroke inset", () => {
    expect(sparklinePoints([0, 100], 100, 22, 3)).toBe("50,21 100,1");
    expect(sparklinePoints([], 100, 22)).toBe("");
  });

  it("reports the range", () => {
    expect(historyRange([3, 41, 12])).toEqual({ min: 3, max: 41 });
    expect(historyRange([])).toBeNull();
  });
});
