/** Original glyphs for the built-in widgets (20×20, currentColor). */

const NS = "http://www.w3.org/2000/svg";

function svg(paths: ReadonlyArray<Record<string, string>>): SVGSVGElement {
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
};
