/**
 * ARC Dock — Phase 3 prototype: Start, pinned apps, clock.
 *
 * The window never takes focus (WS_EX_NOACTIVATE), so the Dock is mouse-driven
 * for now; keyboard access arrives with a global hotkey in a later phase.
 */
import "@fontsource-variable/inter";
import "../styles/base.css";
import "./dock.css";

import type { ArcConfig } from "@contracts/ArcConfig";
import type { DockLayout } from "@contracts/DockLayout";
import type { DockPinnedItem } from "@contracts/DockPinnedItem";
import type { DockState } from "@contracts/DockState";
import type { RectDip } from "@contracts/RectDip";
import { h } from "../components/dom";
import { arc, forwardErrorsToLog } from "../services/ipc";
import { applyReducedMotion, applyTheme } from "../services/theme";
import { formatClock, startClock } from "./clock";
import { type DockMetrics, computeLayout, placeTooltip, sameLayout } from "./geometry";

const ICON_ORIGIN = "http://arc-icon.localhost";
const FIRST_PAINT_TIMEOUT_MS = 1500;

function element<T extends HTMLElement>(selector: string): T {
  const el = document.querySelector<T>(selector);
  if (!el) throw new Error(`ARC Dock markup is missing ${selector}`);
  return el;
}

const dock = element<HTMLElement>(".dock");
const pinnedList = element<HTMLElement>(".dock-pinned");
const startButton = element<HTMLButtonElement>(".dock-start");
const clock = element<HTMLElement>(".dock-clock");
const clockTime = element<HTMLElement>(".dock-clock-time");
const clockDate = element<HTMLElement>(".dock-clock-date");
const tooltip = element<HTMLElement>("#dock-tooltip");

function cssPx(name: string): number {
  const value = Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue(name));
  return Number.isFinite(value) ? value : 0;
}

function readMetrics(): DockMetrics {
  return {
    headroom: cssPx("--arc-dock-headroom"),
    overhang: cssPx("--arc-dock-overhang"),
    dockRadius: Number.parseFloat(getComputedStyle(dock).borderTopLeftRadius) || 0,
    tooltipRadius: Number.parseFloat(getComputedStyle(tooltip).borderTopLeftRadius) || 0,
  };
}

// ---- layout reporting -------------------------------------------------

let lastLayout: DockLayout | null = null;
let tooltipRect: RectDip | null = null;
let layoutQueued = false;
let ready = false;

/** Coalesces layout changes into at most one IPC call per frame. */
function scheduleLayout(): void {
  if (!ready || layoutQueued) return;
  layoutQueued = true;
  requestAnimationFrame(() => {
    layoutQueued = false;
    const size = { width: dock.offsetWidth, height: dock.offsetHeight };
    const next = computeLayout(size, readMetrics(), tooltipRect);
    if (sameLayout(lastLayout, next)) return;
    lastLayout = next;
    arc.dockSetLayout(next).catch((e: unknown) => {
      void arc.log("error", `dock_set_layout failed: ${String(e)}`);
    });
  });
}

new ResizeObserver(scheduleLayout).observe(dock);

// ---- tooltips (E8) ------------------------------------------------------

let tooltipTimer: ReturnType<typeof setTimeout> | undefined;
let tooltipAnchor: HTMLElement | null = null;

function tooltipDelayMs(): number {
  const raw = getComputedStyle(document.documentElement).getPropertyValue("--arc-tooltip-delay");
  const ms = Number.parseFloat(raw);
  return Number.isFinite(ms) ? ms : 500;
}

function showTooltip(anchor: HTMLElement): void {
  const text = anchor.dataset["tooltip"];
  if (!text) return;
  tooltipAnchor = anchor;
  tooltip.textContent = text;
  tooltip.hidden = false;
  const a = anchor.getBoundingClientRect();
  const placed = placeTooltip(
    { x: a.x, y: a.y, width: a.width, height: a.height },
    { width: tooltip.offsetWidth, height: tooltip.offsetHeight },
    { width: window.innerWidth, height: window.innerHeight },
    dock.getBoundingClientRect().top,
    cssPx("--arc-tooltip-gap"),
  );
  tooltip.style.transform = `translate(${placed.x}px, ${placed.y}px)`;
  tooltipRect = placed;
  scheduleLayout();
}

function hideTooltip(): void {
  clearTimeout(tooltipTimer);
  tooltipAnchor = null;
  if (tooltip.hidden) return;
  tooltip.hidden = true;
  tooltipRect = null;
  scheduleLayout();
}

