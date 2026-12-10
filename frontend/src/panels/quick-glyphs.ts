/** Original glyphs of the ARC Quick panels (20×20, currentColor). */
import { svg } from "../widgets/builtin/glyphs";

const stroke = { fill: "none", stroke: "currentColor", "stroke-width": "1.5", "stroke-linecap": "round", "stroke-linejoin": "round" };

export const quickGlyph = {
  /** Speaker with 0–3 waves; level 0 draws a cross (muted). */
  speaker: (level: 0 | 1 | 2 | 3): SVGSVGElement => {
    const parts: Array<Record<string, string>> = [
      { d: "M3.5 8h2.5l4-3.2v10.4l-4-3.2H3.5z", ...stroke, fill: "currentColor", "fill-opacity": "0.18" },
    ];
    if (level === 0) {
      parts.push({ d: "M13 8l4 4M17 8l-4 4", ...stroke });
    } else {
      parts.push({ d: "M12.6 8.2a2.6 2.6 0 0 1 0 3.6", ...stroke });
      if (level >= 2) parts.push({ d: "M14.6 6.4a5.2 5.2 0 0 1 0 7.2", ...stroke });
      if (level >= 3) parts.push({ d: "M16.6 4.6a7.8 7.8 0 0 1 0 10.8", ...stroke });
    }
    return svg(parts);
  },
  /** Wi‑Fi fan with `bars` (0–4) lit; the rest faint. */
  wifi: (bars: number): SVGSVGElement => {
    const arcs = [
      "M10 15.6a0.1 0.1 0 0 1 0 0",
      "M7.7 13.3a3.3 3.3 0 0 1 4.6 0",
      "M5.1 10.7a6.9 6.9 0 0 1 9.8 0",
      "M2.5 8a10.6 10.6 0 0 1 15 0",
    ];
    const parts: Array<Record<string, string>> = [
      { tag: "circle", cx: "10", cy: "15.6", r: "1.1", fill: "currentColor", opacity: bars >= 1 ? "1" : "0.3" },
    ];
    arcs.slice(1).forEach((d, i) => parts.push({ d, ...stroke, opacity: bars >= i + 2 ? "1" : "0.3" }));
    return svg(parts);
  },
  lock: (): SVGSVGElement =>
    svg([
      { tag: "rect", x: "5.5", y: "9", width: "9", height: "7", rx: "1.6", ...stroke },
      { d: "M7.5 9V7a2.5 2.5 0 0 1 5 0v2", ...stroke },
    ]),
  bluetooth: (): SVGSVGElement => svg([{ d: "M6.5 6.5l7 7-3.5 3V3.5l3.5 3-7 7", ...stroke }]),
  airplane: (): SVGSVGElement =>
    svg([
      {
        d: "M10 2.8c.8 0 1.3.8 1.3 1.8v3.8l5.2 3.1v1.6l-5.2-1.5v3.2l1.7 1.3v1.3L10 16.6l-3 .8v-1.3l1.7-1.3v-3.2l-5.2 1.5v-1.6l5.2-3.1V4.6c0-1 .5-1.8 1.3-1.8z",
        ...stroke,
        "stroke-width": "1.3",
      },
    ]),
  check: (): SVGSVGElement => svg([{ d: "M5 10.5l3.2 3.2L15 7", ...stroke, "stroke-width": "1.8" }]),
  device: (): SVGSVGElement =>
    svg([
      { tag: "rect", x: "5", y: "3", width: "10", height: "14", rx: "2", ...stroke },
      { tag: "circle", cx: "10", cy: "11.5", r: "2.6", ...stroke },
      { tag: "circle", cx: "10", cy: "6", r: "0.9", fill: "currentColor" },
    ]),
  gear: (): SVGSVGElement =>
    svg([
      { tag: "circle", cx: "10", cy: "10", r: "2.4", ...stroke },
      {
        d: "M10 3v1.8M10 15.2V17M17 10h-1.8M4.8 10H3M14.95 5.05l-1.27 1.27M6.32 13.68l-1.27 1.27M14.95 14.95l-1.27-1.27M6.32 6.32 5.05 5.05",
        ...stroke,
      },
    ]),
  ethernet: (): SVGSVGElement =>
    svg([
      { tag: "rect", x: "3.5", y: "4", width: "13", height: "8.5", rx: "1.5", ...stroke },
      { d: "M10 12.5v3.5M6.5 16h7", ...stroke },
    ]),
  app: (): SVGSVGElement => svg([{ tag: "rect", x: "4", y: "4", width: "12", height: "12", rx: "3", ...stroke }]),
};
