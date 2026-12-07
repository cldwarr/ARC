import { describe, expect, it } from "vitest";
import type { GuardStatus } from "@contracts/GuardStatus";
import { LEVELS, guardSummary, levelLabel, recoveryHints } from "../studio/guard";

const base: GuardStatus = {
  configured: "coexist",
  applied: "coexist",
  safeMode: false,
  recovered: false,
};

describe("guard texts", () => {
  it("has one option per level", () => {
    expect(LEVELS.map((l) => l.value)).toEqual(["coexist", "autoHide", "hidden"]);
    expect(levelLabel("autoHide")).toBe("Автоскрытие");
  });

  it("summarises the applied level", () => {
    const summary = guardSummary({ ...base, configured: "hidden", applied: "hidden" });
    expect(summary.state).toBe("Сейчас: Скрыть");
    expect(summary.notes).toEqual([]);
  });

  it("explains a fallback", () => {
    const summary = guardSummary({ ...base, configured: "hidden", applied: "autoHide" });
    expect(summary.notes[0]).toContain("«Скрыть»");
    expect(summary.notes[0]).toContain("«Автоскрытие»");
  });

  it("mentions Safe Mode and recovery instead of a fallback", () => {
    const summary = guardSummary({ ...base, configured: "hidden", safeMode: true, recovered: true });
    expect(summary.notes).toHaveLength(2);
    expect(summary.notes[0]).toContain("Прошлый сеанс");
    expect(summary.notes[1]).toContain("Безопасный режим");
  });

  it("lists available recovery paths", () => {
    expect(recoveryHints(base)).toHaveLength(1);
    const all = recoveryHints({
      ...base,
      recoveryHotkey: "Ctrl+Alt+Shift+T",
      recoveryShortcut: "C:\\x.lnk",
    });
    expect(all).toHaveLength(3);
    expect(all[0]).toContain("Ctrl+Alt+Shift+T");
  });
});
