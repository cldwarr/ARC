/**
 * ARC Dock — Start, pinned and running apps (Phase 4), clock.
 *
 * The window never takes focus on click (WS_EX_NOACTIVATE). It takes focus
 * only while one of its menus is open, so Esc and arrow keys work there and
 * a click elsewhere closes the menu.
 */
import "@fontsource-variable/inter";
import "../styles/base.css";
import "./dock.css";

import type { ArcConfig } from "@contracts/ArcConfig";
import type { DockLayout } from "@contracts/DockLayout";
import type { DockOverlay } from "@contracts/DockOverlay";
import type { DockState } from "@contracts/DockState";
import type { RectDip } from "@contracts/RectDip";
import type { SystemStatus } from "@contracts/SystemStatus";
import type { SystemSurface } from "@contracts/SystemSurface";
import type { TaskbarDelta } from "@contracts/TaskbarDelta";
import type { TaskbarItem } from "@contracts/TaskbarItem";
import type { TaskbarSnapshot } from "@contracts/TaskbarSnapshot";
import { h } from "../components/dom";
import { arc, forwardErrorsToLog } from "../services/ipc";
import { applyReducedMotion, applyTheme } from "../services/theme";
import { formatClock, startClock } from "./clock";
import { type DockMetrics, computeLayout, placeAbove, placeTooltip, sameLayout } from "./geometry";
import {
  batteryFill,
  batteryLabel,
  batteryLow,
  networkGlyph,
  networkLabel,
  volumeGlyph,
  volumeLabel,
  wheelVolume,
} from "./system";
import { applyDelta, indicatorState, itemLabel, needsAttention } from "./taskbar";

const ICON_ORIGIN = "http://arc-icon.localhost";
const FIRST_PAINT_TIMEOUT_MS = 1500;
const DRAG_THRESHOLD_PX = 5;

function element<T extends HTMLElement>(selector: string): T {
  const el = document.querySelector<T>(selector);
  if (!el) throw new Error(`ARC Dock markup is missing ${selector}`);
  return el;
}

const dock = element<HTMLElement>(".dock");
const appList = element<HTMLElement>(".dock-apps");
const startButton = element<HTMLButtonElement>(".dock-start");
const clock = element<HTMLButtonElement>(".dock-clock");
const clockTime = element<HTMLElement>(".dock-clock-time");
const clockDate = element<HTMLElement>(".dock-clock-date");
const tooltip = element<HTMLElement>("#dock-tooltip");
const menu = element<HTMLElement>("#dock-menu");

function cssPx(name: string): number {
  const value = Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue(name));
  return Number.isFinite(value) ? value : 0;
}

function radiusOf(el: HTMLElement): number {
  return Number.parseFloat(getComputedStyle(el).borderTopLeftRadius) || 0;
}

function rectOf(el: Element): RectDip {
  const r = el.getBoundingClientRect();
  return { x: r.x, y: r.y, width: r.width, height: r.height };
}

function readMetrics(): DockMetrics {
  return {
    headroom: cssPx("--arc-dock-headroom"),
    overhang: cssPx("--arc-dock-overhang"),
    dockRadius: radiusOf(dock),
  };
}

// ---- layout reporting -------------------------------------------------

let lastLayout: DockLayout | null = null;
let layoutQueued = false;
let ready = false;

function overlays(): DockOverlay[] {
  const out: DockOverlay[] = [];
  if (!tooltip.hidden) out.push({ rect: rectOf(tooltip), radius: radiusOf(tooltip) });
  if (!menu.hidden) out.push({ rect: rectOf(menu), radius: radiusOf(menu) });
  return out;
}

/** Coalesces layout changes into at most one IPC call per frame. */
function scheduleLayout(): void {
  if (!ready || layoutQueued) return;
  layoutQueued = true;
  requestAnimationFrame(() => {
    layoutQueued = false;
    const next = computeLayout(rectOf(dock), readMetrics(), overlays());
    if (sameLayout(lastLayout, next)) return;
    lastLayout = next;
    arc.dockSetLayout(next).catch((e: unknown) => {
      void arc.log("error", `dock_set_layout failed: ${String(e)}`);
    });
  });
}

