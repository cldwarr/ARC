/**
 * ARC Noir (E19): small animated pictures of ARC — the page heroes, the
 * home carousel and the first-run guide use them. Everything moves with CSS
 * (studio.css, «scenes»); with reduced motion the pictures stand still.
 * Colours are tokens, so a scene painted with `paintPalette` shows that theme.
 */
import type { ReplacementLevel } from "@contracts/ReplacementLevel";
import type { ThemePreference } from "@contracts/ThemePreference";
import { h } from "../components/dom";
import { type Palette, paintPalette } from "../services/theme";
import { icon } from "./icons";

const NS = "http://www.w3.org/2000/svg";

function svgEl<K extends keyof SVGElementTagNameMap>(
  tag: K,
  attrs: Record<string, string | number> = {},
  ...children: SVGElement[]
): SVGElementTagNameMap[K] {
  const el = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, String(v));
  el.append(...children);
  return el;
}

/**
 * Staggered elements carry `data-k`; it becomes `--k` through the CSSOM
 * (the content security policy forbids `style` attributes).
 */
function applyK(root: Element): void {
  for (const el of root.querySelectorAll<HTMLElement | SVGElement>("[data-k]")) {
    el.style.setProperty("--k", el.dataset["k"] ?? "0");
  }
}

/** The light «screen» every scene sits on. */
function screen(kind: string, ...children: Node[]): HTMLElement {
  const el = h("div", { class: `scene scene-${kind}`, "aria-hidden": "true" }, h("div", { class: "scene-screen" }, ...children));
  applyK(el);
  return el;
}

/** A mini ARC Dock: rounded glass strip with `count` icons. */
export function miniDock(count = 6, extra: Node[] = []): HTMLElement {
  const icons = Array.from({ length: count }, (_, i) =>
    h("span", { class: `md-icon md-icon-${(i % 5) + 1}`, "data-k": String(i) }),
  );
  return h("div", { class: "md" }, h("span", { class: "md-start" }, icon.logo()), ...icons, ...extra);
}

// ---- the flow: every app into one Dock (home hero) -------------------------

/** Apps on the left flow along curves into ARC, then out as a row of tiles. */
export function flowScene(): HTMLElement {
  const W = 800;
  const H = 300;
  const cx = 420;
  const cy = 150;
  const rows = 9;
  const svg = svgEl("svg", { viewBox: `0 0 ${W} ${H}`, class: "flow-svg", preserveAspectRatio: "xMidYMid slice" });
  for (let i = 0; i < rows; i++) {
    const y = 26 + (i * (H - 52)) / (rows - 1);
    const d = `M 40 ${y} C 230 ${y}, 260 ${cy + (y - cy) * 0.08}, ${cx - 56} ${cy + (y - cy) * 0.05}`;
    svg.append(svgEl("path", { d, class: "flow-rail" }));
    svg.append(svgEl("path", { d, class: "flow-dash", "data-k": String(i) }));
    svg.append(svgEl("rect", { x: 18, y: y - 9, width: 22, height: 18, rx: 4, class: "flow-app", "data-k": String(i) }));
  }
  // The track out of ARC with tiles sliding right.
  svg.append(svgEl("rect", { x: cx, y: cy - 22, width: W - cx, height: 44, class: "flow-track" }));
  const tiles = svgEl("g", { class: "flow-tiles" });
  for (let i = 0; i < 9; i++) {
    tiles.append(svgEl("rect", { x: cx + 70 + i * 52, y: cy - 13, width: 26, height: 26, rx: 6, class: "flow-tile" }));
  }
  svg.append(tiles);
  // ARC: rings, a dark disc, the mark.
  for (let r = 0; r < 3; r++) svg.append(svgEl("circle", { cx, cy, r: 66 + r * 16, class: "flow-ring", "data-k": String(r) }));
  svg.append(svgEl("circle", { cx, cy, r: 58, class: "flow-disc-edge" }));
  svg.append(svgEl("circle", { cx, cy, r: 50, class: "flow-disc" }));
  // ARC's mark (icons.ts): an arc over a floating bar.
  const mark = svgEl(
    "g",
    { class: "flow-mark", transform: `translate(${cx - 26} ${cy - 30}) scale(2.2)` },
    svgEl("path", { d: "M5 15.5a7 7 0 0 1 14 0", class: "flow-arc", pathLength: 100 }),
    svgEl("path", { d: "M7.5 19h9" }),
  );
  svg.append(mark);
  return screen("flow", svg);
}

// ---- the Windows taskbar and ARC Dock (taskbar page, guide) ---------------

