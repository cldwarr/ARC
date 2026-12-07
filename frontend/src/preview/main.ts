/**
 * ARC Dock window previews (ADR-0012). This page draws the card: app icon,
 * window titles, close buttons. DWM draws the live thumbnails into the
 * boxes it reports to ARC Core. The window never takes focus.
 */
import "@fontsource-variable/inter";
import "../styles/base.css";
import "./preview.css";

import type { ArcConfig } from "@contracts/ArcConfig";
import type { PreviewContent } from "@contracts/PreviewContent";
import type { PreviewSlot } from "@contracts/PreviewSlot";
import { h } from "../components/dom";
import { arc, forwardErrorsToLog } from "../services/ipc";
import { applyReducedMotion, applyTheme } from "../services/theme";
import { type PreviewMetrics, cardLeft, fitSlot, tileSizes } from "./layout";

const ICON_ORIGIN = "http://arc-icon.localhost";
const ICON_SIZE = 16;

const found = document.querySelector<HTMLElement>(".preview-card");
if (!found) throw new Error("preview markup is missing .preview-card");
const card: HTMLElement = found;

function cssPx(name: string): number {
  const value = Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue(name));
  return Number.isFinite(value) ? value : 0;
}

function metrics(): PreviewMetrics {
  return {
    thumbHeight: cssPx("--arc-preview-thumb-height"),
    thumbMin: cssPx("--arc-preview-thumb-min"),
    thumbMax: cssPx("--arc-preview-thumb-max"),
    gap: cssPx("--arc-preview-gap"),
    padding: cssPx("--arc-preview-padding"),
    margin: cssPx("--arc-preview-margin"),
  };
}

const CLOSE_GLYPH =
  '<svg viewBox="0 0 10 10" aria-hidden="true" focusable="false"><path d="M1 1l8 8M9 1l-8 8" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/></svg>';

function tile(content: PreviewContent, index: number, size: { width: number; height: number }): HTMLElement {
  const win = content.windows[index];
  if (!win) throw new Error("no window");
  const px = Math.round(ICON_SIZE * window.devicePixelRatio);
  const icon = content.icon
    ? h("img", {
        alt: "",
        draggable: "false",
        src: `${ICON_ORIGIN}/${content.icon}/${px}?v=${encodeURIComponent(content.iconVersion)}`,
      })
    : null;
  const title = win.title.trim() || content.appName;
  const close = h("button", { class: "preview-close", type: "button", "aria-label": `Закрыть «${title}»` });
  close.innerHTML = CLOSE_GLYPH; // constant markup, no data
  const thumb = h("div", { class: "preview-thumb" });
  thumb.style.width = `${size.width}px`;
  thumb.style.height = `${size.height}px`;
  const el = h(
    "div",
    { class: "preview-tile", role: "listitem", title },
    h("div", { class: "preview-title" }, icon, h("span", {}, title), close),
    thumb,
  );
  el.style.width = `${size.width}px`;
  el.dataset["id"] = String(win.id);

  el.addEventListener("click", () => {
    arc.previewActivate(win.id).catch(() => undefined);
  });
  // Middle click closes, as on the Windows taskbar.
  el.addEventListener("auxclick", (event) => {
    if (event.button === 1) arc.previewClose(win.id).catch(() => undefined);
  });
  close.addEventListener("click", (event) => {
    event.stopPropagation();
    arc.previewClose(win.id).catch(() => undefined);
  });
  return el;
}

function show(content: PreviewContent): void {
  const m = metrics();
  const sizes = tileSizes(
    content.windows.map((w) => w.aspect),
    window.innerWidth,
    m,
  );
  const tiles = sizes.map((size, i) => tile(content, i, size));
  card.replaceChildren(...tiles);
  card.setAttribute("aria-label", content.appName);
  card.classList.toggle("is-appearing", content.appear);
  card.hidden = false;

  // Synchronous layout: measured before the first paint of this content.
  const width = card.offsetWidth;
  card.style.left = `${cardLeft(content.anchorX, width, window.innerWidth, m.margin)}px`;
  const box = card.getBoundingClientRect();
  const slots: PreviewSlot[] = tiles.map((el, i) => {
    const thumb = el.querySelector<HTMLElement>(".preview-thumb");
    const r = (thumb ?? el).getBoundingClientRect();
    const rect = fitSlot({ x: r.x, y: r.y, width: r.width, height: r.height }, content.windows[i]?.aspect);
    return { id: content.windows[i]?.id ?? 0, rect };
  });
  arc
    .previewLayout({
      seq: content.seq,
      card: { x: box.x, y: box.y, width: box.width, height: box.height },
      radius: Number.parseFloat(getComputedStyle(card).borderTopLeftRadius) || 0,
      slots,
    })
    .catch((e: unknown) => void arc.log("warn", `preview_layout failed: ${String(e)}`));
}

function hide(): void {
  card.hidden = true;
  card.classList.remove("is-appearing");
  card.replaceChildren();
}

card.addEventListener("pointerenter", () => void arc.previewHover(true).catch(() => undefined));
card.addEventListener("pointerleave", () => void arc.previewHover(false).catch(() => undefined));

let stopFollowingTheme = (): void => {};
function applyAppearance(config: ArcConfig): void {
  stopFollowingTheme();
  stopFollowingTheme = applyTheme(config.appearance.theme);
  applyReducedMotion(config.appearance.reduceMotion);
}

async function main(): Promise<void> {
  forwardErrorsToLog();
  applyAppearance(await arc.getConfig());
  await arc.onConfigChanged(applyAppearance);
  await arc.onPreviewContent(show);
  await arc.onPreviewHidden(hide);
}

void main();
