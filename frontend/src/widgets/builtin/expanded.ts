/**
 * Expanded views of the built-in widgets (ARC Panels, ADR-0013). They read
 * the same provider data and use the same formatting as the compact views.
 */
import type { MediaSession } from "@contracts/MediaSession";
import type { WidgetData } from "@contracts/WidgetData";
import type { WidgetInstance } from "@contracts/WidgetInstance";
import { h } from "../../components/dom";
import type { ExpandedContext, ExpandedView } from "../sdk";
import {
  clockLabel,
  memoryAmount,
  mediaVisible,
  offsetSentence,
  percent,
  zoneDate,
  zoneTime,
} from "./format";
import { glyph } from "./glyphs";
import { HISTORY_LENGTH, historyRange, pushSample, sparklinePoints } from "./history";
import { mediaHold, trackChanged } from "./media-hold";

const SVG = "http://www.w3.org/2000/svg";
const SPARK_WIDTH = 288;
const SPARK_HEIGHT = 28;

// ---- System Monitor -----------------------------------------------------------

interface StatRow {
  row: HTMLElement;
  value: HTMLElement;
  detail: HTMLElement;
  fill: HTMLElement;
  line: SVGPolylineElement;
  chart: SVGSVGElement;
  history: number[];
  name: string;
}

function statRow(name: string): StatRow {
  const value = h("span", { class: "stat-value" }, "—");
  const detail = h("span", { class: "stat-detail" });
  const fill = h("span", { class: "meter-fill" });
  const chart = document.createElementNS(SVG, "svg");
  chart.setAttribute("viewBox", `0 0 ${SPARK_WIDTH} ${SPARK_HEIGHT}`);
  chart.setAttribute("preserveAspectRatio", "none");
  chart.setAttribute("aria-hidden", "true");
  chart.classList.add("stat-spark");
  const line = document.createElementNS(SVG, "polyline");
  chart.append(line);
  const row = h(
    "div",
    { class: "stat", role: "group", "aria-label": name },
    h("div", { class: "stat-head" }, h("span", { class: "stat-name" }, name), detail, value),
    h("span", { class: "meter-track stat-meter" }, fill),
    chart,
  );
  return { row, value, detail, fill, line, chart, history: [], name };
}

function setStat(s: StatRow, v: number): void {
  s.value.textContent = percent(v);
  s.fill.style.transform = `scaleX(${Math.min(100, Math.max(0, v)) / 100})`;
  s.row.dataset["high"] = String(v >= 90);
  pushSample(s.history, v);
  s.line.setAttribute("points", sparklinePoints(s.history, SPARK_WIDTH, SPARK_HEIGHT, HISTORY_LENGTH));
  const range = historyRange(s.history);
  if (range) {
    s.chart.parentElement?.setAttribute(
      "title",
      `${s.name} за 2 минуты: от ${percent(range.min)} до ${percent(range.max)}`,
    );
  }
}

export function mountSystemMonitorExpanded(root: HTMLElement): ExpandedView {
  const cpu = statRow("Процессор");
  const memory = statRow("Память");
  const gpu = statRow("Видеокарта");
  gpu.row.hidden = true;
  const status = h("p", { class: "panel-note" }, "Последние 2 минуты");
  root.append(h("div", { class: "stats" }, cpu.row, memory.row, gpu.row), status);

  return {
    update(data: WidgetData) {
      const p = data.payload;
      if (p?.kind === "systemMetrics") {
        setStat(cpu, p.cpuPercent);
        setStat(memory, p.memoryPercent);
        memory.detail.textContent = memoryAmount(p.memoryUsedMb, p.memoryTotalMb);
        gpu.row.hidden = p.gpuPercent === undefined;
        if (p.gpuPercent !== undefined) setStat(gpu, p.gpuPercent);
      }
      status.textContent =
        data.health.state === "failed"
          ? "Монитор системы недоступен"
          : data.health.state === "restarting"
            ? "Монитор системы перезапускается…"
            : data.health.state === "paused"
              ? "На паузе, пока Dock скрыт"
              : "Последние 2 минуты";
    },
  };
}

// ---- Music ------------------------------------------------------------------------

function controlButton(label: string, extra = ""): HTMLButtonElement {
  return h("button", { class: `panel-button ${extra}`.trim(), type: "button", "aria-label": label, title: label });
}

