import { describe, expect, it } from "vitest";
import { anchorPoint, dragOffset, glideDeltas, itemOffset } from "../dock/glide";

describe("anchor", () => {
  const dock = { x: 100, width: 400 };

  it("is the centre, start or end of the Dock", () => {
    expect(anchorPoint(dock, "center")).toBe(300);
    expect(anchorPoint(dock, "start")).toBe(100);
    expect(anchorPoint(dock, "end")).toBe(500);
  });

  it("measures item centres from the anchor", () => {
    expect(itemOffset({ x: 280, width: 40 }, dock, "center")).toBe(0);
    expect(itemOffset({ x: 100, width: 40 }, dock, "start")).toBe(20);
  });
});

describe("glideDeltas", () => {
  it("returns old minus new for items present before and after", () => {
    // A centred Dock grew by one 48 px item at the end: old items move left by 24.
    const before = new Map([
      ["a", -24],
      ["b", 24],
    ]);
    const after = new Map([
      ["a", -48],
      ["b", 0],
      ["new", 48],
    ]);
    expect(glideDeltas(before, after)).toEqual(
      new Map([
        ["a", 24],
        ["b", 24],
      ]),
    );
  });

  it("ignores tiny changes and removed items", () => {
    const before = new Map([
      ["a", 10],
      ["gone", 5],
    ]);
    const after = new Map([["a", 10.2]]);
    expect(glideDeltas(before, after).size).toBe(0);
  });
});

describe("dragOffset", () => {
  const bounds = { left: 10, right: 310 };

  it("follows the pointer", () => {
    // Grabbed 20 px into the item; item naturally at 100.
    expect(dragOffset(170, 20, 100, 44, bounds)).toBe(50);
  });

  it("stays inside the Dock", () => {
    expect(dragOffset(0, 20, 100, 44, bounds)).toBe(-90);
    expect(dragOffset(999, 20, 100, 44, bounds)).toBe(310 - 44 - 100);
  });
});
