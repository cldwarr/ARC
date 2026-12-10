/** Original glyphs for the built-in widgets (20×20, currentColor). */

const NS = "http://www.w3.org/2000/svg";

export function svg(paths: ReadonlyArray<Record<string, string>>): SVGSVGElement {
  const el = document.createElementNS(NS, "svg");
  el.setAttribute("viewBox", "0 0 20 20");
  el.setAttribute("aria-hidden", "true");
  el.setAttribute("focusable", "false");
  el.classList.add("widget-glyph");
  for (const attrs of paths) {
    const tag = attrs["tag"] ?? "path";
    const child = document.createElementNS(NS, tag);
    for (const [k, v] of Object.entries(attrs)) if (k !== "tag") child.setAttribute(k, v);
    el.append(child);
  }
  return el;
}

export const glyph = {
  play: (): SVGSVGElement => svg([{ d: "M6.5 4.5v11l9-5.5z", fill: "currentColor" }]),
  pause: (): SVGSVGElement =>
    svg([
      { tag: "rect", x: "5", y: "4.5", width: "3.5", height: "11", rx: "1", fill: "currentColor" },
      { tag: "rect", x: "11.5", y: "4.5", width: "3.5", height: "11", rx: "1", fill: "currentColor" },
    ]),
  next: (): SVGSVGElement =>
    svg([
      { d: "M4 5v10l7-5z", fill: "currentColor" },
      { d: "M10 5v10l7-5z", fill: "currentColor" },
    ]),
  previous: (): SVGSVGElement =>
    svg([
      { d: "M16 5v10l-7-5z", fill: "currentColor" },
      { d: "M10 5v10l-7-5z", fill: "currentColor" },
    ]),
  /** Two beamed notes: Music while nothing plays. */
  note: (): SVGSVGElement =>
    svg([
      {
        d: "M8 14.5V5.5l8-1.5v9",
        fill: "none",
        stroke: "currentColor",
        "stroke-width": "1.5",
        "stroke-linejoin": "round",
      },
      { tag: "ellipse", cx: "6", cy: "14.6", rx: "2.2", ry: "1.8", fill: "currentColor" },
      { tag: "ellipse", cx: "14", cy: "13.1", rx: "2.2", ry: "1.8", fill: "currentColor" },
    ]),
  /** A pushpin, upright. */
  pin: (): SVGSVGElement =>
    svg([
      {
        d: "M7 3.5h6l-1 4.5 2.5 2.5v1.5h-9V10.5L8 8z",
        fill: "none",
        stroke: "currentColor",
        "stroke-width": "1.4",
        "stroke-linejoin": "round",
      },
      { d: "M10 12v4.5", stroke: "currentColor", "stroke-width": "1.4", "stroke-linecap": "round" },
    ]),
  close: (): SVGSVGElement =>
    svg([
      { d: "M5.5 5.5l9 9M14.5 5.5l-9 9", stroke: "currentColor", "stroke-width": "1.5", "stroke-linecap": "round" },
    ]),
};