export function mountMediaExpanded(root: HTMLElement, ctx: ExpandedContext): ExpandedView {
  const source = h("span", { class: "media-source" });
  const title = h("span", { class: "media-big-title" });
  const artist = h("span", { class: "media-big-artist" });
  const previous = controlButton("Предыдущий трек");
  previous.append(glyph.previous());
  const playPause = controlButton("Воспроизвести", "is-primary");
  const next = controlButton("Следующий трек");
  next.append(glyph.next());
  const info = h("div", { class: "media-info" }, source, title, artist);
  const controls = h("div", { class: "media-controls" }, previous, playPause, next);
  const empty = h("p", { class: "panel-note" }, "Сейчас ничего не играет");
  root.append(info, controls, empty);

  let session: MediaSession | undefined;
  const hold = mediaHold((shown) => {
    session = shown;
    render();
  });

  const send = (button: HTMLButtonElement, kind: "mediaPlayPause" | "mediaNext" | "mediaPrevious"): void => {
    ctx.command({ kind }).catch(() => {
      button.classList.remove("is-failed");
      void button.offsetWidth;
      button.classList.add("is-failed");
    });
  };

  const renderPlayPause = (playing: boolean): void => {
    const label = playing ? "Пауза" : "Воспроизвести";
    playPause.replaceChildren(playing ? glyph.pause() : glyph.play());
    playPause.setAttribute("aria-label", label);
    playPause.title = label;
  };

  let previousTrack: MediaSession | undefined;
  const swapTargets = [title, artist];
  for (const el of swapTargets) el.addEventListener("animationend", () => el.classList.remove("is-swapping"));

  const render = (): void => {
    const visible = mediaVisible(session);
    info.hidden = !visible;
    controls.hidden = !visible;
    empty.hidden = visible;
    if (!session || !visible) {
      previousTrack = undefined;
      return;
    }
    if (trackChanged(previousTrack, session)) {
      for (const el of swapTargets) {
        el.classList.remove("is-swapping");
        void el.offsetWidth;
        el.classList.add("is-swapping");
      }
    }
    previousTrack = session;
    source.textContent = session.sourceName ?? session.sourceApp;
    title.textContent = session.title.trim() || session.artist.trim();
    artist.textContent = session.title.trim() ? session.artist : "";
    renderPlayPause(session.playback === "playing");
    playPause.disabled = !session.canPlayPause;
    next.disabled = !session.canNext;
    previous.disabled = !session.canPrevious;
  };

  playPause.addEventListener("click", () => {
    if (!session) return;
    renderPlayPause(session.playback !== "playing");
    send(playPause, "mediaPlayPause");
  });
  next.addEventListener("click", () => send(next, "mediaNext"));
  previous.addEventListener("click", () => send(previous, "mediaPrevious"));
  render();

  return {
    update(data: WidgetData) {
      if (data.health.state === "failed") hold.push(undefined);
      else if (data.payload?.kind === "media") hold.push(data.payload.session);
    },
    destroy() {
      hold.destroy();
    },
  };
}

// ---- Clock ------------------------------------------------------------------------

export function mountClockExpanded(root: HTMLElement, ctx: ExpandedContext): ExpandedView {
  const zone = h("span", { class: "clock-zone" });
  const time = h("span", { class: "clock-time" });
  const date = h("span", { class: "clock-date" });
  const diff = h("span", { class: "clock-diff" });
  const local = h("span", { class: "clock-local" });
  root.append(h("div", { class: "clock-panel" }, zone, time, date, diff, local));

  let instance: WidgetInstance = ctx.instance;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const render = (): void => {
    const now = new Date();
    const tz = instance.settings["timeZone"] ?? "UTC";
    zone.textContent = clockLabel(ctx.manifest, instance.settings);
    try {
      time.textContent = zoneTime(now, tz);
      date.textContent = zoneDate(now, tz);
      diff.textContent = offsetSentence(now, tz);
    } catch {
      time.textContent = "—";
      date.textContent = "Часовой пояс недоступен";
      diff.textContent = "";
    }
    local.textContent = `У вас ${now.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" })}`;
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
      render();
    },
    destroy() {
      clearTimeout(timer);
    },
  };
}
