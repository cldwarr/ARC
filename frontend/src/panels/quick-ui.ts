/** Shared pieces of the ARC Quick panels (ADR-0016). */
import type { SettingsPage } from "@contracts/SettingsPage";
import { h } from "../components/dom";
import { arc } from "../services/ipc";
import { quickGlyph } from "./quick-glyphs";
import { clampPercent } from "./quick-model";

/** A quick panel's content, mounted by the panel page. */
export interface QuickView {
  title: string;
  el: HTMLElement;
  /** Settles once the first data is shown (the panel reports its size then). */
  ready: Promise<void>;
  /** The panel opened / closed: start and stop refreshing. */
  open(): void;
  close(): void;
}

export interface Slider {
  el: HTMLElement;
  input: HTMLInputElement;
  /** Shows a value (ignored while the user holds the slider). */
  set(percent: number, muted?: boolean): void;
  /** The user is dragging it. */
  held(): boolean;
}

/** Wheel step of a slider, in percent (the Dock uses the same). */
const WHEEL_STEP = 2;

/**
 * A 0–100 slider: a filled track, a thumb that grows while held, wheel
 * support. `onChange` runs at most once per frame while dragging.
 */
export function slider(label: string, onChange: (percent: number) => void): Slider {
  const input = h("input", { class: "quick-slider-input", type: "range", min: "0", max: "100", step: "1", "aria-label": label });
  const el = h("span", { class: "quick-slider" }, input);
  let holding = false;
  let frame = 0;
  const paint = (): void => el.style.setProperty("--value", `${input.value}%`);
  const emit = (): void => {
    paint();
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      onChange(clampPercent(Number(input.value)));
    });
  };
  input.addEventListener("input", emit);
  input.addEventListener("pointerdown", () => {
    holding = true;
    el.classList.add("is-held");
  });
  const release = (): void => {
    holding = false;
    el.classList.remove("is-held");
  };
  input.addEventListener("pointerup", release);
  input.addEventListener("pointercancel", release);
  input.addEventListener("blur", release);
  el.addEventListener(
    "wheel",
    (event) => {
      event.preventDefault();
      input.value = String(clampPercent(Number(input.value) + (event.deltaY < 0 ? WHEEL_STEP : -WHEEL_STEP)));
      emit();
    },
    { passive: false },
  );
  return {
    el,
    input,
    set(percent, muted = false) {
      if (holding) return;
      input.value = String(percent);
      el.classList.toggle("is-muted", muted);
      paint();
    },
    held: () => holding,
  };
}

/** A short shake on a control whose action failed. */
export function failFlash(el: Element): void {
  el.classList.remove("is-failed");
  void (el as HTMLElement).offsetWidth;
  el.classList.add("is-failed");
  el.addEventListener("animationend", () => el.classList.remove("is-failed"), { once: true });
}

/** "Open in Windows Settings" footer link. */
export function settingsLink(label: string, page: SettingsPage): HTMLElement {
  const button = h("button", { class: "quick-link", type: "button" }, quickGlyph.gear(), h("span", {}, label));
  button.addEventListener("click", () => {
    void arc.quickOpenSettings(page).then(() => arc.panelClose()).catch(() => failFlash(button));
  });
  return h("div", { class: "quick-row quick-footer" }, button);
}

/** A big toggle tile (Wi‑Fi, Bluetooth, airplane mode). */
export function toggleTile(label: string, glyph: SVGSVGElement): { el: HTMLButtonElement; set(on: boolean | undefined): void; detail: HTMLElement } {
  const detail = h("span", { class: "quick-tile-detail" });
  const el = h(
    "button",
    { class: "quick-tile", type: "button", "aria-pressed": "false" },
    h("span", { class: "quick-tile-icon" }, glyph),
    h("span", { class: "quick-tile-text" }, h("span", { class: "quick-tile-label" }, label), detail),
  );
  return {
    el,
    detail,
    set(on) {
      el.hidden = on === undefined;
      el.setAttribute("aria-pressed", String(on === true));
      detail.textContent = on ? "Вкл." : "Выкл.";
    },
  };
}
