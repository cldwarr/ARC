/**
 * Small pictures for the built-in compact views (E14): load rings and an
 * analog clock face. Neutral ink only (currentColor), no accent; values that
 * need attention get weight, not colour.
 */
import { h } from "../../components/dom";
import { gaugeText, ringOffset } from "./format";

const NS = "http://www.w3.org/2000/svg";
/** Gauge geometry in its own 28×28 box. */
const RING_R = 11.5;
const RING_C = 2 * Math.PI * RING_R;

function svgEl<K extends keyof SVGElementTagNameMap>(
  tag: K,
  attrs: Record<string, string | number>,
): SVGElementTagNameMap[K] {
  const el = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, String(v));
  return el;
}

function svgBox(cls: string): SVGSVGElement {
  const el = svgEl("svg", { viewBox: "0 0 28 28", "aria-hidden": "true", focusable: "false" });
  el.classList.add(cls);
  return el;
}

export interface Gauge {
  el: HTMLElement;
  set(value: number | undefined): void;
}

/** A ring that fills with the load, the number inside, the name below. */
export function gauge(name: string): Gauge {
  const svg = svgBox("gauge-ring");
  svg.append(
    svgEl("circle", { class: "gauge-track", cx: 14, cy: 14, r: RING_R }),
    svgEl("circle", {
      class: "gauge-fill",
      cx: 14,
      cy: 14,
      r: RING_R,
      "stroke-dasharray": RING_C.toFixed(2),
      "stroke-dashoffset": RING_C.toFixed(2),
    }),
  );
  const fill = svg.lastElementChild as SVGCircleElement;
  const value = h("span", { class: "gauge-value" }, "—");
  const el = h(
    "span",
    { class: "gauge" },
    h("span", { class: "gauge-dial" }, svg, value),
    h("span", { class: "gauge-name" }, name),
  );
  return {
    el,
    set(v) {
      value.textContent = gaugeText(v);
      fill.style.strokeDashoffset = String(ringOffset(v ?? 0, RING_C));
      el.dataset["high"] = String(v !== undefined && v >= 90);
    },
  };
}

export interface ClockFace {
  el: SVGSVGElement;
  set(hour: number, minute: number): void;
}

/** An analog face: four marks, two hands. Angles in degrees from 12 o'clock. */
export function clockFace(): ClockFace {
  const el = svgBox("clock-face");
  el.append(svgEl("circle", { class: "face-rim", cx: 14, cy: 14, r: 12.5 }));
  for (const a of [0, 90, 180, 270]) {
    el.append(
      svgEl("line", { class: "face-mark", x1: 14, y1: 3.6, x2: 14, y2: 5.4, transform: `rotate(${a} 14 14)` }),
    );
  }
  const hourHand = svgEl("line", { class: "face-hour", x1: 14, y1: 14, x2: 14, y2: 8.2 });
  const minuteHand = svgEl("line", { class: "face-minute", x1: 14, y1: 14, x2: 14, y2: 5.2 });
  el.append(hourHand, minuteHand, svgEl("circle", { class: "face-pin", cx: 14, cy: 14, r: 1.3 }));
  return {
    el,
    set(hour, minute) {
      hourHand.setAttribute("transform", `rotate(${hour.toFixed(1)} 14 14)`);
      minuteHand.setAttribute("transform", `rotate(${minute.toFixed(1)} 14 14)`);
    },
  };
}