/** A desktop with windows, the Windows taskbar per `level`, and ARC Dock. */
export function taskbarScene(level: ReplacementLevel): HTMLElement {
  const win = (n: number): HTMLElement =>
    h("div", { class: `ts-window ts-window-${n}` }, h("span", { class: "ts-bar" }), h("span", { class: "ts-line" }), h("span", { class: "ts-line short" }));
  const taskbar = h(
    "div",
    { class: "ts-taskbar" },
    h("span", { class: "ts-start" }),
    ...Array.from({ length: 6 }, () => h("span", { class: "ts-tb-icon" })),
    h("span", { class: "ts-clock" }),
  );
  const el = screen("taskbar", win(1), win(2), taskbar, h("div", { class: "ts-dock" }, miniDock(5)));
  el.dataset["level"] = level;
  return el;
}

// ---- ARC Dock with a «cursor» sweeping over it -----------------------------

export function dockScene(): HTMLElement {
  const dock = miniDock(7);
  dock.classList.add("is-wave");
  return screen("dock", h("div", { class: "ds-glow" }), h("div", { class: "ds-row" }, dock), h("span", { class: "ds-cursor" }));
}

// ---- widgets in the Dock ----------------------------------------------------

export function widgetsScene(): HTMLElement {
  const clock = h("div", { class: "ws-widget ws-clock" }, h("span", { class: "ws-time" }, "21:47"), h("span", { class: "ws-date" }, "чт, 10 дек"));
  const cpu = h(
    "div",
    { class: "ws-widget ws-cpu" },
    h("span", { class: "ws-label" }, "ЦП"),
    h("span", { class: "ws-bars" }, ...Array.from({ length: 12 }, (_, i) => h("span", { "data-k": String(i) }))),
  );
  const music = h(
    "div",
    { class: "ws-widget ws-music" },
    h("span", { class: "ws-cover" }),
    h("span", { class: "ws-eq" }, ...Array.from({ length: 4 }, (_, i) => h("span", { "data-k": String(i) }))),
  );
  const dock = miniDock(3, [h("span", { class: "md-sep" }), music, cpu, clock]);
  return screen("widgets", h("div", { class: "ds-row" }, dock));
}

// ---- ARC Tray: the overflow pops above the chevron --------------------------

export function trayScene(): HTMLElement {
  const grid = h(
    "div",
    { class: "tr-pop" },
    h("span", { class: "tr-title" }),
    h("span", { class: "tr-grid" }, ...Array.from({ length: 10 }, (_, i) => h("span", { class: `tr-icon md-icon-${(i % 5) + 1}`, "data-k": String(i) }))),
  );
  const chevron = h("span", { class: "md-chevron" });
  const dock = miniDock(4, [h("span", { class: "md-sep" }), h("span", { class: "md-tray" }), h("span", { class: "md-tray" }), chevron]);
  return screen("tray", grid, h("div", { class: "ds-row" }, dock));
}

// ---- themes -------------------------------------------------------------------

/** Themes in the order shown (E16); the hint says what each looks like. */
export const THEMES: ReadonlyArray<{ value: ThemePreference; label: string; hint: string }> = [
  { value: "system", label: "Как в Windows", hint: "Светлая или тёмная — как система" },
  { value: "light", label: "Светлая", hint: "Белое стекло, синие акценты" },
  { value: "dark", label: "Тёмная", hint: "Глубокий синий, как ночь" },
  { value: "beige", label: "Бежевая", hint: "Тёплый песок и бумага" },
  { value: "frost", label: "Иней", hint: "Холодный голубой лёд" },
  { value: "graphite", label: "Графит", hint: "Нейтральный серый" },
  { value: "oled", label: "Чёрная OLED", hint: "Настоящий чёрный, экономит заряд" },
  { value: "dusk", label: "Сумерки", hint: "Фиолетовый вечер" },
];

/**
 * A small picture of ARC in `palette`: ARC Studio (top bar, a title, cards)
 * above a Dock. Painted with the palette's real tokens (E16).
 */
export function themeScene(palette: Palette): HTMLElement {
  const scene = h(
    "span",
    { class: "theme-scene" },
    h(
      "span",
      { class: "theme-scene-studio" },
      h("span", { class: "tsn-top" }, h("span", { class: "tsn-logo" }), h("span", { class: "tsn-nav" }), h("span", { class: "tsn-pill" })),
      h("span", { class: "tsn-title" }),
      h("span", { class: "tsn-cards" }, h("span", { class: "tsn-card" }), h("span", { class: "tsn-card" })),
    ),
    h("span", { class: "theme-scene-dock" }, ...Array.from({ length: 5 }, (_, i) => h("span", { class: `theme-scene-icon theme-scene-icon-${i + 1}` }))),
  );
  paintPalette(scene, palette);
  return scene;
}