new ResizeObserver(scheduleLayout).observe(dock);
// The window grows for menus; re-measure once it has.
window.addEventListener("resize", scheduleLayout);

// ---- tooltips (E8) ------------------------------------------------------

let tooltipTimer: ReturnType<typeof setTimeout> | undefined;
let tooltipAnchor: HTMLElement | null = null;

function tooltipDelayMs(): number {
  const ms = cssPx("--arc-tooltip-delay");
  return ms > 0 ? ms : 500;
}

function showTooltip(anchor: HTMLElement): void {
  const text = anchor.dataset["tooltip"];
  if (!text || !menu.hidden || drag?.active) return;
  tooltipAnchor = anchor;
  tooltip.textContent = text;
  tooltip.hidden = false;
  const placed = placeTooltip(
    rectOf(anchor),
    { width: tooltip.offsetWidth, height: tooltip.offsetHeight },
    { width: window.innerWidth, height: window.innerHeight },
    dock.getBoundingClientRect().top,
    cssPx("--arc-tooltip-gap"),
  );
  tooltip.style.transform = `translate(${placed.x}px, ${placed.y}px)`;
  scheduleLayout();
}

function hideTooltip(): void {
  clearTimeout(tooltipTimer);
  tooltipAnchor = null;
  if (tooltip.hidden) return;
  tooltip.hidden = true;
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
      clearTimeout(tooltipTimer);
      return;
    }
    hideTooltip();
  });
  anchor.addEventListener("pointerdown", hideTooltip);
}

dock.addEventListener("pointerleave", hideTooltip);

function flashFailure(button: HTMLElement): void {
  button.classList.remove("is-failed");
  void button.offsetWidth; // restart the animation
  button.classList.add("is-failed");
}

// ---- context menu (E8) ----------------------------------------------------

type MenuEntry =
  | { label: string; run: () => Promise<unknown>; restoreFocus: boolean }
  | "separator";

let menuFocused = false;
let menuLeaveTimer: ReturnType<typeof setTimeout> | undefined;

function menuEntries(item: TaskbarItem): MenuEntry[] {
  const entries: MenuEntry[] = [];
  const running = item.windows.length > 0;
  if (item.available) {
    entries.push({
      label: running ? "Новое окно" : "Открыть",
      run: () => arc.taskbarLaunch(item.key),
      restoreFocus: false,
    });
  }
  if (item.pinId !== undefined) {
    const id = item.pinId;
    entries.push({ label: "Открепить от ARC Dock", run: () => arc.dockUnpin(id), restoreFocus: true });
  } else {
    entries.push({ label: "Закрепить в ARC Dock", run: () => arc.taskbarPin(item.key), restoreFocus: true });
  }
  if (running) {
    entries.push("separator", {
      label: item.windows.length > 1 ? "Закрыть все окна" : "Закрыть окно",
      run: () => arc.taskbarClose(item.key),
      // Focus goes back first, so when the closed window was the active one
      // Windows passes activation on as usual instead of leaving it on the Dock.
      restoreFocus: true,
    });
  }
  return entries;
}

function menuItems(): HTMLButtonElement[] {
  return [...menu.querySelectorAll<HTMLButtonElement>(".menu-item")];
}