function bindTooltip(anchor: HTMLElement): void {
  anchor.addEventListener("pointerenter", () => {
    clearTimeout(tooltipTimer);
    // Moving between items while a tooltip is open switches instantly.
    if (!tooltip.hidden) showTooltip(anchor);
    else tooltipTimer = setTimeout(() => showTooltip(anchor), tooltipDelayMs());
  });
  anchor.addEventListener("pointerleave", (event) => {
    const next = event.relatedTarget;
    if (next instanceof Node && dock.contains(next)) {
      // Leaving to the Dock gap: keep the tooltip until another item or leave.
      clearTimeout(tooltipTimer);
      return;
    }
    hideTooltip();
  });
  anchor.addEventListener("pointerdown", hideTooltip);
}

dock.addEventListener("pointerleave", hideTooltip);

// ---- pinned apps --------------------------------------------------------

function iconUrl(item: DockPinnedItem, iconSize: number): string {
  const px = Math.round(iconSize * window.devicePixelRatio);
  const id = encodeURIComponent(item.id);
  return `${ICON_ORIGIN}/pinned/${id}/${px}?v=${encodeURIComponent(item.iconVersion)}`;
}

function flashFailure(button: HTMLElement): void {
  button.classList.remove("is-failed");
  void button.offsetWidth; // restart the animation
  button.classList.add("is-failed");
}

function renderPinned(state: DockState): Promise<unknown> {
  const decodes: Promise<unknown>[] = [];
  const buttons = state.pinned.map((item) => {
    const label = item.available ? item.name : `${item.name} — недоступно`;
    const img = h("img", { src: iconUrl(item, state.iconSize), alt: "", draggable: "false" });
    decodes.push(img.decode().catch(() => undefined));
    const button = h(
      "button",
      {
        class: "dock-item",
        type: "button",
        role: "listitem",
        "aria-label": label,
        "aria-disabled": item.available ? undefined : "true",
      },
      img,
    );
    button.dataset["tooltip"] = label;
    bindTooltip(button);
    button.addEventListener("click", () => {
      if (!item.available) return flashFailure(button);
      arc.launchPinned(item.id).catch(() => flashFailure(button));
    });
    return button;
  });
  pinnedList.replaceChildren(...buttons);
  return Promise.all(decodes);
}

// ---- appearance ---------------------------------------------------------

let stopFollowingTheme = (): void => {};

function applyAppearance(config: ArcConfig): void {
  stopFollowingTheme();
  stopFollowingTheme = applyTheme(config.appearance.theme);
  applyReducedMotion(config.appearance.reduceMotion);
}

function applyState(state: DockState): Promise<unknown> {
  const root = document.documentElement;
  root.dataset["material"] = state.systemBackdrop ? "system" : "fallback";
  root.style.setProperty("--arc-dock-icon", `${state.iconSize}px`);
  return renderPinned(state);
}

// ---- startup ------------------------------------------------------------

async function main(): Promise<void> {
  forwardErrorsToLog();

  startButton.addEventListener("click", () => {
    arc.openStartMenu().catch(() => flashFailure(startButton));
  });
  bindTooltip(startButton);
  bindTooltip(clock);

  startClock((now) => {
    const text = formatClock(now);
    clockTime.textContent = text.time;
    clockTime.setAttribute("datetime", now.toISOString());
    clockDate.textContent = text.date;
    clock.dataset["tooltip"] = text.full;
    clock.setAttribute("aria-label", `${text.time}, ${text.full}`);
    if (tooltipAnchor === clock) showTooltip(clock);
  });

  const [config, state] = await Promise.all([arc.getConfig(), arc.getDockState()]);
  applyAppearance(config);
  const iconsDecoded = applyState(state);

  await arc.onConfigChanged((next) => {
    applyAppearance(next);
    // Icon size or pins may have changed.
    arc
      .getDockState()
      .then(applyState)
      .catch((e: unknown) => void arc.log("error", `get_dock_state failed: ${String(e)}`));
  });

  // Re-request icons at the new pixel density when the DPI changes.
  const dpr = matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
  dpr.addEventListener("change", () => {
    arc.getDockState().then(applyState).catch(() => undefined);
  });

  // Show the Dock only after fonts and icons are ready, so it never appears
  // half-drawn; a slow icon cannot hold it back for long.
  await Promise.race([
    Promise.all([document.fonts.ready, iconsDecoded]),
    new Promise((resolve) => setTimeout(resolve, FIRST_PAINT_TIMEOUT_MS)),
  ]);
  dock.hidden = false;
  ready = true;
  scheduleLayout();
}

main().catch((e: unknown) => {
  void arc.log("error", `ARC Dock failed to start: ${String(e)}`);
});