/** A fan of themes sliding past (appearance hero). */
export function themesScene(): HTMLElement {
  const palettes: Palette[] = ["oled", "beige", "graphite", "frost", "dusk", "light", "dark"];
  const strip = h("div", { class: "th-strip" });
  for (const p of [...palettes, ...palettes]) strip.append(h("span", { class: "th-card" }, themeScene(p)));
  return screen("themes", strip);
}

// ---- start-up log (system page) ---------------------------------------------

export function bootScene(version: string): HTMLElement {
  const lines: Array<[string, string]> = [
    ["ARC Core", `версия ${version}`],
    ["ARC Guard", "панель задач под присмотром"],
    ["ARC Dock", "на месте"],
    ["ARC Tray", "значки приложений приняты"],
    ["ARC Widgets", "данные идут"],
  ];
  return screen(
    "boot",
    h(
      "div",
      { class: "bt-log" },
      ...lines.map(([name, note], i) =>
        h("p", { class: "bt-line", "data-k": String(i) }, h("span", { class: "bt-ok" }, "●"), h("span", { class: "bt-name" }, name), h("span", { class: "bt-note" }, note)),
      ),
    ),
  );
}

// ---- carousel -------------------------------------------------------------------

export interface Slide {
  title: string;
  note: string;
  scene: () => HTMLElement;
}

/**
 * Slides that change by themselves (paused under the pointer), with dots
 * like a film strip; the active dot stretches and fills over the slide time.
 */
export function carousel(slides: readonly Slide[]): HTMLElement {
  const stage = h("div", { class: "car-stage" });
  const caption = h("div", { class: "car-caption" });
  const dots = h("div", { class: "car-dots", role: "tablist", "aria-label": "Примеры" });
  const el = h("div", { class: "car" }, stage, h("div", { class: "car-foot" }, caption, dots));
  let index = -1;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const slideMs = (): number => {
    const ms = Number.parseFloat(getComputedStyle(el).getPropertyValue("--noir-slide"));
    return Number.isFinite(ms) && ms > 0 ? ms : 5600;
  };
  const show = (next: number): void => {
    const n = (next + slides.length) % slides.length;
    const slide = slides[n];
    if (!slide) return;
    const old = stage.firstElementChild;
    const fresh = h("div", { class: "car-slide" }, slide.scene());
    stage.append(fresh);
    if (old) {
      old.classList.add("is-leaving");
      setTimeout(() => old.remove(), 600);
    }
    caption.replaceChildren(h("span", { class: "car-title" }, slide.title), h("span", { class: "car-note" }, slide.note));
    caption.classList.remove("is-in");
    void caption.offsetWidth;
    caption.classList.add("is-in");
    index = n;
    for (const [i, dot] of [...dots.children].entries()) {
      dot.setAttribute("aria-selected", String(i === n));
      dot.classList.toggle("is-on", i === n);
    }
    schedule();
  };
  const schedule = (): void => {
    clearTimeout(timer);
    if (el.matches(":hover")) return;
    timer = setTimeout(() => {
      if (el.isConnected) show(index + 1);
    }, slideMs());
  };
  slides.forEach((slide, i) => {
    const dot = h("button", { class: "car-dot", type: "button", role: "tab", "aria-label": slide.title }, h("span", { class: "car-fill" }));
    dot.addEventListener("click", () => show(i));
    dots.append(dot);
  });
  el.addEventListener("pointerenter", () => {
    clearTimeout(timer);
    el.classList.add("is-paused");
  });
  el.addEventListener("pointerleave", () => {
    el.classList.remove("is-paused");
    schedule();
  });
  show(0);
  return el;
}

// ---- small pictures beside settings -----------------------------------------

/** One or two monitors, each with its Dock (the «Мониторы» setting). */
export function displaysScene(all: boolean): HTMLElement {
  const monitor = (main: boolean): HTMLElement =>
    h(
      "div",
      { class: `dp-monitor${main ? " is-main" : ""}` },
      h("span", { class: "dp-screen" }, main || all ? h("span", { class: "dp-dock" }, ...Array.from({ length: 4 }, () => h("span", { class: "dp-icon" }))) : null),
      h("span", { class: "dp-stand" }),
    );
  const el = screen("displays", h("div", { class: "dp-row" }, monitor(true), monitor(false)));
  el.dataset["all"] = String(all);
  return el;
}

/** A maximised window that ends above the Dock, or runs under it. */
export function reserveScene(reserve: boolean): HTMLElement {
  const el = screen(
    "reserve",
    h("div", { class: "rs-window" }, h("span", { class: "ts-bar" }), h("span", { class: "ts-line" }), h("span", { class: "ts-line short" })),
    h("div", { class: "ts-dock" }, miniDock(4)),
  );
  el.dataset["reserve"] = String(reserve);
  return el;
}