function openMenu(item: TaskbarItem, anchor: HTMLElement): void {
  closeMenu(false);
  hideTooltip();
  const buttons = menuEntries(item).map((entry) => {
    if (entry === "separator") return h("div", { class: "menu-separator", role: "separator" });
    const button = h("button", { class: "menu-item", type: "button", role: "menuitem" }, entry.label);
    button.addEventListener("click", () => {
      closeMenu(entry.restoreFocus);
      entry.run().catch(() => flashFailure(anchor));
    });
    return button;
  });
  menu.replaceChildren(h("div", { class: "menu-title", "aria-hidden": "true" }, item.name), ...buttons);
  menu.setAttribute("aria-label", item.name);
  menu.hidden = false;

  const left = placeAbove(rectOf(anchor), { width: menu.offsetWidth, height: menu.offsetHeight }, window.innerWidth);
  // Anchored to the bottom: it stays above the Dock while the window grows.
  const bottom = window.innerHeight - dock.getBoundingClientRect().top + cssPx("--arc-tooltip-gap");
  menu.style.left = `${left}px`;
  menu.style.bottom = `${bottom}px`;
  scheduleLayout();

  arc
    .dockMenuFocus(true, false)
    .then(() => {
      menuFocused = true;
      menuItems()[0]?.focus();
    })
    .catch(() => {
      // Without focus the menu still works with the mouse; it closes when
      // the pointer leaves it for a moment.
      menuFocused = false;
    });
}

function closeMenu(restoreFocus: boolean): void {
  clearTimeout(menuLeaveTimer);
  if (menu.hidden) return;
  menu.hidden = true;
  menu.replaceChildren();
  scheduleLayout();
  if (menuFocused) {
    menuFocused = false;
    void arc.dockMenuFocus(false, restoreFocus).catch(() => undefined);
  }
}

menu.addEventListener("keydown", (event) => {
  const items = menuItems();
  const index = items.indexOf(document.activeElement as HTMLButtonElement);
  if (event.key === "Escape") {
    event.preventDefault();
    closeMenu(true);
  } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    event.preventDefault();
    const step = event.key === "ArrowDown" ? 1 : -1;
    items[(index + step + items.length) % items.length]?.focus();
  } else if (event.key === "Tab") {
    event.preventDefault();
    items[(index + (event.shiftKey ? -1 : 1) + items.length) % items.length]?.focus();
  }
});
// A click anywhere outside ARC deactivates the Dock window.
window.addEventListener("blur", () => closeMenu(false));
menu.addEventListener("pointerenter", () => clearTimeout(menuLeaveTimer));
menu.addEventListener("pointerleave", () => {
  if (menuFocused) return;
  menuLeaveTimer = setTimeout(() => closeMenu(false), 1200);
});

// ---- apps -----------------------------------------------------------------

interface ItemView {
  item: TaskbarItem;
  button: HTMLButtonElement;
  img: HTMLImageElement;
}

let snapshot: TaskbarSnapshot | null = null;
let iconSize = 32;
const views = new Map<string, ItemView>();
let renderDeferred = false;

function iconUrl(item: TaskbarItem): string {
  if (!item.icon) return "";
  const px = Math.round(iconSize * window.devicePixelRatio);
  return `${ICON_ORIGIN}/${item.icon}/${px}?v=${encodeURIComponent(item.iconVersion)}`;
}

function createView(item: TaskbarItem): ItemView {
  const img = h("img", { alt: "", draggable: "false" });
  img.addEventListener("error", () => img.classList.add("is-missing"));
  img.addEventListener("load", () => img.classList.remove("is-missing"));
  const button = h(
    "button",
    { class: "dock-item dock-app", type: "button", role: "listitem" },
    img,
    h("span", { class: "dock-indicator", "aria-hidden": "true" }),
  );
  const view: ItemView = { item, button, img };
  bindTooltip(button);
  button.addEventListener("click", () => {
    if (suppressClick) return;
    if (!view.item.available && view.item.windows.length === 0) return flashFailure(button);
    arc.taskbarClick(view.item.key).catch(() => flashFailure(button));
  });
  // Middle click opens another instance, like the Windows taskbar.
  button.addEventListener("auxclick", (event) => {
    if (event.button !== 1 || !view.item.available) return;
    arc.taskbarLaunch(view.item.key).catch(() => flashFailure(button));
  });
  button.addEventListener("contextmenu", (event) => {
    event.preventDefault();
    openMenu(view.item, button);
  });
  button.addEventListener("pointerdown", (event) => startDrag(event, view));
  return view;
}

