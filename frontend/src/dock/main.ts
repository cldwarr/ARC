/**
 * ARC Dock — Start, pinned and running apps (Phase 4), clock.
 *
 * The window never takes focus on click (WS_EX_NOACTIVATE). It takes focus
 * only while one of its menus is open, so Esc and arrow keys work there and
 * a click elsewhere closes the menu.
 */
import "@fontsource-variable/inter";
import "../styles/base.css";
import "../widgets/compact.css";
import "./dock.css";

import type { ArcConfig } from "@contracts/ArcConfig";
import type { DockAlignment } from "@contracts/DockAlignment";
import type { DockLayout } from "@contracts/DockLayout";
import type { DockMagnify } from "@contracts/DockMagnify";
import type { DockOverlay } from "@contracts/DockOverlay";
import type { DockState } from "@contracts/DockState";
import type { RectDip } from "@contracts/RectDip";
import type { SystemStatus } from "@contracts/SystemStatus";
import type { SystemSurface } from "@contracts/SystemSurface";
import type { TaskbarDelta } from "@contracts/TaskbarDelta";
import type { TaskbarItem } from "@contracts/TaskbarItem";
import type { TaskbarSnapshot } from "@contracts/TaskbarSnapshot";
import type { TrayState } from "@contracts/TrayState";
import type { WidgetDrag } from "@contracts/WidgetDrag";
import type { WidgetInstance } from "@contracts/WidgetInstance";
import type { WidgetManifest } from "@contracts/WidgetManifest";
import type { WidgetSize } from "@contracts/WidgetSize";
import type { DragDropEvent } from "@tauri-apps/api/webview";
import { h } from "../components/dom";
import { afterAnimation, animate, duration, timeToken } from "../components/motion";
import { arc, forwardErrorsToLog } from "../services/ipc";
import { applyReducedMotion, applyTheme } from "../services/theme";
import { formatClock, startClock } from "./clock";
import { type DockMetrics, computeLayout, placeAbove, placeTooltip, sameLayout } from "./geometry";
import { dropIndex, insideRect, pinnablePaths } from "./drop";
import { cellsOf } from "../widgets/builtin/format";
import { anchorPoint, dragOffset, glideDeltas, itemOffset } from "./glide";
import { Magnifier, type RowItem } from "./magnifier";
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
import { builtinWidgets } from "../widgets/builtin";
import { bindTrayButton, dockedItems, hiddenItems, trayLabel } from "../tray/tray-input";
import { WidgetHost } from "../widgets/host";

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
const surface = (() => {
  const path = document.querySelector<SVGPathElement>(".dock-surface path");
  if (!path) throw new Error("ARC Dock markup is missing .dock-surface path");
  return path;
})();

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

/**
 * Where `el` is laid out, ignoring animation (`translate` / `scale`): the
 * window region must match the resting place, not a frame of an animation.
 * Works for the Dock (inside the fixed stage at 0,0) and fixed overlays.
 */
function restingRect(el: HTMLElement): RectDip {
  const r = el.getBoundingClientRect();
  return {
    x: el.offsetLeft,
    y: el.offsetTop,
    width: Math.max(el.offsetWidth, r.width),
    height: Math.max(el.offsetHeight, r.height),
  };
}

/** How far `el` is moved aside by the hover magnification (E15). */
function magShift(el: HTMLElement): number {
  return Number.parseFloat(el.style.getPropertyValue("--mag-x")) || 0;
}

/** Where `el` sits without the magnification shift. */
function unmagnifiedRect(el: HTMLElement): RectDip {
  const r = rectOf(el);
  return { ...r, x: r.x - magShift(el) };
}

function cssNumber(name: string, fallback: number): number {
  const value = Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue(name));
  return Number.isFinite(value) ? value : fallback;
}

// ---- hover magnification and the water surface (E15) --------------------

function magnifyRow(): RowItem[] {
  const out: RowItem[] = [{ el: startButton, icon: startButton.querySelector<SVGElement>(".dock-glyph") }];
  for (const el of appList.children) {
    if (el instanceof HTMLElement && el.classList.contains("dock-app")) {
      out.push({ el, icon: el.querySelector<HTMLElement>("img") });
    }
  }
  out.push({ el: separator, icon: null });
  for (const slot of widgetSlots()) if (!slot.hidden) out.push({ el: slot, icon: null });
  out.push({ el: systemGroup, icon: null }, { el: clock, icon: null });
  return out;
}

/** Dock settings for the magnification (Studio → ARC Dock). */
let magnifySettings: DockMagnify = { enabled: true, size: "medium", width: "normal", water: true };

const magnifier = new Magnifier({
  dock,
  surface,
  row: magnifyRow,
  allowed: () =>
    ready &&
    menu.hidden &&
    !drag?.active &&
    !widgetDrag?.active &&
    !fileDrop &&
    !studioDrop &&
    magnifySettings.enabled &&
    duration("spring") > 0,
  restingDock: () => restingRect(dock),
  dockRadius: () => radiusOf(dock),
  params: () => ({
    maxScale: cssNumber(`--arc-dock-magnify-${magnifySettings.size}`, 1),
    spread:
      cssNumber(`--arc-dock-magnify-${magnifySettings.width}`, 1) * (startButton.offsetWidth + cssPx("--arc-dock-gap")),
  }),
  water: () => magnifySettings.water,
  envelopeChanged: () => scheduleLayout(),
});

window.addEventListener("pointermove", (event) => magnifier.track(event.clientX, event.clientY));
document.documentElement.addEventListener("pointerleave", () => magnifier.leave());

function readMetrics(): DockMetrics {
  return {
    headroom: cssPx("--arc-dock-headroom"),
    overhang: cssPx("--arc-dock-overhang"),
    widthStep: cssPx("--arc-dock-width-step"),
    dockRadius: radiusOf(dock),
  };
}

// ---- layout reporting -------------------------------------------------

let lastLayout: DockLayout | null = null;
let layoutQueued = false;
let layoutSeq = 0;
let ready = false;

function overlays(): DockOverlay[] {
  const out: DockOverlay[] = [];
  if (!tooltip.hidden && tooltipBox) out.push({ rect: tooltipBox, radius: radiusOf(tooltip) });
  if (!menu.hidden) out.push({ rect: restingRect(menu), radius: radiusOf(menu) });
  const hover = magnifier.envelope();
  if (hover) out.push(hover);
  return out;
}

/** Coalesces layout changes into at most one IPC call per frame. */
function scheduleLayout(): void {
  if (!ready || layoutQueued) return;
  layoutQueued = true;
  requestAnimationFrame(() => {
    layoutQueued = false;
    const next = computeLayout(restingRect(dock), readMetrics(), overlays());
    if (sameLayout(lastLayout, next)) return;
    // A narrower region must wait until the narrower Dock is painted, or it
    // would cut the old, wider picture for a frame. A wider one goes at once.
    const shrinking = lastLayout !== null && next.dock.width < lastLayout.dock.width;
    lastLayout = next;
    const seq = ++layoutSeq;
    const send = (): void => {
      if (seq !== layoutSeq) return; // a newer layout replaced this one
      arc.dockSetLayout(next).catch((e: unknown) => {
        void arc.log("error", `dock_set_layout failed: ${String(e)}`);
      });
    };
    if (shrinking) requestAnimationFrame(() => requestAnimationFrame(send));
    else send();
  });
}

