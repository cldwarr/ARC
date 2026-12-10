/**
 * ARC Clock widget: the time in another time zone. Frontend only.
 *
 * Sizes (E14): 1×1 the face (or the time), 2×1 adds the time and the city,
 * 3×1 also the offset from local time. Face: hands or digits (setting).
 */
import type { WidgetInstance } from "@contracts/WidgetInstance";
import { h } from "../../components/dom";
import type { CompactView, WidgetContext, WidgetDefinition } from "../sdk";
import { mountClockExpanded } from "./expanded";
import { clockLabel, handAngles, offsetFromLocal, zoneFull, zoneTime } from "./format";
import { clockFace } from "./visuals";

export const clockWidget: WidgetDefinition = {
  id: "arc.clock",
  mountExpanded: mountClockExpanded,
  mountCompact(root: HTMLElement, ctx: WidgetContext): CompactView {
    const face = clockFace();
    const label = h("span", { class: "widget-label" });
    const time = h("span", { class: "widget-value" });
    const lines = h("div", { class: "widget-lines widget-clock-lines" }, time, label);
    const box = h("div", { class: "widget-tile widget-clock" }, face.el, lines);
    root.append(box);
    ctx.tooltip(box);

    let instance = ctx.instance;
    let timer: ReturnType<typeof setTimeout> | undefined;

    const render = (): void => {
      const now = new Date();
      const zone = instance.settings["timeZone"] ?? "UTC";
      const name = clockLabel(ctx.manifest, instance.settings);
      const analog = (instance.settings["face"] ?? "analog") === "analog";
      let shown: string;
      let full: string;
      let offset = "";
      try {
        shown = zoneTime(now, zone);
        offset = offsetFromLocal(now, zone);
        full = `${name}: ${zoneFull(now, zone)} (${offset})`;
        const hands = handAngles(now, zone);
        face.set(hands.hour, hands.minute);
      } catch {
        // An unknown zone in this WebView: say so instead of a wrong time.
        shown = "—";
        full = `${name}: часовой пояс недоступен`;
      }
      box.dataset["size"] = instance.size;
      box.dataset["face"] = analog ? "analog" : "digital";
      // 1×1 digital: the time with the city under it; with hands, the face only.
      lines.hidden = analog && instance.size === "s";
      time.textContent = shown;
      label.textContent = instance.size === "l" && offset ? `${name} · ${offset}` : name;
      box.dataset["tooltip"] = full;
      box.setAttribute("aria-label", full);
      ctx.tooltipChanged(box);
    };

    const schedule = (): void => {
      const now = new Date();
      const wait = 60_000 - (now.getSeconds() * 1000 + now.getMilliseconds()) + 50;
      timer = setTimeout(() => {
        render();
        schedule();
      }, wait);
    };

    render();
    schedule();

    return {
      configure(next: WidgetInstance) {
        instance = next;
        ctx.layout(render);
      },
      destroy() {
        clearTimeout(timer);
      },
    };
  },
};