function updateView(view: ItemView, item: TaskbarItem, foreground: number | undefined): void {
  view.item = item;
  const src = iconUrl(item);
  if (view.img.getAttribute("src") !== src) {
    if (src) view.img.src = src;
    else view.img.classList.add("is-missing");
  }
  const label = itemLabel(item);
  const state = indicatorState(item, foreground);
  view.button.dataset["tooltip"] = label;
  view.button.dataset["indicator"] = state;
  view.button.dataset["attention"] = String(needsAttention(item));
  view.button.dataset["pinned"] = String(item.pinId !== undefined);
  view.button.setAttribute("aria-label", state === "none" ? label : `${label}, запущено`);
  if (state === "active") view.button.setAttribute("aria-current", "true");
  else view.button.removeAttribute("aria-current");
  if (!item.available && item.windows.length === 0) view.button.setAttribute("aria-disabled", "true");
  else view.button.removeAttribute("aria-disabled");
  if (tooltipAnchor === view.button && tooltip.textContent !== label) showTooltip(view.button);
}

function render(): void {
  if (!snapshot) return;
  if (drag?.active) {
    renderDeferred = true;
    return;
  }
  const seen = new Set<string>();
  const ordered: HTMLButtonElement[] = [];
  for (const item of snapshot.items) {
    seen.add(item.key);
    let view = views.get(item.key);
    if (!view) {
      view = createView(item);
      views.set(item.key, view);
    }
    updateView(view, item, snapshot.foreground);
    ordered.push(view.button);
  }
  for (const [key, view] of views) {
    if (!seen.has(key)) {
      if (tooltipAnchor === view.button) hideTooltip();
      view.button.remove();
      views.delete(key);
    }
  }
  const current = [...appList.children];
  if (current.length !== ordered.length || current.some((el, i) => el !== ordered[i])) {
    appList.replaceChildren(...ordered);
  }
}

function decodeIcons(): Promise<unknown> {
  return Promise.all([...views.values()].map((v) => v.img.decode().catch(() => undefined)));
}

// ---- snapshot + delta -----------------------------------------------------

let resyncing: Promise<void> | null = null;

function resync(): Promise<void> {
  resyncing ??= arc
    .getTaskbarSnapshot()
    .then((next) => {
      snapshot = next;
      render();
    })
    .catch((e: unknown) => void arc.log("error", `get_taskbar_snapshot failed: ${String(e)}`))
    .finally(() => {
      resyncing = null;
    });
  return resyncing;
}

function onDelta(delta: TaskbarDelta): void {
  if (!snapshot || resyncing) return; // the coming snapshot includes it
  if (delta.rev === snapshot.rev || delta.baseRev < snapshot.rev) return; // stale
  const next = applyDelta(snapshot, delta);
  if (!next) {
    void resync();
    return;
  }
  snapshot = next;
  render();
}

// ---- drag-and-drop reordering of pinned apps -------------------------------

interface DragState {
  view: ItemView;
  pointerId: number;
  startX: number;
  active: boolean;
  before: string[];
}

let drag: DragState | null = null;
let suppressClick = false;

function pinnedButtons(): HTMLButtonElement[] {
  return [...appList.querySelectorAll<HTMLButtonElement>('.dock-app[data-pinned="true"]')];
}

function pinnedKeys(): string[] {
  const keys: string[] = [];
  for (const button of pinnedButtons()) {
    for (const [key, view] of views) if (view.button === button) keys.push(key);
  }
  return keys;
}

function startDrag(event: PointerEvent, view: ItemView): void {
  if (event.button !== 0 || view.item.pinId === undefined || !menu.hidden) return;
  drag = { view, pointerId: event.pointerId, startX: event.clientX, active: false, before: pinnedKeys() };
}