new ResizeObserver(() => {
  scheduleLayout();
  magnifier.redraw();
}).observe(dock);
// The window grows for menus; re-measure once it has.
window.addEventListener("resize", scheduleLayout);

// ---- tooltips (E8) ------------------------------------------------------

let tooltipTimer: ReturnType<typeof setTimeout> | undefined;
let tooltipAnchor: HTMLElement | null = null;
/** Where the tooltip rests (its `transform` places it; animations do not move this). */
let tooltipBox: RectDip | null = null;
/** The fade-out in progress; the tooltip is still in the window region meanwhile. */
let tooltipFade: Animation | null = null;

function tooltipDelayMs(): number {
  const ms = timeToken("--arc-tooltip-delay");
  return Number.isFinite(ms) && ms >= 0 ? ms : 0;
}

function showTooltip(anchor: HTMLElement): void {
  const text = anchor.dataset["tooltip"];
  if (!text || !menu.hidden || drag?.active) return;
  // Running apps show window previews instead (E11).
  if (anchor.dataset["preview"] === "true") return;
  // Moving between items while a tooltip is open switches without animation.
  const appearing = tooltip.hidden;
  tooltipFade?.cancel();
  tooltipFade = null;
  tooltipAnchor = anchor;
  tooltip.textContent = text;
  tooltip.hidden = false;
  const placed = placeTooltip(
    rectOf(anchor),
    { width: tooltip.offsetWidth, height: tooltip.offsetHeight },
    { width: window.innerWidth, height: window.innerHeight },
    // Above the raised surface while the Dock is magnified.
    restingRect(dock).y - magnifier.lift(),
    cssPx("--arc-tooltip-gap"),
  );
  tooltip.style.transform = `translate(${placed.x}px, ${placed.y}px)`;
  tooltipBox = placed;
  scheduleLayout();
  if (appearing) {
    animate(
      tooltip,
      [
        { opacity: 0, translate: "0 6px", scale: "0.94" },
        { opacity: 1, translate: "0 0", scale: "1" },
      ],
      "spring",
      "spring",
    );
  }
}

function hideTooltip(): void {
  clearTimeout(tooltipTimer);
  tooltipAnchor = null;
  if (tooltip.hidden || tooltipFade) return;
  const fade = animate(tooltip, [{ opacity: 1 }, { opacity: 0 }], "fast");
  if (fade) fade.effect?.updateTiming({ fill: "forwards" });
  tooltipFade = fade;
  afterAnimation(fade, () => {
    // A tooltip shown again during the fade cancelled it and owns the element.
    if (tooltipFade !== fade) return;
    tooltipFade = null;
    fade?.cancel();
    tooltip.hidden = true;
    tooltipBox = null;
    scheduleLayout();
  });
}

