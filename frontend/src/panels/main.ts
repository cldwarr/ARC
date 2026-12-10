/**
 * ARC Panels (ADR-0013): one window per widget instance shows its Expanded
 * view above the Dock. ARC Core places, shows and hides the window; this page
 * draws the chrome (title, pin, close), mounts the view, reports its natural
 * size and plays the open and close transitions.
 */
import "@fontsource-variable/inter";
import "../styles/base.css";
import "./panel.css";

import type { ArcConfig } from "@contracts/ArcConfig";
import type { PanelState } from "@contracts/PanelState";
import type { WidgetData } from "@contracts/WidgetData";
import type { WidgetInstance } from "@contracts/WidgetInstance";
import type { WidgetManifest } from "@contracts/WidgetManifest";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { h } from "../components/dom";
import { arc, forwardErrorsToLog } from "../services/ipc";
import { applyReducedMotion, applyTheme } from "../services/theme";
import { builtinWidgets } from "../widgets/builtin";
import { glyph } from "../widgets/builtin/glyphs";
import { isValidData, type ExpandedView } from "../widgets/sdk";
import { panelInstance, panelWidthClass } from "./label";
import { networkView } from "./quick-network";
import { soundView } from "./quick-sound";
import type { QuickView } from "./quick-ui";
import { trayOverflowView } from "./tray-overflow";

function need<T extends Element>(selector: string): T {
  const el = document.querySelector<T>(selector);
  if (!el) throw new Error(`panel markup is missing ${selector}`);
  return el;
}

const panel = need<HTMLElement>(".panel");
const title = need<HTMLElement>(".panel-title");
const body = need<HTMLElement>(".panel-body");
const pin = need<HTMLButtonElement>(".panel-pin");
const close = need<HTMLButtonElement>(".panel-close");

const instanceId = panelInstance(getCurrentWebviewWindow().label);

let manifest: WidgetManifest | undefined;
/** ARC Quick (ADR-0016): the built-in network and sound panels. */
let quick: QuickView | undefined;
let view: ExpandedView | undefined;
let open = false;
let pinned = false;

// ---- chrome --------------------------------------------------------------------

pin.append(glyph.pin());
close.append(glyph.close());
title.id = "panel-title";
panel.setAttribute("aria-labelledby", title.id);
panel.tabIndex = -1;

function renderPin(): void {
  const label = pinned ? "Открепить" : "Закрепить";
  pin.setAttribute("aria-pressed", String(pinned));
  pin.setAttribute("aria-label", label);
  pin.title = pinned ? "Открепить: закрывать при щелчке мимо" : "Закрепить: не закрывать при щелчке мимо";
  panel.dataset["pinned"] = String(pinned);
}
renderPin();

pin.addEventListener("click", () => {
  pinned = !pinned;
  renderPin();
  arc.panelSetPinned(pinned).catch((e: unknown) => void arc.log("warn", `panel pin failed: ${String(e)}`));
});
close.addEventListener("click", () => void arc.panelClose().catch(() => undefined));
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    event.preventDefault();
    void arc.panelClose().catch(() => undefined);
  }
});

// ---- view ----------------------------------------------------------------------

function failed(error: unknown): void {
  void arc.log("error", `panel ${instanceId}: ${String(error)}`);
  try {
    view?.destroy?.();
  } catch {
    // Already broken.
  }
  view = undefined;
  body.replaceChildren(h("p", { class: "panel-note" }, "Не удалось показать виджет"));
}

function guard(action: () => void): void {
  if (!view) return;
  try {
    action();
  } catch (error) {
    failed(error);
  }
}

function mount(instance: WidgetInstance, found: WidgetManifest): void {
  manifest = found;
  title.textContent = found.name;
  panel.classList.add(panelWidthClass(found.id));
  const definition = builtinWidgets.get(found.id);
  if (!definition?.mountExpanded) {
    body.replaceChildren(h("p", { class: "panel-note" }, "У этого виджета нет панели"));
    return;
  }
  try {
    view = definition.mountExpanded(body, {
      instance,
      manifest: found,
      command: (command) => arc.widgetCommand(instance.id, command),
    });
  } catch (error) {
    failed(error);
  }
}

