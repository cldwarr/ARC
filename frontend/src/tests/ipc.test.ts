import { describe, expect, it } from "vitest";
import { isIpcError } from "../services/ipc";

describe("isIpcError", () => {
  it("accepts the backend error shape", () => {
    expect(isIpcError({ code: "persistence", message: "disk full" })).toBe(true);
  });

  it("rejects anything else", () => {
    expect(isIpcError("boom")).toBe(false);
    expect(isIpcError(null)).toBe(false);
    expect(isIpcError({ code: 1, message: "x" })).toBe(false);
  });
});
