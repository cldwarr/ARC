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
import type { DockAlignment } from "@contracts/DockAlignment";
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
import { afterAnimation, animate, timeToken } from "../components/motion";
import { arc, forwardErrorsToLog } from "../services/ipc";
import { applyReducedMotion, applyTheme } from "../services/theme";
import { formatClock, startClock } from "./clock";
import { type DockMetrics, computeLayout, placeAbove, placeTooltip, sameLayout } from "./geometry";
import { anchorPoint, dragOffset, glideDeltas, itemOffset } from "./glide";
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

new ResizeObserver(scheduleLayout).observe(dock);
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
  return ms > 0 ? ms : 500;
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
    restingRect(dock).y,
    cssPx("--arc-tooltip-gap"),
  );
  tooltip.style.transform = `translate(${placed.x}px, ${placed.y}px)`;
  tooltipBox = placed;
  scheduleLayout();
  if (appearing) {
    animate(
      tooltip,
      [
        { opacity: 0, translate: "0 4px" },
        { opacity: 1, translate: "0 0" },
      ],
      "fast",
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

// ---- window previews (E11, ADR-0012) ----------------------------------------

/** A preview is open or was asked for; ARC Core reports when it hides. */
let previewOpen = false;
let previewTimer: ReturnType<typeof setTimeout> | undefined;

function previewDelayMs(): number {
  const ms = timeToken("--arc-preview-delay");
  return ms > 0 ? ms : 400;
}

function requestPreview(view: ItemView): void {
  clearTimeout(previewTimer);
  if (view.item.windows.length === 0 || !menu.hidden || drag?.active) return;
  previewOpen = true;
  hideTooltip();
  arc
    .previewShow({ key: view.item.key, anchor: rectOf(view.button), dockTop: restingRect(dock).y })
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
    if (view.item.windows.length === 0) {
      leavePreview(false);
      return;
    }
    // Moving from one app to another swaps the preview at once (no delay,
    // no appear animation); the first one waits like a tooltip.
    if (previewOpen) requestPreview(view);
    else previewTimer = setTimeout(() => requestPreview(view), previewDelayMs());
  });
  view.button.addEventListener("pointerleave", (event) => {
    const next = event.relatedTarget;
    if (next instanceof Element && next.closest(".dock-app")) return; // its enter decides
    leavePreview(false);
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

function openMenu(item: TaskbarItem, anchor: HTMLElement): void {
  leavePreview(true);
  closeMenu(false);
  finishMenuClose();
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
  view.button.dataset["preview"] = String(item.windows.length > 0);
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
  for (const slot of widgetGroup.children) {
    if (slot instanceof HTMLElement && !slot.hidden) out.set(`widget:${slot.dataset["instance"] ?? ""}`, slot);
  }
  return out;
}

function measureOffsets(targets: ReadonlyMap<string, HTMLElement>): Map<string, number> {
  const box = rectOf(dock);
  const out = new Map<string, number>();
  for (const [key, el] of targets) out.set(key, itemOffset(rectOf(el), box, alignment));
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
  button: HTMLButtonElement;
  offset: number;
  top: number;
  width: number;
}

/** A removed app fades out where it stood while its neighbours close the gap. */
function leaveGhost({ button, offset, top, width }: Leaving): void {
  const box = rectOf(dock);
  const ghost = button.cloneNode(true) as HTMLButtonElement;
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
  animate(
    el,
    [
      { opacity: 0, scale: "0.5" },
      { opacity: 1, scale: "1" },
    ],
    "base",
    "emphasized",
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
    const ordered: HTMLButtonElement[] = [];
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
    const shown = [...appList.children];
    if (shown.length !== ordered.length || shown.some((el, i) => el !== ordered[i])) {
      appList.replaceChildren(...ordered);
    }
  });
  for (const button of entering) enter(button);
  for (const gone of leaving) leaveGhost(gone);
}

// ---- ARC Widgets (Phase 6) -------------------------------------------------

function widgetSlots(): HTMLElement[] {
  return [...widgetGroup.children].filter((el): el is HTMLElement => el instanceof HTMLElement);
}

/** A widget shows, hides or resizes: neighbours glide, new ones grow in. */
function widgetLayout(change: () => void): void {
  const hiddenBefore = new Map(widgetSlots().map((s) => [s, s.hidden]));
  withGlide(change);
  if (!ready) return;
  for (const slot of widgetSlots()) {
    if (hiddenBefore.get(slot) === true && !slot.hidden) enter(slot);
  }
}

const widgets = new WidgetHost<HTMLElement>(builtinWidgets, {
  createSlot: (instance) =>
    h("div", {
      class: "widget",
      "data-instance": instance.id,
      "data-widget": instance.widget,
    }),
  place: (slots) => {
    const shown = widgetSlots();
    if (shown.length === slots.length && shown.every((el, i) => el === slots[i])) return;
    widgetLayout(() => widgetGroup.replaceChildren(...slots));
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

async function startWidgets(): Promise<void> {
  // Subscribe first; the snapshot only fills in what events have not.
  await arc.onWidgetData((data) => widgets.onData(data));
  await arc.onWidgetInstances((instances) => widgets.setInstances(instances));
  const snapshot = await arc.getWidgets();
  widgets.setCatalog(snapshot.catalog);
  widgets.setInstances(snapshot.instances);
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
  alignment = config.dock.alignment;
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
  await arc.onDockVisibility((visible) => (visible ? reveal() : conceal()));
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