function onData(data: WidgetData): void {
  if (!manifest?.provider || data.provider !== manifest.provider || !isValidData(data)) return;
  guard(() => view?.update?.(data));
}

function onInstances(instances: WidgetInstance[]): void {
  const next = instances.find((i) => i.id === instanceId);
  if (next) guard(() => view?.configure?.(next));
}

// ---- size and transitions ------------------------------------------------------

function reportSize(): void {
  const radius = Number.parseFloat(getComputedStyle(panel).borderTopLeftRadius) || 0;
  // offset sizes ignore the appear transform.
  arc
    .panelSetSize({ width: panel.offsetWidth, height: panel.offsetHeight, radius })
    .catch((e: unknown) => void arc.log("warn", `panel_set_size failed: ${String(e)}`));
}

function reducedMotion(): boolean {
  return document.documentElement.dataset["reduceMotion"] === "true";
}

function finishClose(): void {
  panel.classList.remove("is-closing");
  void arc.panelHidden().catch(() => undefined);
}

/** The rows that follow the panel in one after another (E12). */
const STAGGERED = ".stat, .media-info, .media-controls, .clock-panel > *, .panel-note, .quick > *, .tray-cell";

function markStagger(): void {
  let i = 0;
  for (const el of body.querySelectorAll<HTMLElement>(STAGGERED)) {
    if (el.closest("[hidden]")) continue;
    el.dataset["stagger"] = "";
    el.style.setProperty("--i", String(i));
    i += 1;
  }
}

function onState(state: PanelState): void {
  pinned = state.pinned;
  renderPin();
  if (state.maxHeight > 0) panel.style.maxHeight = `${Math.floor(state.maxHeight)}px`;

  if (state.open && !open) {
    open = true;
    panel.classList.remove("is-closing");
    markStagger();
    panel.classList.remove("is-open");
    void panel.offsetWidth; // restart the animation
    panel.classList.add("is-open");
    panel.focus({ preventScroll: true });
    quick?.open();
  } else if (!state.open && open) {
    open = false;
    quick?.close();
    panel.classList.remove("is-open");
    if (reducedMotion()) {
      finishClose();
    } else {
      panel.classList.add("is-closing");
    }
  }
}

panel.addEventListener("animationend", (event) => {
  if (event.target === panel && panel.classList.contains("is-closing")) finishClose();
});

// ---- start ---------------------------------------------------------------------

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

  if (instanceId === "quick_network" || instanceId === "quick_sound" || instanceId === "tray_overflow") {
    quick =
      instanceId === "quick_network" ? networkView() : instanceId === "quick_sound" ? soundView() : trayOverflowView();
    title.textContent = quick.title;
    panel.classList.add("is-regular", "is-quick");
    if (instanceId === "tray_overflow") panel.classList.add("is-tray");
    body.replaceChildren(quick.el);
    await quick.ready;
    await arc.onPanelState(onState);
    panel.hidden = false;
    new ResizeObserver(reportSize).observe(panel);
    return;
  }

  const snapshot = await arc.getWidgets();
  const instance = snapshot.instances.find((i) => i.id === instanceId);
  const found = instance && snapshot.catalog.find((m) => m.id === instance.widget);
  if (!instance || !found) {
    title.textContent = "Виджет";
    body.replaceChildren(h("p", { class: "panel-note" }, "Виджет удалён"));
  } else {
    mount(instance, found);
    for (const data of snapshot.data) onData(data);
  }

  await arc.onWidgetData(onData);
  await arc.onWidgetInstances(onInstances);
  await arc.onPanelState(onState);

  panel.hidden = false;
  new ResizeObserver(reportSize).observe(panel);
}

void main();