function finishDrag(commit: boolean): void {
  const state = drag;
  drag = null;
  if (!state?.active) return;
  state.view.button.classList.remove("is-dragging");
  suppressClick = true;
  setTimeout(() => (suppressClick = false), 0);
  const after = pinnedKeys();
  const changed = after.some((key, i) => key !== state.before[i]);
  if (commit && changed) {
    const ids = after.map((key) => views.get(key)?.item.pinId).filter((id): id is string => !!id);
    arc.dockReorderPins(ids).catch(() => {
      flashFailure(state.view.button);
      render();
    });
  }
  if (!commit || !changed || renderDeferred) {
    // Back to snapshot order; a committed order arrives as a delta.
    renderDeferred = false;
    if (!(commit && changed)) render();
  }
}

appList.addEventListener("pointermove", (event) => {
  if (!drag || event.pointerId !== drag.pointerId) return;
  const dragged = drag.view.button;
  if (!drag.active) {
    if (Math.abs(event.clientX - drag.startX) < DRAG_THRESHOLD_PX) return;
    drag.active = true;
    hideTooltip();
    dragged.setPointerCapture(event.pointerId);
    dragged.classList.add("is-dragging");
  }
  // Pinned items stay first: the dragged one moves only among them.
  const others = pinnedButtons().filter((b) => b !== dragged);
  const before = others.find((b) => {
    const r = b.getBoundingClientRect();
    return event.clientX < r.left + r.width / 2;
  });
  if (before) {
    if (dragged.nextElementSibling !== before) appList.insertBefore(dragged, before);
  } else {
    const last = others.at(-1);
    if (last && last.nextElementSibling !== dragged) last.after(dragged);
  }
});
appList.addEventListener("pointerup", (event) => {
  if (drag && event.pointerId === drag.pointerId) finishDrag(true);
});
appList.addEventListener("pointercancel", () => finishDrag(false));
window.addEventListener("blur", () => finishDrag(false));

// ---- ARC Tray: system indicators (variant A) -------------------------------

const trayButton = element<HTMLButtonElement>(".dock-tray");
const statusButton = element<HTMLButtonElement>(".dock-status");
const networkPart = element<HTMLElement>(".sys-network");
const volumePart = element<HTMLElement>(".sys-volume");
const batteryPart = element<HTMLElement>(".sys-battery");
const batteryFillRect = document.querySelector<SVGRectElement>(".sys-battery .b-fill");
/** Inner width of the battery outline, in glyph units (see dock.html). */
const BATTERY_FILL_WIDTH = 11;

let system: SystemStatus | null = null;

function setPartLabel(part: HTMLElement, label: string): void {
  if (part.dataset["tooltip"] === label) return;
  part.dataset["tooltip"] = label;
  if (tooltipAnchor === part) showTooltip(part);
}

function renderSystem(next: SystemStatus): void {
  system = next;
  const network = networkLabel(next.network);
  networkPart.dataset["glyph"] = networkGlyph(next.network);
  networkPart.dataset["limited"] = String(next.network.connectivity === "local");
  setPartLabel(networkPart, network);

  const volume = volumeLabel(next.volume);
  volumePart.dataset["glyph"] = volumeGlyph(next.volume);
  setPartLabel(volumePart, volume);

  const labels = [network, volume];
  if (next.battery) {
    const battery = batteryLabel(next.battery);
    batteryPart.hidden = false;
    batteryPart.dataset["charging"] = String(next.battery.charging);
    batteryPart.dataset["low"] = String(batteryLow(next.battery));
    batteryFillRect?.setAttribute("width", (BATTERY_FILL_WIDTH * batteryFill(next.battery)).toFixed(2));
    setPartLabel(batteryPart, battery);
    labels.push(battery);
  } else {
    batteryPart.hidden = true;
  }
  statusButton.setAttribute("aria-label", `Быстрые настройки. ${labels.join(". ")}`);
}

function openSurface(button: HTMLElement, surface: SystemSurface): void {
  hideTooltip();
  arc.openSystemSurface(surface).catch(() => flashFailure(button));
}

