/**
 * ARC System Monitor widget: CPU, memory and GPU load.
 * Data: the `systemMetrics` provider (polling, paused while the Dock is hidden).
 *
 * Sizes (E14): 1×1 the CPU, 2×1 adds memory, 3×1 adds the GPU (a dash
 * where Windows reports none). Look: rings or bars (setting).
 */
import type { WidgetData } from "@contracts/WidgetData";
import type { WidgetInstance } from "@contracts/WidgetInstance";
import { h } from "../../components/dom";
import type { CompactView, WidgetContext, WidgetDefinition } from "../sdk";
import { mountSystemMonitorExpanded } from "./expanded";
import { cellsOf, metricsLabel, percent } from "./format";
import { type Gauge, gauge } from "./visuals";

interface Meter {
  row: HTMLElement;
  fill: HTMLElement;
  value: HTMLElement;
}

function meter(name: string): Meter {
  const fill = h("span", { class: "meter-fill" });
  const value = h("span", { class: "meter-value" }, "—");
  const row = h(
    "span",
    { class: "meter" },
    h("span", { class: "meter-name" }, name),
    h("span", { class: "meter-track" }, fill),
    value,
  );
  return { row, fill, value };
}

function setMeter(m: Meter, value: number | undefined): void {
  m.value.textContent = value === undefined ? "—" : percent(value);
  m.fill.style.transform = `scaleX(${value === undefined ? 0 : Math.min(100, Math.max(0, value)) / 100})`;
  m.row.dataset["high"] = String(value !== undefined && value >= 90);
}

const NAMES = ["ЦП", "ОЗУ", "ГП"] as const;

export const systemMonitorWidget: WidgetDefinition = {
  id: "arc.system-monitor",
  mountExpanded: (root) => mountSystemMonitorExpanded(root),
  mountCompact(root: HTMLElement, ctx: WidgetContext): CompactView {
    const gauges: Gauge[] = NAMES.map((n) => gauge(n));
    const meters: Meter[] = NAMES.map((n) => meter(n));
    const rings = h("div", { class: "widget-gauges" }, ...gauges.map((g) => g.el));
    const bars = h("div", { class: "widget-lines widget-meters" }, ...meters.map((m) => m.row));
    const box = h("div", { class: "widget-tile widget-monitor", role: "img" }, rings, bars);
    root.append(box);
    ctx.tooltip(box);

    const apply = (instance: WidgetInstance): void => {
      const shown = cellsOf(instance.size);
      const style = instance.settings["style"] === "bars" ? "bars" : "rings";
      box.dataset["size"] = instance.size;
      box.dataset["style"] = style;
      rings.hidden = style !== "rings";
      bars.hidden = style !== "bars";
      gauges.forEach((g, i) => (g.el.hidden = i >= shown));
      meters.forEach((m, i) => (m.row.hidden = i >= shown));
    };
    apply(ctx.instance);

    const set = (values: ReadonlyArray<number | undefined>): void => {
      values.forEach((v, i) => {
        gauges[i]?.set(v);
        const m = meters[i];
        if (m) setMeter(m, v);
      });
    };

    const describe = (text: string): void => {
      box.dataset["tooltip"] = text;
      box.setAttribute("aria-label", text);
      ctx.tooltipChanged(box);
    };
    describe("Монитор системы: нет данных");

    return {
      update(data: WidgetData) {
        const health = data.health;
        box.dataset["state"] = health.state;
        const p = data.payload;
        if (p?.kind === "systemMetrics") {
          set([p.cpuPercent, p.memoryPercent, p.gpuPercent]);
          describe(metricsLabel(p));
        }
        if (health.state === "failed") {
          set([undefined, undefined, undefined]);
          describe("Монитор системы недоступен");
        } else if (health.state === "restarting") {
          describe("Монитор системы перезапускается…");
        }
      },
      configure(instance: WidgetInstance) {
        ctx.layout(() => apply(instance));
      },
    };
  },
};
