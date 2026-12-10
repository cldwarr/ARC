import { describe, expect, it } from "vitest";
import type { TrayItem } from "@contracts/TrayItem";
import { dockedItems, hiddenItems, trayLabel } from "../tray/tray-input";
import { sameTrayView, togglePin, trayView } from "../studio/tray-card";

function item(id: string, extra: Partial<TrayItem> = {}, noIcon = false): TrayItem {
  const out: TrayItem = {
    id,
    pinId: `${id}.exe|1`,
    tooltip: "",
    app: id,
    icon: `http://arc-icon.localhost/tray/${id}/32?v=1`,
    inDock: false,
    ...extra,
  };
  if (noIcon) delete out.icon;
  return out;
}

describe("ARC Tray icons", () => {
  it("labels an icon by its tooltip, else by its app", () => {
    expect(trayLabel({ tooltip: "  Telegram\n3 новых  ", app: "Telegram" })).toBe("Telegram 3 новых");
    expect(trayLabel({ tooltip: "", app: "steam" })).toBe("steam");
    expect(trayLabel({ tooltip: " ", app: "" })).toBe("Значок приложения");
  });

  it("splits icons between the Dock and the overflow, skipping ones without an image", () => {
    const items = [item("a", { inDock: true }), item("b"), item("c", {}, true)];
    expect(dockedItems(items).map((i) => i.id)).toEqual(["a"]);
    expect(hiddenItems(items).map((i) => i.id)).toEqual(["b"]);
  });

  it("pins and unpins without duplicates", () => {
    const tray = { host: true, pinned: ["x"] };
    expect(togglePin(tray, "y", true).pinned).toEqual(["x", "y"]);
    expect(togglePin(tray, "x", true).pinned).toEqual(["x"]);
    expect(togglePin(tray, "x", false).pinned).toEqual([]);
  });

  it("lists one row per app icon, by name, ignoring image changes", () => {
    const view = trayView({
      hosting: true,
      items: [item("zoom", { tooltip: "Zoom" }), item("arc", { tooltip: "ARC" }), item("dup", { pinId: "arc.exe|1" })],
    });
    expect(view.rows.map((r) => r.label)).toEqual(["ARC", "Zoom"]);
    const later = trayView({
      hosting: true,
      items: [item("zoom", { tooltip: "Zoom", icon: "v=2" }), item("arc", { tooltip: "ARC" })],
    });
    expect(sameTrayView(view, later)).toBe(true);
    expect(sameTrayView(view, { ...later, hosting: false })).toBe(false);
  });
});