function bindTooltip(anchor: HTMLElement): void {
  anchor.addEventListener("pointerenter", () => {
    clearTimeout(tooltipTimer);
    // Moving between items while a tooltip is open switches instantly.
    const delay = tooltipDelayMs();
    if (!tooltip.hidden || delay === 0) showTooltip(anchor);
    else tooltipTimer = setTimeout(() => showTooltip(anchor), delay);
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

// ---- window previews (E11, ADR-0012) ----------------------------------------

/** A preview is open or was asked for; ARC Core reports when it hides. */
let previewOpen = false;
let previewTimer: ReturnType<typeof setTimeout> | undefined;

function previewDelayMs(): number {
  const ms = timeToken("--arc-preview-delay");
  return Number.isFinite(ms) && ms >= 0 ? ms : 0;
}

function requestPreview(view: ItemView): void {
  clearTimeout(previewTimer);
  if (view.item.windows.length === 0 || !menu.hidden || drag?.active) return;
  previewOpen = true;
  hideTooltip();
  arc
    .previewShow({
      key: view.item.key,
      anchor: unmagnifiedRect(view.button),
      dockTop: restingRect(dock).y - magnifier.lift(),
    })
    .catch((e: unknown) => void arc.log("warn", `preview_show failed: ${String(e)}`));
}

/** The pointer left the running apps: the preview hides unless it is reached. */
function leavePreview(now: boolean): void {
  clearTimeout(previewTimer);
  if (!previewOpen) return;
  if (now) previewOpen = false;
  arc.previewLeave(now).catch(() => undefined);
}

function bindPreview(view: ItemView): void {
  view.button.addEventListener("pointerenter", () => {
    clearTimeout(previewTimer);
    // An app without windows has no preview: the open one goes at once.
    if (view.item.windows.length === 0) {
      leavePreview(true);
      return;
    }
    // Moving from one app to another swaps the preview at once (no delay,
    // no appear animation); the first one waits `--arc-preview-delay` (0 now).
    const delay = previewDelayMs();
    if (previewOpen || delay === 0) requestPreview(view);
    else previewTimer = setTimeout(() => requestPreview(view), delay);
  });
  view.button.addEventListener("pointerleave", (event) => {
    const next = event.relatedTarget;
    if (next instanceof Element && next.closest(".dock-app")) return; // its enter decides
    // Elsewhere on the Dock (widgets, Start, tray) the preview goes at once;
    // only leaving the Dock (towards the card) keeps it for the grace time.
    leavePreview(next instanceof Node && dock.contains(next));
  });
  view.button.addEventListener("pointerdown", () => leavePreview(true));
}

dock.addEventListener("pointerleave", () => leavePreview(false));

function flashFailure(button: HTMLElement): void {
  button.classList.remove("is-failed");
  void button.offsetWidth; // restart the animation
  button.classList.add("is-failed");
}

// ---- context menu (E8) ----------------------------------------------------

interface MenuAction {
  label: string;
  run: () => Promise<unknown>;
  restoreFocus: boolean;
}

/** A row of choices, one of them current (a widget's size, its look). */
interface MenuSegments {
  label: string;
  options: Array<{ label: string; hint: string; checked: boolean; run: () => Promise<unknown> }>;
}

type MenuEntry = MenuAction | { segments: MenuSegments } | "separator";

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
    // As on the Windows taskbar: terminates the app, unsaved work is lost.
    // ARC Core refuses Explorer and system processes (the item flashes).
    entries.push({
      label: "Завершить задачу",
      run: () => arc.taskbarEndTask(item.key),
      restoreFocus: true,
    });
  }
  return entries;
}

function menuItems(): HTMLButtonElement[] {
  return [...menu.querySelectorAll<HTMLButtonElement>(".menu-item")];
}

function menuSegments({ label, options }: MenuSegments, anchor: HTMLElement): HTMLElement {
  const row = h("div", { class: "menu-segments", role: "group", "aria-label": label });
  for (const option of options) {
    const button = h(
      "button",
      {
        class: "menu-item menu-segment",
        type: "button",
        role: "menuitemradio",
        "aria-checked": String(option.checked),
        "aria-label": `${label}: ${option.hint}`,
        title: option.hint,
      },
      option.label,
    );
    button.addEventListener("click", () => {
      closeMenu(true);
      if (!option.checked) option.run().catch(() => flashFailure(anchor));
    });
    row.append(button);
  }
  return h("div", { class: "menu-group" }, h("div", { class: "menu-label", "aria-hidden": "true" }, label), row);
}

function openMenu(title: string, entries: readonly MenuEntry[], anchor: HTMLElement): void {
  magnifier.leave();
  leavePreview(true);
  closeMenu(false);
  finishMenuClose();
  hideTooltip();
  const buttons = entries.map((entry) => {
    if (entry === "separator") return h("div", { class: "menu-separator", role: "separator" });
    if ("segments" in entry) return menuSegments(entry.segments, anchor);
    const button = h("button", { class: "menu-item", type: "button", role: "menuitem" }, entry.label);
    button.addEventListener("click", () => {
      closeMenu(entry.restoreFocus);
      entry.run().catch(() => flashFailure(anchor));
    });
    return button;
  });
  menu.replaceChildren(h("div", { class: "menu-title", "aria-hidden": "true" }, title), ...buttons);
  menu.setAttribute("aria-label", title);
  menu.hidden = false;

  const left = placeAbove(rectOf(anchor), { width: menu.offsetWidth, height: menu.offsetHeight }, window.innerWidth);
  // Anchored to the bottom: it stays above the Dock while the window grows.
  const bottom = window.innerHeight - restingRect(dock).y + cssPx("--arc-tooltip-gap");
  menu.style.left = `${left}px`;
  menu.style.bottom = `${bottom}px`;
  scheduleLayout();
  // The menu grows out of the clicked item.
  const anchorRect = rectOf(anchor);
  const origin = Math.min(Math.max(anchorRect.x + anchorRect.width / 2 - left, 0), menu.offsetWidth);
  menu.style.transformOrigin = `${origin}px 100%`;
  animate(
    menu,
    [
      { opacity: 0, scale: "0.96", translate: "0 4px" },
      { opacity: 1, scale: "1", translate: "0 0" },
    ],
    "base",
    "emphasized",
  );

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

/** The fade-out in progress; the menu is inert but still in the window region. */
let menuFade: Animation | null = null;

function closeMenu(restoreFocus: boolean): void {
  clearTimeout(menuLeaveTimer);
  if (menu.hidden || menu.inert) return;
  // Focus goes back at once; only the picture fades.
  menu.inert = true;
  if (menuFocused) {
    menuFocused = false;
    void arc.dockMenuFocus(false, restoreFocus).catch(() => undefined);
  }
  const fade = animate(
    menu,
    [
      { opacity: 1, scale: "1" },
      { opacity: 0, scale: "0.98" },
    ],
    "fast",
  );
  fade?.effect?.updateTiming({ fill: "forwards" });
  menuFade = fade;
  afterAnimation(fade, finishMenuClose);
}

/** Ends a closing menu now: its fade ended, or a new menu replaces it. */
function finishMenuClose(): void {
  if (!menu.inert) return;
  const fade = menuFade;
  menuFade = null;
  fade?.cancel();
  menu.inert = false;
  menu.hidden = true;
  menu.replaceChildren();
  scheduleLayout();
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
  bindPreview(view);
  button.addEventListener("click", () => {
    if (suppressClick) return;
    if (!view.item.available && view.item.windows.length === 0) return flashFailure(button);
    const launching = view.item.windows.length === 0;
    const minimising = !launching && view.item.windows.length === 1 && button.dataset["indicator"] === "active";
    iconMotion(img, launching ? "launch" : minimising ? "dip" : "hop");
    arc.taskbarClick(view.item.key).catch(() => flashFailure(button));
  });
  // Middle click opens another instance, like the Windows taskbar.
  button.addEventListener("auxclick", (event) => {
    if (event.button !== 1 || !view.item.available) return;
    arc.taskbarLaunch(view.item.key).catch(() => flashFailure(button));
  });
  button.addEventListener("contextmenu", (event) => {
    event.preventDefault();
    openMenu(view.item.name, menuEntries(view.item), button);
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
  view.button.dataset["preview"] = String(item.windows.length > 0);
  view.button.dataset["indicator"] = state;
  view.button.dataset["windows"] = item.windows.length > 1 ? "many" : item.windows.length === 1 ? "one" : "none";
  view.button.dataset["attention"] = String(needsAttention(item));
  view.button.dataset["pinned"] = String(item.pinId !== undefined);
  view.button.setAttribute("aria-label", state === "none" ? label : `${label}, запущено`);
  if (state === "active") view.button.setAttribute("aria-current", "true");
  else view.button.removeAttribute("aria-current");
  if (!item.available && item.windows.length === 0) view.button.setAttribute("aria-disabled", "true");
  else view.button.removeAttribute("aria-disabled");
  if (tooltipAnchor === view.button && tooltip.textContent !== label) showTooltip(view.button);
}

// ---- motion: items glide when the Dock changes width (E5) -------------------

let alignment: DockAlignment = "center";
const glides = new Map<HTMLElement, Animation>();
const separator = element<HTMLElement>(".dock-separator");
const systemGroup = element<HTMLElement>(".dock-system");
const widgetGroup = element<HTMLElement>(".dock-widgets");

function glideTargets(): Map<string, HTMLElement> {
  const out = new Map<string, HTMLElement>([
    ["#start", startButton],
    ["#separator", separator],
    ["#system", systemGroup],
    ["#clock", clock],
  ]);
  for (const [key, view] of views) if (view.button.isConnected) out.set(key, view.button);
  for (const slot of widgetSlots()) {
    if (!slot.hidden) out.set(`widget:${slot.dataset["instance"] ?? ""}`, slot);
  }
  return out;
}

function measureOffsets(targets: ReadonlyMap<string, HTMLElement>): Map<string, number> {
  const box = rectOf(dock);
  const out = new Map<string, number>();
  for (const [key, el] of targets) out.set(key, itemOffset(unmagnifiedRect(el), box, alignment));
  return out;
}

function glide(el: HTMLElement, from: string): void {
  const animation = animate(el, [{ translate: from }, { translate: "0 0" }], "base", "emphasized");
  if (!animation) return;
  glides.set(el, animation);
  afterAnimation(animation, () => {
    if (glides.get(el) === animation) glides.delete(el);
  });
}

/**
 * Runs `change`, then lets every item that moved glide from where it was
 * seen. Items caught mid-glide continue from their current position.
 */
function withGlide(change: () => void, skip?: HTMLElement): void {
  if (!ready) {
    change();
    return;
  }
  const before = measureOffsets(glideTargets());
  for (const animation of glides.values()) animation.cancel();
  glides.clear();
  change();
  const targets = glideTargets();
  for (const [key, delta] of glideDeltas(before, measureOffsets(targets))) {
    const el = targets.get(key);
    if (el && el !== skip) glide(el, `${delta}px 0`);
  }
}

interface Leaving {
  button: HTMLElement;
  offset: number;
  top: number;
  width: number;
}

/** A removed app fades out where it stood while its neighbours close the gap. */
function leaveGhost({ button, offset, top, width }: Leaving): void {
  const box = rectOf(dock);
  const ghost = button.cloneNode(true) as HTMLElement;
  ghost.classList.add("dock-ghost");
  ghost.removeAttribute("role");
  ghost.removeAttribute("aria-current");
  ghost.setAttribute("aria-hidden", "true");
  ghost.tabIndex = -1;
  ghost.inert = true;
  const centre = anchorPoint(box, alignment) + offset;
  ghost.style.left = `${centre - box.x - dock.clientLeft - width / 2}px`;
  ghost.style.top = `${top}px`;
  dock.append(ghost);
  const fade = animate(
    ghost,
    [
      { opacity: 1, scale: "1" },
      { opacity: 0, scale: "0.5" },
    ],
    "base",
  );
  fade?.effect?.updateTiming({ fill: "forwards" });
  afterAnimation(fade, () => ghost.remove());
}

function enter(el: HTMLElement): void {
  // Springs in with a light overshoot (E5).
  animate(
    el,
    [
      { opacity: 0, scale: "0.4" },
      { opacity: 1, scale: "1" },
    ],
    "spring",
    "spring",
  );
}

/**
 * Click feedback on the icon (E5, Windows 11 style): it hops up when a
 * window comes forward, dips when the window minimises, and bounces twice
 * while an app launches. Only the icon's `translate` moves.
 */
function iconMotion(icon: Element, kind: "hop" | "dip" | "launch"): void {
  const hop = cssPx("--arc-icon-hop");
  const high = cssPx("--arc-icon-launch-hop");
  if (kind === "launch") {
    animate(
      icon,
      [
        { translate: "0 0" },
        { translate: `0 -${high}px`, offset: 0.22 },
        { translate: "0 0", offset: 0.48 },
        { translate: `0 -${high / 2}px`, offset: 0.68 },
        { translate: "0 0" },
      ],
      "bounce",
    );
    return;
  }
  // Out, back past the rest position a little, settle.
  const y = kind === "hop" ? -hop : hop * 0.7;
  animate(
    icon,
    [
      { translate: "0 0" },
      { translate: `0 ${y}px`, offset: 0.3 },
      { translate: `0 ${-y * 0.25}px`, offset: 0.65 },
      { translate: "0 0" },
    ],
    "spring",
  );
}

function render(): void {
  if (!snapshot) return;
  if (drag?.active) {
    renderDeferred = true;
    return;
  }
  const current = snapshot;
  const entering: HTMLButtonElement[] = [];
  const leaving: Leaving[] = [];
  withGlide(() => {
    const seen = new Set<string>();
    const ordered: HTMLElement[] = [];
    for (const item of current.items) {
      seen.add(item.key);
      let view = views.get(item.key);
      if (!view) {
        view = createView(item);
        views.set(item.key, view);
        if (ready) entering.push(view.button);
      }
      updateView(view, item, current.foreground);
      ordered.push(view.button);
    }
    for (const [key, view] of views) {
      if (!seen.has(key)) {
        if (tooltipAnchor === view.button) hideTooltip();
        if (ready && view.button.isConnected) {
          leaving.push({
            button: view.button,
            offset: itemOffset(rectOf(view.button), rectOf(dock), alignment),
            top: view.button.offsetTop,
            width: view.button.offsetWidth,
          });
        }
        view.button.remove();
        views.delete(key);
      }
    }
    // A gap for dropped files stays among the pins until the new pin takes it.
    const pinCount = current.items.filter((item) => item.pinId !== undefined).length;
    const gap = fileDrop;
    if (gap?.slot.isConnected) {
      if (gap.landing && pinCount > gap.pinsBefore) {
        clearTimeout(fileDropTimer);
        fileDrop = null;
      } else {
        ordered.splice(Math.min(Math.max(gap.index, 0), pinCount), 0, gap.slot);
      }
    }
    const shown = [...appList.children];
    if (shown.length !== ordered.length || shown.some((el, i) => el !== ordered[i])) {
      appList.replaceChildren(...ordered);
    }
  });
  for (const button of entering) enter(button);
  for (const gone of leaving) leaveGhost(gone);
}

// ---- ARC Widgets (Phase 6) -------------------------------------------------

/** Widget slots in order, hidden ones included; never a drop gap. */
function widgetSlots(): HTMLElement[] {
  return [...widgetGroup.children].filter(
    (el): el is HTMLElement => el instanceof HTMLElement && el.classList.contains("widget"),
  );
}

/** A widget shows, hides or resizes: neighbours glide, new ones grow in. */
function widgetLayout(change: () => void): void {
  const hiddenBefore = new Map(widgetSlots().map((s) => [s, s.hidden]));
  withGlide(change);
  if (!ready) return;
  // Slots that were hidden or not there before grow in.
  for (const slot of widgetSlots()) {
    if (hiddenBefore.get(slot) !== false && !slot.hidden) enter(slot);
  }
}

const widgets = new WidgetHost<HTMLElement>(builtinWidgets, {
  createSlot: (instance) => {
    const slot = h("div", {
      class: "widget",
      "data-instance": instance.id,
      "data-widget": instance.widget,
    });
    bindPanelSlot(slot);
    slot.addEventListener("pointerdown", (event) => startWidgetDrag(event, slot));
    return slot;
  },
  sizeSlot: (slot, instance) => {
    slot.dataset["size"] = instance.size;
  },
  place: (slots) => {
    const shown = widgetSlots();
    if (shown.length === slots.length && shown.every((el, i) => el === slots[i])) return;
    if (widgetDrag?.active) return; // the order arrives again once the drag ends
    const gap = studioDrop?.slot;
    widgetLayout(() => {
      widgetGroup.replaceChildren(...slots);
      // A widget dragged from ARC Studio keeps its gap until it lands.
      if (gap && studioDrop && !studioDrop.landing) placeSlotAmongWidgets(gap, studioDrop.index);
    });
  },
  markFailed: (slot, instance) => {
    widgetLayout(() => {
      slot.hidden = false;
      slot.classList.add("is-failed");
      slot.replaceChildren(h("span", { class: "widget-failed", "aria-hidden": "true" }, "!"));
      const label = `Виджет ${instance.widget} не работает (подробности в журнале ARC)`;
      slot.dataset["tooltip"] = label;
      slot.setAttribute("aria-label", label);
      bindTooltip(slot);
    });
  },
  log: (level, message) => void arc.log(level, message),
  command: (instance, command) => arc.widgetCommand(instance, command),
  layout: widgetLayout,
  tooltip: bindTooltip,
  tooltipChanged: (el) => {
    if (tooltipAnchor === el) showTooltip(el);
  },
});


// ---- ARC Panels (Phase 7, ADR-0013) -----------------------------------------

/** Widgets whose manifest lists the Expanded presentation. */
const expandable = new Set<string>();
let openPanels = new Set<string>();

function hasPanel(slot: HTMLElement): boolean {
  return expandable.has(slot.dataset["widget"] ?? "") && !slot.classList.contains("is-failed");
}

/** Marks a slot as a panel opener once its compact view is mounted. */
function bindPanelSlot(slot: HTMLElement): void {
  queueMicrotask(() => {
    if (!hasPanel(slot)) return;
    // Music keeps its own buttons inside: the slot is a group, not a button.
    slot.setAttribute("role", slot.querySelector("button") ? "group" : "button");
    slot.tabIndex = 0;
    slot.setAttribute("aria-haspopup", "dialog");
    slot.setAttribute("aria-expanded", String(openPanels.has(slot.dataset["instance"] ?? "")));
  });
}

function togglePanel(slot: HTMLElement): void {
  const instance = slot.dataset["instance"];
  if (!instance || !hasPanel(slot)) return;
  hideTooltip();
  leavePreview(true);
  arc
    .panelToggle({ instance, anchor: rectOf(slot), dockTop: restingRect(dock).y })
    .catch((e: unknown) => void arc.log("warn", `panel_toggle failed: ${String(e)}`));
}

widgetGroup.addEventListener("click", (event) => {
  if (suppressWidgetClick) return;
  const target = event.target;
  if (!(target instanceof Element) || target.closest("button")) return;
  const slot = target.closest<HTMLElement>(".widget");
  if (slot && widgetGroup.contains(slot)) togglePanel(slot);
});

widgetGroup.addEventListener("keydown", (event) => {
  if (event.key !== "Enter" && event.key !== " ") return;
  const slot = event.target;
  if (!(slot instanceof HTMLElement) || !slot.classList.contains("widget")) return;
  event.preventDefault();
  togglePanel(slot);
});

/** Dock parts that open a panel themselves (they toggle it on click). */
const PANEL_OPENERS = ".dock-status, .dock-tray, .widget[aria-haspopup]";

// A press anywhere else on the Dock closes unpinned panels: the Dock never
// takes the focus, so the panel would not notice the click by itself.
dock.addEventListener(
  "pointerdown",
  (event) => {
    if (openPanels.size === 0) return;
    if (event.target instanceof Element && event.target.closest(PANEL_OPENERS)) return;
    arc.panelsDismiss().catch((e: unknown) => void arc.log("debug", `panels_dismiss failed: ${String(e)}`));
  },
  { capture: true },
);

function renderOpenPanels(instances: string[]): void {
  openPanels = new Set(instances);
  networkPart.classList.toggle("is-panel-open", openPanels.has("quick_network"));
  trayButton.classList.toggle("is-panel-open", openPanels.has("tray_overflow"));
  volumePart.classList.toggle("is-panel-open", openPanels.has("quick_sound"));
  for (const slot of widgetSlots()) {
    const isOpen = openPanels.has(slot.dataset["instance"] ?? "");
    slot.classList.toggle("is-panel-open", isOpen);
    if (slot.hasAttribute("aria-haspopup")) slot.setAttribute("aria-expanded", String(isOpen));
  }
}

// ---- arranging widgets in the Dock (E14): menu, drag, drop from Studio ----

let catalog = new Map<string, WidgetManifest>();
let widgetInstances: WidgetInstance[] = [];

function applyWidgetInstances(instances: WidgetInstance[]): void {
  // A widget dropped from ARC Studio takes its gap as it arrives.
  if (studioDrop?.landing && instances.length > studioDrop.countBefore) {
    clearTimeout(studioDropTimer);
    studioDrop = null;
  }
  widgetInstances = instances;
  widgets.setInstances(instances);
}

const SIZE_CHOICES: Record<WidgetSize, { label: string; hint: string }> = {
  s: { label: "1×1", hint: "одна ячейка" },
  m: { label: "2×1", hint: "две ячейки" },
  l: { label: "3×1", hint: "три ячейки" },
};
/** Choices with more options than this are set in ARC Studio. */
const MENU_CHOICE_MAX = 3;
const STUDIO_PAGE_KEY = "arc.studio.page";

function openStudioOn(page: string): Promise<void> {
  // A Studio that opens now starts on this page; an open one is told to switch.
  localStorage.setItem(STUDIO_PAGE_KEY, page);
  return arc.openStudio(page);
}

function widgetMenuEntries(instance: WidgetInstance, manifest: WidgetManifest): MenuEntry[] {
  const entries: MenuEntry[] = [];
  if (manifest.sizes.length > 1) {
    entries.push({
      segments: {
        label: "Размер",
        options: manifest.sizes.map((size) => ({
          ...SIZE_CHOICES[size],
          checked: instance.size === size,
          run: () => arc.setWidgetSize(instance.id, size),
        })),
      },
    });
  }
  let more = false;
  for (const spec of manifest.settings) {
    if (spec.kind.kind !== "choice" || spec.kind.options.length > MENU_CHOICE_MAX) {
      more = true;
      continue;
    }
    const current = instance.settings[spec.key] ?? spec.default;
    entries.push({
      segments: {
        label: spec.label,
        options: spec.kind.options.map((option) => ({
          label: option.label,
          hint: option.label,
          checked: current === option.value,
          run: () => arc.setWidgetSetting(instance.id, spec.key, option.value),
        })),
      },
    });
  }
  entries.push("separator");
  if (more) {
    entries.push({ label: "Все настройки в ARC Studio…", run: () => openStudioOn("widgets"), restoreFocus: false });
  }
  entries.push({ label: "Убрать из Dock", run: () => removeWidget(instance.id), restoreFocus: true });
  return entries;
}

/** Removes a widget; it fades out where it stood while neighbours close up. */
function removeWidget(id: string, from?: HTMLElement): Promise<unknown> {
  const slot = from ?? widgetSlots().find((s) => s.dataset["instance"] === id);
  const where: Leaving | null =
    slot && !slot.hidden && ready
      ? {
          button: slot,
          offset: itemOffset(rectOf(slot), rectOf(dock), alignment),
          top: slot.offsetTop,
          width: slot.offsetWidth,
        }
      : null;
  return arc.widgetRemove(id).then(() => {
    if (where) leaveGhost(where);
  });
}

widgetGroup.addEventListener("contextmenu", (event) => {
  event.preventDefault();
  const slot = event.target instanceof Element ? event.target.closest<HTMLElement>(".widget") : null;
  const instance = widgetInstances.find((i) => i.id === slot?.dataset["instance"]);
  const manifest = instance ? catalog.get(instance.widget) : undefined;
  if (!slot || !instance || !manifest) return;
  openMenu(manifest.name, widgetMenuEntries(instance, manifest), slot);
});

// Drag a widget along the Dock to move it; drag it up off the Dock to remove it.

interface WidgetDragState {
  slot: HTMLElement;
  pointerId: number;
  startX: number;
  grab: number;
  active: boolean;
  before: string[];
  removing: boolean;
}

let widgetDrag: WidgetDragState | null = null;
let suppressWidgetClick = false;

const widgetOrder = (): string[] => widgetSlots().map((s) => s.dataset["instance"] ?? "");

function startWidgetDrag(event: PointerEvent, slot: HTMLElement): void {
  if (event.button !== 0 || !menu.hidden || studioDrop) return;
  // Music's own buttons stay buttons.
  if (event.target instanceof Element && event.target.closest("button")) return;
  widgetDrag = {
    slot,
    pointerId: event.pointerId,
    startX: event.clientX,
    grab: event.clientX - slot.getBoundingClientRect().left,
    active: false,
    before: widgetOrder(),
    removing: false,
  };
}

function finishWidgetDrag(commit: boolean): void {
  const state = widgetDrag;
  widgetDrag = null;
  if (!state?.active) return;
  const { slot } = state;
  slot.classList.remove("is-dragging", "is-removing");
  const from = slot.style.translate;
  slot.style.translate = "";
  if (from && !(commit && state.removing)) glide(slot, from);
  suppressWidgetClick = true;
  setTimeout(() => (suppressWidgetClick = false), 0);
  const id = slot.dataset["instance"] ?? "";
  if (commit && state.removing) {
    removeWidget(id, slot).catch(() => {
      flashFailure(slot);
      widgets.setInstances(widgetInstances);
    });
    return;
  }
  const after = widgetOrder();
  const changed = after.some((key, i) => key !== state.before[i]);
  if (commit && changed) {
    arc.widgetMove(id, after.indexOf(id)).catch(() => {
      flashFailure(slot);
      widgets.setInstances(widgetInstances);
    });
  } else if (changed) {
    widgets.setInstances(widgetInstances); // back to the saved order
  }
}

window.addEventListener("pointermove", (event) => {
  const state = widgetDrag;
  if (!state || event.pointerId !== state.pointerId) return;
  const dragged = state.slot;
  if (!state.active) {
    if (Math.abs(event.clientX - state.startX) < DRAG_THRESHOLD_PX) return;
    state.active = true;
    magnifier.reset();
    hideTooltip();
    leavePreview(true);
    dragged.setPointerCapture(event.pointerId);
    dragged.classList.add("is-dragging");
  }
  const box = dock.getBoundingClientRect();
  const inner = { left: box.left + dock.clientLeft, right: box.right - dock.clientLeft };
  // Above the Dock by more than a cell: let go to remove.
  state.removing = event.clientY < box.top - cssPx("--arc-dock-cell-size") / 2;
  dragged.classList.toggle("is-removing", state.removing);
  const others = widgetSlots().filter((s) => s !== dragged && !s.hidden);
  const centre = event.clientX - state.grab + dragged.offsetWidth / 2;
  const before = others.find((s) => centre < inner.left + s.offsetLeft + s.offsetWidth / 2);
  const last = others.at(-1);
  if (before && dragged.nextElementSibling !== before) {
    withGlide(() => before.before(dragged), dragged);
  } else if (!before && last && last.nextElementSibling !== dragged) {
    withGlide(() => last.after(dragged), dragged);
  }
  const offset = dragOffset(event.clientX, state.grab, inner.left + dragged.offsetLeft, dragged.offsetWidth, inner);
  dragged.style.translate = `${offset}px 0`;
});
window.addEventListener("pointerup", (event) => {
  if (widgetDrag && event.pointerId === widgetDrag.pointerId) finishWidgetDrag(true);
});
window.addEventListener("pointercancel", () => finishWidgetDrag(false));
window.addEventListener("blur", () => finishWidgetDrag(false));

// Widgets dragged from ARC Studio's gallery: a gap opens where they will land.

interface StudioDrop {
  widget: string;
  size: WidgetSize;
  slot: HTMLElement;
  /** Among the visible widgets. */
  index: number;
  landing: boolean;
  countBefore: number;
}

let studioDrop: StudioDrop | null = null;
let studioDropTimer: ReturnType<typeof setTimeout> | undefined;

const visibleWidgetSlots = (): HTMLElement[] => widgetSlots().filter((s) => !s.hidden);

/** Puts `gap` at `index` among the visible widgets (DOM only). */
function placeSlotAmongWidgets(gap: HTMLElement, index: number): void {
  insertAt(gap, visibleWidgetSlots(), index, () => widgetGroup.append(gap));
}

/** The configuration index for a place among the visible widgets. */
function configIndex(visibleIndex: number): number {
  const all = widgetSlots();
  const at = visibleWidgetSlots()[visibleIndex];
  return at ? all.indexOf(at) : all.length;
}

function clearStudioDrop(): void {
  clearTimeout(studioDropTimer);
  const state = studioDrop;
  studioDrop = null;
  if (state?.slot.isConnected) withGlide(() => state.slot.remove());
}

function onStudioDrag(drag: WidgetDrag): void {
  const manifest = catalog.get(drag.widget);
  if (!ready || !manifest || drag.phase === "cancel") return clearStudioDrop();
  if (studioDrop?.landing) return;
  const over =
    !dock.classList.contains("is-concealed") &&
    insideRect(dock.getBoundingClientRect(), drag.x, drag.y, cssPx("--arc-dock-drop-margin"));
  if (!over) return clearStudioDrop();
  if (studioDrop?.widget !== drag.widget || studioDrop.size !== drag.size) {
    clearStudioDrop();
    hideTooltip();
    leavePreview(true);
    closeMenu(false);
    magnifier.reset();
    studioDrop = {
      widget: drag.widget,
      size: drag.size,
      slot: createDropSlot(cellsOf(drag.size)),
      index: -1,
      landing: false,
      countBefore: 0,
    };
  }
  const state = studioDrop;
  const visible = visibleWidgetSlots();
  const index = dropIndex(restingCentres(visible, state.slot), drag.x);
  if (!state.slot.isConnected || index !== state.index) {
    state.index = index;
    placeSlot(state.slot, visible, index, () => widgetGroup.append(state.slot));
  }
  if (drag.phase !== "drop") return;
  state.landing = true;
  state.countBefore = widgetInstances.length;
  studioDropTimer = setTimeout(clearStudioDrop, FILE_DROP_SETTLE_MS);
  arc.widgetAdd(drag.widget, configIndex(index), drag.size).catch((e: unknown) => {
    if (studioDrop !== state) return;
    clearTimeout(studioDropTimer);
    state.slot.classList.add("is-failed");
    state.slot.dataset["tooltip"] = e instanceof Error ? e.message : String(e);
    showTooltip(state.slot);
    studioDropTimer = setTimeout(() => {
      if (tooltipAnchor === state.slot) hideTooltip();
      clearStudioDrop();
    }, FILE_DROP_ERROR_MS);
  });
}

async function startWidgets(): Promise<void> {
  // Subscribe first; the snapshot only fills in what events have not.
  await arc.onWidgetData((data) => widgets.onData(data));
  await arc.onWidgetInstances(applyWidgetInstances);
  await arc.onPanelsOpen(renderOpenPanels);
  await arc.onWidgetDrag(onStudioDrag);
  const snapshot = await arc.getWidgets();
  for (const m of snapshot.catalog) if (m.presentations.includes("expanded")) expandable.add(m.id);
  catalog = new Map(snapshot.catalog.map((m) => [m.id, m]));
  widgets.setCatalog(snapshot.catalog);
  applyWidgetInstances(snapshot.instances);
  widgets.onSnapshotData(snapshot.data);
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
  /** Where in the item the pointer grabbed it, so the item follows the pointer. */
  grab: number;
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
  drag = {
    view,
    pointerId: event.pointerId,
    startX: event.clientX,
    grab: event.clientX - view.button.getBoundingClientRect().left,
    active: false,
    before: pinnedKeys(),
  };
}

function finishDrag(commit: boolean): void {
  const state = drag;
  drag = null;
  if (!state?.active) return;
  const dropped = state.view.button;
  dropped.classList.remove("is-dragging");
  // Settle into the slot from wherever the pointer left the item.
  const from = dropped.style.translate;
  dropped.style.translate = "";
  if (from) glide(dropped, from);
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
    magnifier.reset();
    hideTooltip();
    dragged.setPointerCapture(event.pointerId);
    dragged.classList.add("is-dragging");
  }
  // Pinned items stay first: the dragged one moves only among them. Slots
  // are compared at their resting places, so gliding neighbours never make
  // the order flip back and forth.
  const box = dock.getBoundingClientRect();
  const inner = { left: box.left + dock.clientLeft, right: box.right - dock.clientLeft };
  const others = pinnedButtons().filter((b) => b !== dragged);
  // The dragged item swaps places once its centre crosses a neighbour's centre.
  const centre = event.clientX - drag.grab + dragged.offsetWidth / 2;
  const before = others.find((b) => centre < inner.left + b.offsetLeft + b.offsetWidth / 2);
  const last = others.at(-1);
  if (before && dragged.nextElementSibling !== before) {
    withGlide(() => appList.insertBefore(dragged, before), dragged);
  } else if (!before && last && last.nextElementSibling !== dragged) {
    withGlide(() => last.after(dragged), dragged);
  }
  // The item itself follows the pointer inside the Dock.
  const offset = dragOffset(event.clientX, drag.grab, inner.left + dragged.offsetLeft, dragged.offsetWidth, inner);
  dragged.style.translate = `${offset}px 0`;
});
appList.addEventListener("pointerup", (event) => {
  if (drag && event.pointerId === drag.pointerId) finishDrag(true);
});
appList.addEventListener("pointercancel", () => finishDrag(false));
window.addEventListener("blur", () => finishDrag(false));

// ---- dropping onto the Dock: a gap opens where the item will land ----------

/** An empty slot `cells` Dock cells wide that marks where a drop lands. */
function createDropSlot(cells: number): HTMLElement {
  const el = h("div", { class: "dock-item dock-drop-slot", "aria-hidden": "true" });
  el.style.setProperty("--cells", String(cells));
  return el;
}

/**
 * Horizontal centres (CSS px in the window) of `items` at their resting
 * places, as if `slot` were not there, so the gap opening never makes the
 * landing place flip back and forth.
 */
function restingCentres(items: readonly HTMLElement[], slot: HTMLElement | null): number[] {
  const box = dock.getBoundingClientRect();
  const left = box.left + dock.clientLeft;
  const shift = slot?.isConnected ? slot.offsetWidth + cssPx("--arc-dock-gap") : 0;
  return items.map((el) => {
    const after =
      slot?.isConnected === true && (slot.compareDocumentPosition(el) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0;
    return left + el.offsetLeft - (after ? shift : 0) + el.offsetWidth / 2;
  });
}

/** Puts `slot` before `items[index]`, after the last item, or via `fallback`. */
function insertAt(slot: HTMLElement, items: readonly HTMLElement[], index: number, fallback: () => void): void {
  const before = items[index];
  const last = items.at(-1);
  if (before) before.before(slot);
  else if (last) last.after(slot);
  else fallback();
}

/** Like `insertAt`, with neighbours gliding aside and a new gap growing in. */
function placeSlot(slot: HTMLElement, items: readonly HTMLElement[], index: number, fallback: () => void): void {
  const fresh = !slot.isConnected;
  withGlide(() => insertAt(slot, items, index, fallback), slot);
  if (fresh) enter(slot);
}

// Files from Explorer: programs and shortcuts are pinned where they are dropped.

interface FileDrop {
  slot: HTMLElement;
  index: number;
  /** Dropped: the gap stays until the new pin takes its place. */
  landing: boolean;
  pinsBefore: number;
}

let fileDrop: FileDrop | null = null;
let fileDropTimer: ReturnType<typeof setTimeout> | undefined;
const FILE_DROP_SETTLE_MS = 2500;
const FILE_DROP_ERROR_MS = 2200;

function placeFileSlot(x: number): void {
  const state = fileDrop;
  if (!state || state.landing) return;
  const pins = pinnedButtons();
  const index = dropIndex(restingCentres(pins, state.slot), x);
  if (state.slot.isConnected && index === state.index) return;
  state.index = index;
  placeSlot(state.slot, pins, index, () => appList.prepend(state.slot));
}

function clearFileDrop(): void {
  clearTimeout(fileDropTimer);
  const state = fileDrop;
  fileDrop = null;
  if (state?.slot.isConnected) withGlide(() => state.slot.remove());
}

function dropFiles(paths: readonly string[], x: number): void {
  const state = fileDrop;
  const pinnable = pinnablePaths(paths);
  if (!state || pinnable.length === 0) return clearFileDrop();
  placeFileSlot(x);
  state.landing = true;
  state.pinsBefore = pinnedButtons().length;
  fileDropTimer = setTimeout(clearFileDrop, FILE_DROP_SETTLE_MS);
  arc
    .dockPinPaths(pinnable, state.index)
    .then((config) => {
      // Everything was pinned already: nothing will take the gap.
      if (config.dock.pinned.length <= state.pinsBefore && fileDrop === state) clearFileDrop();
    })
    .catch((e: unknown) => {
      if (fileDrop !== state) return;
      clearTimeout(fileDropTimer);
      state.slot.classList.add("is-failed");
      state.slot.dataset["tooltip"] = e instanceof Error ? e.message : String(e);
      showTooltip(state.slot);
      fileDropTimer = setTimeout(() => {
        if (tooltipAnchor === state.slot) hideTooltip();
        clearFileDrop();
      }, FILE_DROP_ERROR_MS);
    });
}

function onFileDrop(event: DragDropEvent): void {
  if (!ready) return;
  const x = (position: { x: number }): number => position.x / window.devicePixelRatio;
  switch (event.type) {
    case "enter": {
      clearFileDrop();
      // Nothing ARC can pin (documents, folders): no gap opens.
      if (pinnablePaths(event.paths).length === 0) return;
      hideTooltip();
      leavePreview(true);
      closeMenu(false);
      magnifier.reset();
      fileDrop = { slot: createDropSlot(1), index: -1, landing: false, pinsBefore: 0 };
      placeFileSlot(x(event.position));
      break;
    }
    case "over":
      placeFileSlot(x(event.position));
      break;
    case "drop":
      dropFiles(event.paths, x(event.position));
      break;
    case "leave":
      if (!fileDrop?.landing) clearFileDrop();
      break;
  }
}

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
  statusButton.setAttribute("aria-label", `Сеть и звук. ${labels.join(". ")}`);
}

/**
 * The indicator a click on the status button meant: the one under the
 * pointer, or the nearest; the keyboard opens the network panel.
 */
function quickPartAt(event: MouseEvent): HTMLElement {
  const parts = [networkPart, volumePart, batteryPart].filter((p) => !p.hidden);
  if (event.detail === 0) return networkPart;
  let best = networkPart;
  let distance = Number.POSITIVE_INFINITY;
  for (const part of parts) {
    const r = part.getBoundingClientRect();
    const d = Math.abs(event.clientX - (r.left + r.width / 2));
    if (d < distance) {
      distance = d;
      best = part;
    }
  }
  return best;
}

/** E17: ARC Quick, ARC's own network and sound panels (ADR-0016). */
function openQuick(instance: "quick_network" | "quick_sound", part: HTMLElement): void {
  hideTooltip();
  leavePreview(true);
  arc
    .panelToggle({ instance, anchor: rectOf(part), dockTop: restingRect(dock).y })
    .catch((e: unknown) => {
      void arc.log("warn", `quick panel failed: ${String(e)}`);
      flashFailure(statusButton);
    });
}

function openSurface(button: HTMLElement, surface: SystemSurface): void {
  hideTooltip();
  arc.openSystemSurface(surface).catch(() => flashFailure(button));
}

// ---- ARC Tray, variant B: app icons (E18, ADR-0017) --------------------------

const trayIcons = element<HTMLElement>(".dock-tray-icons");
const trayButtons = new Map<string, { button: HTMLButtonElement; img: HTMLImageElement; id: string }>();
/** ARC hosts the notification area: the chevron opens ARC's own overflow. */
let trayHosting = false;

function trayButtonFor(id: string): { button: HTMLButtonElement; img: HTMLImageElement; id: string } {
  const img = h("img", { alt: "", draggable: "false" });
  const button = h("button", { class: "dock-sys dock-tray-icon", type: "button" }, img);
  const entry = { button, img, id };
  bindTooltip(button);
  bindTrayButton(
    button,
    () => entry.id,
    arc.trayClick,
    () => flashFailure(button),
    () => hideTooltip(),
  );
  return entry;
}

function renderTray(state: TrayState): void {
  trayHosting = state.hosting;
  const docked = state.hosting ? dockedItems(state.items) : [];
  const hidden = state.hosting ? hiddenItems(state.items).length : 0;
  const entering: HTMLElement[] = [];
  withGlide(() => {
    const seen = new Set<string>();
    for (const item of docked) {
      seen.add(item.id);
      let entry = trayButtons.get(item.id);
      if (!entry) {
        entry = trayButtonFor(item.id);
        trayButtons.set(item.id, entry);
        entering.push(entry.button);
      }
      if (item.icon && entry.img.getAttribute("src") !== item.icon) entry.img.src = item.icon;
      const label = trayLabel(item);
      entry.button.setAttribute("aria-label", label);
      setPartLabel(entry.button, label);
      // Appending in order also moves an icon whose place changed.
      if (trayIcons.children[seen.size - 1] !== entry.button) trayIcons.append(entry.button);
    }
    for (const [id, entry] of trayButtons) {
      if (seen.has(id)) continue;
      trayButtons.delete(id);
      if (tooltipAnchor === entry.button) hideTooltip();
      entry.button.remove();
    }
    // Hosting: the chevron is only there when something is hidden.
    trayButton.hidden = state.hosting && hidden === 0;
    const label = state.hosting ? `Скрытые значки (${hidden})` : "Показать скрытые значки";
    trayButton.setAttribute("aria-label", label);
    setPartLabel(trayButton, label);
  });
  if (ready) for (const button of entering) enter(button);
  scheduleLayout();
}

function openTrayOverflow(): void {
  hideTooltip();
  leavePreview(true);
  arc
    .panelToggle({ instance: "tray_overflow", anchor: rectOf(trayButton), dockTop: restingRect(dock).y })
    .catch((e: unknown) => {
      void arc.log("warn", `tray overflow failed: ${String(e)}`);
      flashFailure(trayButton);
    });
}

function bindSystem(): void {
  bindTooltip(trayButton);
  for (const part of [networkPart, volumePart, batteryPart]) bindTooltip(part);
  trayButton.addEventListener("click", () => {
    if (trayHosting) openTrayOverflow();
    else openSurface(trayButton, "tray");
  });
  statusButton.addEventListener("click", (event) => {
    const part = quickPartAt(event);
    if (part === batteryPart) openSurface(statusButton, "quickSettings");
    else openQuick(part === volumePart ? "quick_sound" : "quick_network", part);
  });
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
  alignment = config.dock.alignment;
  magnifySettings = config.dock.magnify;
  // Turned off: settle back now rather than on the next pointer move.
  if (!magnifySettings.enabled) magnifier.leave();
}

// ---- reveal (E5: Dock reveal uses the slow duration) ------------------------

/** If Windows never reports the window as shown, reveal anyway after this. */
const REVEAL_FALLBACK_MS = 2000;
let revealFallback: ReturnType<typeof setTimeout> | undefined;

/** Hidden by Windows (full-screen app): appear again with the reveal. */
function conceal(): void {
  clearTimeout(revealFallback);
  clearTimeout(revealTimer);
  dock.classList.add("is-concealed");
}

/**
 * WebView2 output reaches the screen 100–300 ms after Windows shows the
 * window (measured on Windows 11 26300, software rendering). The page keeps
 * running meanwhile, so an animation started at once would finish unseen.
 */
const REVEAL_SETTLE_MS = 300;
let revealTimer: ReturnType<typeof setTimeout> | undefined;

/** The window is on screen: the Dock rises into place. */
function reveal(): void {
  clearTimeout(revealFallback);
  clearTimeout(revealTimer);
  if (!dock.classList.contains("is-concealed")) return;
  revealTimer = setTimeout(() => {
    if (!dock.classList.contains("is-concealed")) return;
    dock.classList.remove("is-concealed");
    animate(
      dock,
      [
        { opacity: 0, translate: "0 12px" },
        { opacity: 1, translate: "0 0" },
      ],
      "slow",
      "emphasized",
    );
  }, REVEAL_SETTLE_MS);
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
  await arc.onTrayState(renderTray);
  await arc.onDockVisibility((visible) => (visible ? reveal() : conceal()));
  await arc.onFileDrop(onFileDrop);
  await arc.onPreviewHidden(() => {
    previewOpen = false;
  });

  const [config, state, status] = await Promise.all([
    arc.getConfig(),
    arc.getDockState(),
    arc.getSystemStatus(),
  ]);
  applyAppearance(config);
  applyDockState(state);
  renderSystem(status);
  // The tray never holds the Dock back.
  await arc
    .trayState()
    .then(renderTray)
    .catch((e: unknown) => void arc.log("warn", `tray_state failed: ${String(e)}`));
  await resync();
  // Widgets never hold the Dock back: a failure here leaves the rest working.
  await startWidgets().catch((e: unknown) => void arc.log("error", `ARC Widgets failed to start: ${String(e)}`));

  // Re-request icons at the new pixel density when the DPI changes.
  matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`).addEventListener("change", render);

  // Show the Dock only after fonts and icons are ready, so it never appears
  // half-drawn; a slow icon cannot hold it back for long.
  await Promise.race([
    Promise.all([document.fonts.ready, decodeIcons()]),
    new Promise((resolve) => setTimeout(resolve, FIRST_PAINT_TIMEOUT_MS)),
  ]);
  // Laid out but transparent until ARC Core reports the window as shown.
  conceal();
  dock.hidden = false;
  ready = true;
  scheduleLayout();
  revealFallback = setTimeout(reveal, REVEAL_FALLBACK_MS);
}

main().catch((e: unknown) => {
  void arc.log("error", `ARC Dock failed to start: ${String(e)}`);
});
