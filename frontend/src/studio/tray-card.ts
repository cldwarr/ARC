/**
 * ARC Studio → ARC Dock → «Трей» (E18, ADR-0017): switch ARC Tray (variant
 * B) on or off and choose which app icons ARC Dock shows.
 */
import type { TrayConfig } from "@contracts/TrayConfig";
import type { TrayItem } from "@contracts/TrayItem";
import type { TrayState } from "@contracts/TrayState";
import { h } from "../components/dom";
import { trayLabel } from "../tray/tray-input";

/** Only what the card shows: icon images update often, the card need not. */
export interface TrayRow {
  id: string;
  pinId: string;
  label: string;
  icon: string | undefined;
  inDock: boolean;
}

export interface TrayView {
  hosting: boolean;
  rows: readonly TrayRow[];
}

/** Rows sorted by name, one per pin id (an app may register an icon twice). */
export function trayView(state: TrayState): TrayView {
  const rows = new Map<string, TrayRow>();
  for (const item of state.items as TrayItem[]) {
    if (!item.icon || rows.has(item.pinId)) continue;
    rows.set(item.pinId, {
      id: item.id,
      pinId: item.pinId,
      label: trayLabel(item),
      icon: item.icon,
      inDock: item.inDock,
    });
  }
  return {
    hosting: state.hosting,
    rows: [...rows.values()].sort((a, b) => a.label.localeCompare(b.label, "ru")),
  };
}

/** Same rows, ignoring icon images (a changing image does not re-render Studio). */
export function sameTrayView(a: TrayView | null, b: TrayView): boolean {
  if (!a || a.hosting !== b.hosting || a.rows.length !== b.rows.length) return false;
  return a.rows.every((r, i) => {
    const o = b.rows[i];
    return o !== undefined && r.pinId === o.pinId && r.label === o.label && r.inDock === o.inDock;
  });
}

/** Pins `pinId` in ARC Dock or takes it out. */
export function togglePin(tray: TrayConfig, pinId: string, show: boolean): TrayConfig {
  const pinned = tray.pinned.filter((p) => p !== pinId);
  return { ...tray, pinned: show ? [...pinned, pinId] : pinned };
}

export function trayRows(
  tray: TrayConfig,
  view: TrayView | null,
  safeMode: boolean,
  onChange: (next: TrayConfig) => void,
): HTMLElement {
  if (!tray.host) {
    return h("p", { class: "card-note" }, "Значки приложений показывает трей Windows.");
  }
  if (safeMode) {
    return h("p", { class: "card-note" }, "В безопасном режиме свой трей ARC выключен — значки в трее Windows.");
  }
  if (!view || !view.hosting) {
    return h("p", { class: "card-note" }, "Свой трей запускается…");
  }
  if (view.rows.length === 0) {
    return h("p", { class: "card-note" }, "Сейчас ни одно приложение не показывает значок в трее.");
  }
  const list = h("ul", { class: "tray-list", "aria-label": "Значки приложений" });
  for (const row of view.rows) {
    const pinned = tray.pinned.includes(row.pinId);
    // Shown by Windows' own «show on taskbar» setting: ARC follows it.
    const byWindows = row.inDock && !pinned;
    const toggle = h(
      "button",
      {
        class: "chip tray-toggle",
        type: "button",
        role: "switch",
        "aria-checked": String(row.inDock),
        "aria-label": `Показывать в ARC Dock: ${row.label}`,
        disabled: byWindows,
        title: byWindows ? "Показан по параметрам Windows («Значки на панели задач»)" : undefined,
      },
      row.inDock ? "В Dock" : "Скрыт",
    );
    toggle.addEventListener("click", () => onChange(togglePin(tray, row.pinId, !row.inDock)));
    list.append(
      h(
        "li",
        { class: "tray-row" },
        h("img", { class: "tray-row-icon", src: row.icon, alt: "", draggable: "false" }),
        h("span", { class: "tray-row-label" }, row.label),
        toggle,
      ),
    );
  }
  return list;
}
