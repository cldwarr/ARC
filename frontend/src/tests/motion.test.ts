import { describe, expect, it } from "vitest";
import { parseTime } from "../components/motion";

describe("parseTime", () => {
  it("reads milliseconds and the minified seconds form", () => {
    expect(parseTime("320ms")).toBe(320);
    expect(parseTime(".32s")).toBeCloseTo(320);
    expect(parseTime(" 0.5s ")).toBe(500);
    expect(parseTime("0ms")).toBe(0);
  });

  it("rejects non-times", () => {
    expect(parseTime("")).toBeNaN();
    expect(parseTime("auto")).toBeNaN();
  });
});
