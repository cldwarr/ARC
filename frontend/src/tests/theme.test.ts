import { describe, expect, it } from "vitest";
import { resolveTheme } from "../services/theme";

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
