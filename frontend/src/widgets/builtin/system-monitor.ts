/**
 * ARC System Monitor widget: CPU and memory load (and GPU in the tooltip).
 * Data: the `systemMetrics` provider (polling, paused while the Dock is hidden).
 */
import type { WidgetData } from "@contracts/WidgetData";
import type { WidgetInstance } from "@contracts/WidgetInstance";
import { h } from "../../components/dom";
import type { CompactView, WidgetContext, WidgetDefinition } from "../sdk";
import { metricsLabel, percent } from "./format";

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

export const systemMonitorWidget: WidgetDefinition = {
  id: "arc.system-monitor",
  mountCompact(root: HTMLElement, ctx: WidgetContext): CompactView {
    const cpu = meter("ЦП");
    const memory = meter("ОЗУ");
    const box = h("div", { class: "widget-lines widget-meters", role: "img" }, cpu.row, memory.row);
    root.append(box);
    ctx.tooltip(box);

    const applySize = (instance: WidgetInstance): void => {
      memory.row.hidden = instance.size === "s";
      box.dataset["size"] = instance.size;
    };
    applySize(ctx.instance);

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
          setMeter(cpu, p.cpuPercent);
          setMeter(memory, p.memoryPercent);
          describe(metricsLabel(p));
        }
        if (health.state === "failed") {
          setMeter(cpu, undefined);
          setMeter(memory, undefined);
          describe("Монитор системы недоступен");
        } else if (health.state === "restarting") {
          describe("Монитор системы перезапускается…");
        }
      },
      configure(instance: WidgetInstance) {
        ctx.layout(() => applySize(instance));
      },
    };
  },
};
