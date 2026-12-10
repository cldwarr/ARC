import { describe, expect, it } from "vitest";
import { dropIndex, insideRect, isPinnable, pinnablePaths } from "../dock/drop";
import { cellsOf, gaugeText, handAngles, ringOffset } from "../widgets/builtin/format";

describe("widget sizes", () => {
  it("maps sizes to Dock cells", () => {
    expect(cellsOf("s")).toBe(1);
    expect(cellsOf("m")).toBe(2);
    expect(cellsOf("l")).toBe(3);
  });
});

describe("clock hands", () => {
  it("points at 12 and 3 at 03:00 UTC", () => {
    const at = new Date(Date.UTC(2026, 0, 5, 3, 0));
    expect(handAngles(at, "UTC")).toEqual({ hour: 90, minute: 0 });
  });

  it("moves the hour hand with the minutes", () => {
    const at = new Date(Date.UTC(2026, 0, 5, 15, 30));
    expect(handAngles(at, "UTC")).toEqual({ hour: 105, minute: 180 });
  });

  it("follows the zone offset", () => {
    // Tokyo is UTC+9 all year: 03:00 UTC is 12:00 there.
    const at = new Date(Date.UTC(2026, 6, 1, 3, 0));
    expect(handAngles(at, "Asia/Tokyo")).toEqual({ hour: 0, minute: 0 });
  });
});

describe("gauges", () => {
  it("fills the ring by the value and clamps", () => {
    expect(ringOffset(0, 100)).toBe(100);
    expect(ringOffset(25, 100)).toBe(75);
    expect(ringOffset(140, 100)).toBe(0);
    expect(ringOffset(-5, 100)).toBe(100);
  });

  it("shows a bare rounded number", () => {
    expect(gaugeText(41.6)).toBe("42");
    expect(gaugeText(undefined)).toBe("—");
    expect(gaugeText(250)).toBe("100");
  });
});

describe("dropping onto the Dock", () => {
  it("accepts programs and shortcuts only", () => {
    expect(isPinnable("C:\\Apps\\Tool.EXE")).toBe(true);
    expect(isPinnable("C:\\Users\\me\\Desktop\\Game.lnk")).toBe(true);
    expect(isPinnable("C:\\site.url")).toBe(true);
    expect(isPinnable("C:\\Docs\\report.pdf")).toBe(false);
    expect(isPinnable("C:\\Folder")).toBe(false);
    expect(pinnablePaths(["a.txt", "b.exe", "c.lnk"])).toEqual(["b.exe", "c.lnk"]);
  });

  it("lands before the first item right of the pointer", () => {
    const centres = [20, 70, 120];
    expect(dropIndex(centres, 5)).toBe(0);
    expect(dropIndex(centres, 50)).toBe(1);
    expect(dropIndex(centres, 119)).toBe(2);
    expect(dropIndex(centres, 400)).toBe(3);
    expect(dropIndex([], 10)).toBe(0);
  });

  it("tests points against a grown rectangle", () => {
    const rect = { left: 10, top: 10, right: 50, bottom: 30 };
    expect(insideRect(rect, 30, 20)).toBe(true);
    expect(insideRect(rect, 5, 20)).toBe(false);
    expect(insideRect(rect, 5, 20, 8)).toBe(true);
  });
});
