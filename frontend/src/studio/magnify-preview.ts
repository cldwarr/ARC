/**
 * A small ARC Dock in ARC Studio that magnifies under the pointer with the
 * chosen settings (E15), so the arc can be tried before it is felt in the
 * real Dock. Uses the Dock's own magnifier; only the items are stand-ins.
 */
import type { DockMagnify } from "@contracts/DockMagnify";
import { h } from "../components/dom";
import { duration } from "../components/motion";
import { Magnifier } from "../dock/magnifier";

const SVG = "http://www.w3.org/2000/svg";
const ITEMS = 9;
let counter = 0;

function cssNumber(name: string, fallback: number): number {
  const value = Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue(name));
  return Number.isFinite(value) ? value : fallback;
}

function svg<K extends keyof SVGElementTagNameMap>(tag: K, attrs: Record<string, string> = {}): SVGElementTagNameMap[K] {
  const el = document.createElementNS(SVG, tag);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
  return el;
}

export function magnifyPreview(settings: DockMagnify): HTMLElement {
  const id = `mag-fill-${++counter}`;
  const gradient = svg("linearGradient", { id, x1: "0", y1: "0", x2: "0", y2: "1" });
  gradient.append(
    svg("stop", { class: "dock-stop-shine", offset: "0" }),
    svg("stop", { class: "dock-stop-top", offset: "0.04" }),
    svg("stop", { class: "dock-stop-bottom", offset: "1" }),
  );
  const defs = svg("defs");
  defs.append(gradient);
  const path = svg("path", { fill: `url(#${id})` });
  const surface = svg("svg", { class: "mag-surface", "aria-hidden": "true" });
  surface.append(defs, path);

  const items = Array.from({ length: ITEMS }, (_, i) =>
    h("span", { class: "mag-item" }, h("span", { class: `mag-icon mag-icon-${(i % 5) + 1}` })),
  );
  const dock = h("div", { class: "mag-dock" }, ...items);
  dock.prepend(surface as unknown as Node);
  const stage = h(
    "div",
    {
      class: `mag-preview${settings.enabled ? "" : " is-off"}`,
      role: "img",
      "aria-label": settings.enabled
        ? "Предпросмотр: наведите курсор, чтобы увидеть увеличение"
        : "Предпросмотр: увеличение выключено",
    },
    dock,
  );

  const magnifier = new Magnifier({
    dock,
    surface: path,
    row: () => items.map((el) => ({ el, icon: el.firstElementChild as HTMLElement })),
    allowed: () => settings.enabled && duration("spring") > 0,
    restingDock: () => {
      const r = dock.getBoundingClientRect();
      return { x: r.x, y: r.y, width: r.width, height: r.height };
    },
    dockRadius: () => Number.parseFloat(getComputedStyle(dock).borderTopLeftRadius) || 0,
    params: () => ({
      maxScale: cssNumber(`--arc-dock-magnify-${settings.size}`, 1),
      spread: cssNumber(`--arc-dock-magnify-${settings.width}`, 1) * ((items[0]?.offsetWidth ?? 36) + 4),
    }),
    water: () => settings.water,
    envelopeChanged: () => {},
  });
  stage.addEventListener("pointermove", (e) => magnifier.track(e.clientX, e.clientY));
  stage.addEventListener("pointerleave", () => magnifier.leave());
  // Draw the resting shape once laid out.
  new ResizeObserver(() => magnifier.redraw()).observe(dock);
  return stage;
}
