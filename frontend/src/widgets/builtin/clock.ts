/** ARC Clock widget: the time in another time zone. Frontend only. */
import type { WidgetInstance } from "@contracts/WidgetInstance";
import { h } from "../../components/dom";
import type { CompactView, WidgetContext, WidgetDefinition } from "../sdk";
import { clockLabel, offsetFromLocal, zoneFull, zoneTime } from "./format";

export const clockWidget: WidgetDefinition = {
  id: "arc.clock",
  mountCompact(root: HTMLElement, ctx: WidgetContext): CompactView {
    const label = h("span", { class: "widget-label" });
    const time = h("span", { class: "widget-value" });
    const box = h("div", { class: "widget-lines widget-clock" }, label, time);
    root.append(box);
    ctx.tooltip(box);

    let instance = ctx.instance;
    let timer: ReturnType<typeof setTimeout> | undefined;

    const render = (): void => {
      const now = new Date();
      const zone = instance.settings["timeZone"] ?? "UTC";
      const name = clockLabel(ctx.manifest, instance.settings);
      let shown: string;
      let full: string;
      try {
        shown = zoneTime(now, zone);
        full = `${name}: ${zoneFull(now, zone)} (${offsetFromLocal(now, zone)})`;
      } catch {
        // An unknown zone in this WebView: say so instead of a wrong time.
        shown = "—";
        full = `${name}: часовой пояс недоступен`;
      }
      label.textContent = instance.size === "m" ? `${name}, ${safeOffset(now, zone)}` : name;
      time.textContent = shown;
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

function safeOffset(now: Date, zone: string): string {
  try {
    return offsetFromLocal(now, zone);
  } catch {
    return "";
  }
}
