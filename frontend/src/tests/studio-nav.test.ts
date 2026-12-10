import { describe, expect, it } from "vitest";
import { PAGES, SEARCH_INDEX, pageOf, searchSettings, stepPage, widgetAnchor } from "../studio/nav";

describe("ARC Studio sections", () => {
  it("falls back to Home for an unknown or missing page", () => {
    expect(pageOf("dock").id).toBe("dock");
    expect(pageOf("nope").id).toBe("home");
    expect(pageOf(null).id).toBe("home");
  });

  it("steps through the sections with wrap-around", () => {
    expect(stepPage("home", 1)).toBe(PAGES[1]?.id);
    expect(stepPage("home", -1)).toBe(PAGES[PAGES.length - 1]?.id);
    expect(stepPage(PAGES[PAGES.length - 1]?.id ?? "home", 1)).toBe("home");
  });

  it("names widget anchors the way the Widgets page does", () => {
    expect(widgetAnchor("arc.system-monitor")).toBe("widget-arc-system-monitor");
    expect(widgetAnchor("Some.Widget_1")).toBe("widget-some-widget-1");
  });
});

describe("searchSettings", () => {
  it("finds nothing for an empty query", () => {
    expect(searchSettings("   ")).toEqual([]);
  });

  it("finds by label, keyword and page name, label matches first", () => {
    expect(searchSettings("безопасный")[0]?.label).toBe("Безопасный режим");
    expect(searchSettings("cpu")[0]?.label).toBe("Монитор системы");
    expect(searchSettings("мониторы")[0]?.label).toBe("Мониторы");
  });

  it("ignores case and ё", () => {
    expect(searchSettings("ТЁМНАЯ")[0]?.label).toBe("Тема");
    expect(searchSettings("темная")[0]?.label).toBe("Тема");
  });

  it("needs every word to match", () => {
    expect(searchSettings("тема процессор")).toEqual([]);
    expect(searchSettings("панель вернуть")[0]?.anchor).toBe("taskbar-restore");
  });

  it("points every entry at a real section", () => {
    for (const entry of SEARCH_INDEX) expect(PAGES.some((p) => p.id === entry.page)).toBe(true);
  });
});