function bindSystem(): void {
  bindTooltip(trayButton);
  for (const part of [networkPart, volumePart, batteryPart]) bindTooltip(part);
  trayButton.addEventListener("click", () => openSurface(trayButton, "tray"));
  statusButton.addEventListener("click", () => openSurface(statusButton, "quickSettings"));
  clock.addEventListener("click", () => openSurface(clock, "notifications"));
  // Middle click toggles mute, the wheel changes the volume (Windows tray behaviour).
  statusButton.addEventListener("auxclick", (event) => {
    if (event.button !== 1 || !system?.volume) return;
    event.preventDefault();
    arc.systemSetMuted(!system.volume.muted).catch(() => flashFailure(statusButton));
  });
  statusButton.addEventListener(
    "wheel",
    (event) => {
      const volume = system?.volume;
      if (!system || !volume) return;
      event.preventDefault();
      const percent = wheelVolume(volume.percent, event.deltaY, event.deltaMode);
      if (percent === volume.percent && !volume.muted) return;
      // Optimistic: the Core Audio callback confirms it a moment later.
      renderSystem({ ...system, volume: { percent, muted: false } });
      if (volume.muted) void arc.systemSetMuted(false).catch(() => undefined);
      arc.systemSetVolume(percent).catch(() => flashFailure(statusButton));
    },
    { passive: false },
  );
}

// ---- appearance -----------------------------------------------------------

let stopFollowingTheme = (): void => {};

function applyAppearance(config: ArcConfig): void {
  stopFollowingTheme();
  stopFollowingTheme = applyTheme(config.appearance.theme);
  applyReducedMotion(config.appearance.reduceMotion);
}

function applyDockState(state: DockState): void {
  const root = document.documentElement;
  root.dataset["material"] = state.systemBackdrop ? "system" : "fallback";
  root.style.setProperty("--arc-dock-icon", `${state.iconSize}px`);
  if (state.iconSize !== iconSize) {
    iconSize = state.iconSize;
    render();
  }
}

// ---- startup --------------------------------------------------------------

async function main(): Promise<void> {
  forwardErrorsToLog();

  startButton.addEventListener("click", () => {
    arc.openStartMenu().catch(() => flashFailure(startButton));
  });
  bindTooltip(startButton);
  bindTooltip(clock);
  bindSystem();

  startClock((now) => {
    const text = formatClock(now);
    clockTime.textContent = text.time;
    clockTime.setAttribute("datetime", now.toISOString());
    clockDate.textContent = text.date;
    clock.dataset["tooltip"] = text.full;
    clock.setAttribute("aria-label", `${text.time}, ${text.full}`);
    if (tooltipAnchor === clock) showTooltip(clock);
  });

  // Subscribe before the first snapshot so no change is missed.
  await arc.onTaskbarDelta(onDelta);
  await arc.onConfigChanged((next) => {
    applyAppearance(next);
    arc
      .getDockState()
      .then(applyDockState)
      .catch((e: unknown) => void arc.log("error", `get_dock_state failed: ${String(e)}`));
  });

  await arc.onSystemStatus(renderSystem);

  const [config, state, status] = await Promise.all([
    arc.getConfig(),
    arc.getDockState(),
    arc.getSystemStatus(),
  ]);
  applyAppearance(config);
  applyDockState(state);
  renderSystem(status);
  await resync();

  // Re-request icons at the new pixel density when the DPI changes.
  matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`).addEventListener("change", render);

  // Show the Dock only after fonts and icons are ready, so it never appears
  // half-drawn; a slow icon cannot hold it back for long.
  await Promise.race([
    Promise.all([document.fonts.ready, decodeIcons()]),
    new Promise((resolve) => setTimeout(resolve, FIRST_PAINT_TIMEOUT_MS)),
  ]);
  dock.hidden = false;
  ready = true;
  scheduleLayout();
}

main().catch((e: unknown) => {
  void arc.log("error", `ARC Dock failed to start: ${String(e)}`);
});
