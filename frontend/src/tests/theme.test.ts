import { describe, expect, it } from "vitest";
import { baseOf, resolvePalette, resolveTheme } from "../services/theme";

describe("resolveTheme", () => {
  it("honours explicit preferences regardless of the OS", () => {
    expect(resolveTheme("light", true)).toBe("light");
    expect(resolveTheme("dark", false)).toBe("dark");
  });

  it("follows the OS for the system preference", () => {
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
  });
});

describe("palettes (E16)", () => {
  it("resolves named themes to themselves and System to light or dark", () => {
    expect(resolvePalette("beige", true)).toBe("beige");
    expect(resolvePalette("oled", false)).toBe("oled");
    expect(resolvePalette("system", true)).toBe("dark");
    expect(resolvePalette("system", false)).toBe("light");
  });

  it("puts each palette on a light or dark base", () => {
    expect(baseOf("beige")).toBe("light");
    expect(baseOf("frost")).toBe("light");
    expect(baseOf("graphite")).toBe("dark");
    expect(baseOf("oled")).toBe("dark");
    expect(baseOf("dusk")).toBe("dark");
    expect(resolveTheme("frost", true)).toBe("light");
    expect(resolveTheme("dusk", false)).toBe("dark");
  });
});
