/**
 * ARC Tray, variant B (ADR-0017): the overflow panel — app icons that are
 * not in ARC Dock. Cells update in place; new icons spring in, gone ones fade.
 */
import type { TrayItem } from "@contracts/TrayItem";
import type { TrayState } from "@contracts/TrayState";
import { h } from "../components/dom";
import { afterAnimation, animate } from "../components/motion";
import { arc } from "../services/ipc";
import { bindTrayButton, hiddenItems, trayLabel } from "../tray/tray-input";
import { type QuickView, failFlash } from "./quick-ui";

export function trayOverflowView(): QuickView {
  const grid = h("div", { class: "tray-grid", role: "group", "aria-label": "Скрытые значки" });
  const empty = h("p", { class: "panel-note quick-row" }, "Все значки приложений уже в ARC Dock.");
  const el = h("div", { class: "quick tray-overflow" }, grid, empty);

  const cells = new Map<string, { button: HTMLButtonElement; img: HTMLImageElement; item: TrayItem }>();
  let first = true;

  function cell(item: TrayItem): { button: HTMLButtonElement; img: HTMLImageElement; item: TrayItem } {
    const img = h("img", { class: "tray-img", alt: "", draggable: "false" });
    const button = h("button", { class: "tray-cell", type: "button" }, img);
    const entry = { button, img, item };
    bindTrayButton(
      button,
      () => entry.item.id,
      arc.trayClick,
      () => failFlash(button),
      () => void arc.panelClose().catch(() => undefined),
    );
    return entry;
  }

  function render(state: TrayState): void {
    const items = state.hosting ? hiddenItems(state.items) : [];
    const seen = new Set<string>();
    let prev: HTMLElement | null = null;
    for (const item of items) {
      seen.add(item.id);
      let entry = cells.get(item.id);
      const fresh = !entry;
      if (!entry) {
        entry = cell(item);
        cells.set(item.id, entry);
      }
      entry.item = item;
      if (item.icon && entry.img.getAttribute("src") !== item.icon) entry.img.src = item.icon;
      const label = trayLabel(item);
      entry.button.setAttribute("aria-label", label);
      entry.button.title = label;
      // Re-inserting a node restarts its animations: move only what is out of
      // place (cells fading out do not count).
      let before = entry.button.previousElementSibling;
      while (before?.classList.contains("is-leaving")) before = before.previousElementSibling;
      if (!entry.button.isConnected || before !== prev) {
        if (prev) prev.after(entry.button);
        else grid.prepend(entry.button);
      }
      prev = entry.button;
      if (fresh && !first) {
        animate(entry.button, [{ opacity: 0, scale: "0.5" }, { opacity: 1, scale: "1" }], "spring", "spring");
      }
    }
    for (const [id, entry] of cells) {
      if (seen.has(id)) continue;
      cells.delete(id);
      entry.button.classList.add("is-leaving");
      entry.button.inert = true;
      const fade = animate(entry.button, [{ opacity: 1, scale: "1" }, { opacity: 0, scale: "0.5" }], "base");
      fade?.effect?.updateTiming({ fill: "forwards" });
      afterAnimation(fade, () => entry.button.remove());
    }
    empty.hidden = items.length > 0;
    first = false;
  }

  const ready = (async (): Promise<void> => {
    await arc.onTrayState(render);
    render(await arc.trayState());
  })();

  return {
    title: "Скрытые значки",
    el,
    ready,
    open: () => undefined,
    close: () => undefined,
  };
}
