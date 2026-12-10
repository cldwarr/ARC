/**
 * ARC Tray, variant B (ADR-0017): pointer and keyboard input on an app's
 * notification-area icon, passed on to the app as Explorer would.
 */
import type { TrayClickKind } from "@contracts/TrayClickKind";
import type { TrayItem } from "@contracts/TrayItem";

/** What a tray icon is called: its tooltip, else the app. */
export function trayLabel(item: Pick<TrayItem, "tooltip" | "app">): string {
  const tip = item.tooltip.replace(/\s+/g, " ").trim();
  return tip || item.app || "Значок приложения";
}

/** Icons the Dock shows: in the Dock and with an image. */
export function dockedItems(items: readonly TrayItem[]): TrayItem[] {
  return items.filter((i) => i.inDock && i.icon);
}

/** Icons the overflow panel shows. */
export function hiddenItems(items: readonly TrayItem[]): TrayItem[] {
  return items.filter((i) => !i.inDock && i.icon);
}

/**
 * Wires `button` so its clicks reach the icon's app. `id` is read at event
 * time (the button is reused while the icon lives). `after` runs after a
 * click that activates the app (to close the overflow panel, for example).
 */
export function bindTrayButton(
  button: HTMLElement,
  id: () => string,
  send: (id: string, kind: TrayClickKind) => Promise<void>,
  failed: () => void,
  after?: (kind: TrayClickKind) => void,
): void {
  const fire = (kind: TrayClickKind): void => {
    send(id(), kind).catch(failed);
    if (kind !== "hover" && kind !== "middle") after?.(kind);
  };
  // detail 0: Enter or Space on the focused button.
  button.addEventListener("click", (e) => fire(e.detail === 0 ? "key" : "left"));
  button.addEventListener("dblclick", () => fire("double"));
  button.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    fire("right");
  });
  button.addEventListener("auxclick", (e) => {
    if (e.button !== 1) return;
    e.preventDefault();
    fire("middle");
  });
  button.addEventListener("pointerenter", () => {
    send(id(), "hover").catch(() => undefined);
  });
}
