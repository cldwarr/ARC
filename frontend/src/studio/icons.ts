/** Original line icons for ARC Studio (24×24, currentColor, 1.7 stroke). */

const NS = "http://www.w3.org/2000/svg";

type Shape = Record<string, string>;

function svg(shapes: readonly Shape[], className = "icon"): SVGSVGElement {
  const el = document.createElementNS(NS, "svg");
  el.setAttribute("viewBox", "0 0 24 24");
  el.setAttribute("aria-hidden", "true");
  el.setAttribute("focusable", "false");
  el.setAttribute("class", className);
  for (const attrs of shapes) {
    const tag = attrs["tag"] ?? "path";
    const child = document.createElementNS(NS, tag);
    const filled = attrs["fill"] !== undefined;
    if (!filled) {
      child.setAttribute("fill", "none");
      child.setAttribute("stroke", "currentColor");
      child.setAttribute("stroke-width", "1.7");
      child.setAttribute("stroke-linecap", "round");
      child.setAttribute("stroke-linejoin", "round");
    }
    for (const [k, v] of Object.entries(attrs)) if (k !== "tag") child.setAttribute(k, v);
    el.append(child);
  }
  return el;
}

export const icon = {
  /** ARC's mark: an arc over a floating bar. */
  logo: () =>
    svg([
      { d: "M5 15.5a7 7 0 0 1 14 0", "stroke-width": "2" },
      { d: "M7.5 19h9", "stroke-width": "2" },
    ]),
  home: () => svg([{ d: "M4 10.5 12 4l8 6.5V19a1 1 0 0 1-1 1h-4.5v-5h-5v5H5a1 1 0 0 1-1-1z" }]),
  taskbar: () =>
    svg([
      { tag: "rect", x: "3", y: "4", width: "18", height: "16", rx: "3" },
      { d: "M3 15.5h18M7 18h2M11 18h2" },
    ]),
  dock: () =>
    svg([
      { tag: "rect", x: "3", y: "14", width: "18", height: "6", rx: "3" },
      { tag: "rect", x: "6", y: "5", width: "5", height: "5", rx: "1.5" },
      { tag: "rect", x: "13", y: "5", width: "5", height: "5", rx: "1.5" },
    ]),
  widgets: () =>
    svg([
      { tag: "rect", x: "4", y: "4", width: "7", height: "7", rx: "2" },
      { tag: "rect", x: "13", y: "4", width: "7", height: "7", rx: "3.5" },
      { tag: "rect", x: "4", y: "13", width: "7", height: "7", rx: "2" },
      { tag: "rect", x: "13", y: "13", width: "7", height: "7", rx: "2" },
    ]),
  appearance: () =>
    svg([
      { d: "M12 3.5a8.5 8.5 0 1 0 0 17c1.2 0 1.7-.9 1.4-1.9-.4-1.3.3-2.6 1.7-2.6h1.9a3.5 3.5 0 0 0 3.5-3.5c0-5-4-9-8.5-9z" },
      { tag: "circle", cx: "8", cy: "11", r: "1.2", fill: "currentColor" },
      { tag: "circle", cx: "11", cy: "7.5", r: "1.2", fill: "currentColor" },
      { tag: "circle", cx: "15.5", cy: "8.5", r: "1.2", fill: "currentColor" },
    ]),
  system: () =>
    svg([
      { tag: "circle", cx: "12", cy: "12", r: "3" },
      {
        d: "M12 3v2.2M12 18.8V21M3 12h2.2M18.8 12H21M5.6 5.6l1.6 1.6M16.8 16.8l1.6 1.6M5.6 18.4l1.6-1.6M16.8 7.2l1.6-1.6",
      },
    ]),
  search: () => svg([{ tag: "circle", cx: "11", cy: "11", r: "6" }, { d: "m15.5 15.5 4 4" }]),
  chevronLeft: () => svg([{ d: "m14 6-6 6 6 6" }]),
  chevronRight: () => svg([{ d: "m10 6 6 6-6 6" }]),
  plus: () => svg([{ d: "M12 5v14M5 12h14" }]),
  shield: () =>
    svg([
      { d: "M12 3.5 5 6.5v5c0 4.4 3 7.6 7 9 4-1.4 7-4.6 7-9v-5z" },
      { d: "m9 12 2 2 4-4" },
    ]),
  moon: () => svg([{ d: "M19.5 14.5A8 8 0 0 1 9.5 4.5a8 8 0 1 0 10 10z" }]),
  sun: () =>
    svg([
      { tag: "circle", cx: "12", cy: "12", r: "4" },
      {
        d: "M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4",
      },
    ]),
  restore: () =>
    svg([
      { tag: "rect", x: "3", y: "13", width: "18", height: "7", rx: "2.5" },
      { d: "M12 3v7M8.5 6.5 12 3l3.5 3.5" },
    ]),
  power: () => svg([{ d: "M12 3.5v8" }, { d: "M7 6.5a7 7 0 1 0 10 0" }]),
  minimize: () => svg([{ d: "M6 12h12" }], "icon icon-window"),
  maximize: () => svg([{ tag: "rect", x: "6", y: "6", width: "12", height: "12", rx: "2.5" }], "icon icon-window"),
  unmaximize: () =>
    svg(
      [
        { tag: "rect", x: "5", y: "8", width: "11", height: "11", rx: "2.5" },
        { d: "M8.5 5.5H16a2.5 2.5 0 0 1 2.5 2.5v7.5" },
      ],
      "icon icon-window",
    ),
  close: () => svg([{ d: "m6.5 6.5 11 11M17.5 6.5l-11 11" }], "icon icon-window"),
  arrowRight: () => svg([{ d: "M5 12h14M13 6l6 6-6 6" }]),
};

export type IconName = keyof typeof icon;
