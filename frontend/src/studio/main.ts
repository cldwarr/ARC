/**
 * ARC Studio — settings and diagnostics, one section per page: the Windows
 * taskbar (ARC Guard), ARC Dock, ARC Widgets, appearance and system.
 *
 * Look: ARC Noir (E19). A slim top bar with the sections, then each page
 * opens with a large display title and an animated picture of what it sets;
 * settings carry small live previews. Monochrome, film grain, pill buttons;
 * colours follow the ARC theme. The first run opens «Знакомство» (guide.ts).
 * The window has no system frame: the top bar drags it.
 */
import "@fontsource-variable/inter";
import "../styles/base.css";
import "../widgets/compact.css";
import "./studio.css";

import type { AppInfo } from "@contracts/AppInfo";
import type { ArcConfig } from "@contracts/ArcConfig";
import type { DockDisplays } from "@contracts/DockDisplays";
import type { DockMagnify } from "@contracts/DockMagnify";
import type { GuardStatus } from "@contracts/GuardStatus";
import type { MagnifySize } from "@contracts/MagnifySize";
import type { MagnifyWidth } from "@contracts/MagnifyWidth";
import type { ReplacementLevel } from "@contracts/ReplacementLevel";
import type { ThemePreference } from "@contracts/ThemePreference";
import type { TrayConfig } from "@contracts/TrayConfig";
import type { WidgetManifest } from "@contracts/WidgetManifest";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { h } from "../components/dom";
import { animate } from "../components/motion";
import { ArcIpcError, arc, forwardErrorsToLog } from "../services/ipc";
import { applyReducedMotion, applyTheme } from "../services/theme";
import { createStore } from "../store/store";
import { HIDDEN_CONSENT, LEVELS, guardSummary, levelLabel, recoveryHints } from "./guard";
import { type GuideAnswers, openGuide } from "./guide";
import { icon, type IconName } from "./icons";
import { magnifyPreview } from "./magnify-preview";
import { PAGES, pageOf, searchSettings, stepPage, type PageId, type SearchEntry } from "./nav";
import {
  THEMES,
  bootScene,
  carousel,
  displaysScene,
  dockScene,
  flowScene,
  reserveScene,
  taskbarScene,
  themeScene,
  themesScene,
  trayScene,
  widgetsScene,
} from "./scenes";
import { type TrayView, sameTrayView, trayRows, trayView } from "./tray-card";
import { type WidgetActions, widgetsPage } from "./widgets-page";

const OS_NAMES: Record<AppInfo["os"]["family"], string> = {
  windows11: "Windows 11",
  windows10: "Windows 10",
  unknown: "Неизвестная версия Windows",
};

const ON_OFF = [
  { value: true, label: "Включено" },
  { value: false, label: "Выключено" },
] as const;

const PAGE_ICONS: Record<PageId, IconName> = {
  home: "home",
  taskbar: "taskbar",
  dock: "dock",
  widgets: "widgets",
  appearance: "appearance",
  system: "system",
};

const STORAGE_PAGE = "arc.studio.page";

// ---- building blocks ---------------------------------------------------------------

/** A row of radio chips: a segmented pill control. */
function chips<T>(
  labelledBy: string,
  options: ReadonlyArray<{ value: T; label: string }>,
  selected: T | null,
  onPick: (value: T) => void,
  disabled = false,
): HTMLElement {
  const group = h("div", { class: "chips", role: "radiogroup", "aria-labelledby": labelledBy });
  for (const { value, label } of options) {
    const chip = h(
      "button",
      {
        class: "chip",
        type: "button",
        role: "radio",
        "aria-checked": String(selected === value),
        disabled,
      },
      label,
    );
    chip.addEventListener("click", () => {
      if (selected !== value) onPick(value);
    });
    group.append(chip);
  }
  return group;
}

/** A setting; with `preview`, a small live picture sits beside it. */
function setting(id: string, title: string, control: HTMLElement, note?: string, preview?: HTMLElement): HTMLElement {
  const text = h(
    "div",
    { class: "setting-text" },
    h("h3", { class: "setting-title", id }, title),
    control,
    note ? h("p", { class: "card-note" }, note) : null,
  );
  return h("div", { class: `setting${preview ? " has-preview" : ""}` }, text, preview ? h("div", { class: "setting-preview" }, preview) : null);
}

function card(title: string, titleId: string | undefined, ...children: Array<Node | null>): HTMLElement {
  return h("section", { class: "card" }, h("h2", { class: "card-title", id: titleId }, title), ...children);
}

function button(label: string, kind: "primary" | "secondary", onClick: () => void, id?: string): HTMLButtonElement {
  const el = h("button", { class: `button button-${kind}`, type: "button", id }, label);
  el.addEventListener("click", onClick);
  return el;
}

/** A section heading between groups of cards. */
function sectionHead(eyebrow: string, title: string): HTMLElement {
  return h("header", { class: "section-head" }, h("p", { class: "eyebrow" }, eyebrow), h("h2", { class: "section-title" }, title));
}

function messageOf(e: unknown, fallback: string): string {
  return e instanceof ArcIpcError ? e.message : fallback;
}

// ---- pages -------------------------------------------------------------------------

interface DockActions {
  toggle: (enabled: boolean) => void;
  displays: (displays: DockDisplays) => void;
  reserve: (enabled: boolean) => void;
  magnify: (magnify: DockMagnify) => void;
  tray: (tray: TrayConfig) => void;
}

const MAGNIFY_SIZES: ReadonlyArray<{ value: MagnifySize; label: string }> = [
  { value: "small", label: "Небольшое" },
  { value: "medium", label: "Среднее" },
  { value: "large", label: "Большое" },
];

const MAGNIFY_WIDTHS: ReadonlyArray<{ value: MagnifyWidth; label: string }> = [
  { value: "narrow", label: "Узкая" },
  { value: "normal", label: "Обычная" },
  { value: "wide", label: "Широкая" },
];

/** E15 settings, with a small Dock to try them on. */
function magnifyCard(config: ArcConfig, act: DockActions): HTMLElement {
  const m = config.dock.magnify;
  const off = !config.dock.enabled;
  const set = (change: Partial<DockMagnify>): void => act.magnify({ ...m, ...change });
  return card(
    "Увеличение значков",
    "dock-magnify",
    h("div", { class: "mag-wrap" }, magnifyPreview(m), h("p", { class: "preview-hint" }, "Наведите курсор — так это будет в Dock")),
    setting(
      "dock-magnify-on",
      "Увеличение при наведении",
      chips("dock-magnify-on", ON_OFF, m.enabled, (enabled) => set({ enabled }), off),
      "Значок под курсором растёт, соседние — меньше, дугой, как в macOS.",
    ),
    setting(
      "dock-magnify-size",
      "Размер",
      chips("dock-magnify-size", MAGNIFY_SIZES, m.size, (size) => set({ size }), off || !m.enabled),
    ),
    setting(
      "dock-magnify-width",
      "Ширина дуги",
      chips("dock-magnify-width", MAGNIFY_WIDTHS, m.width, (width) => set({ width }), off || !m.enabled),
      "Сколько соседних значков растёт вместе с тем, что под курсором.",
    ),
    setting(
      "dock-magnify-water",
      "Волна фона",
      chips("dock-magnify-water", ON_OFF, m.water, (water) => set({ water }), off || !m.enabled),
      "Фон Dock поднимается под увеличенными значками, как вода.",
    ),
  );
}

/** E18: ARC Tray, variant B (ADR-0017). */
function trayCard(config: ArcConfig, tray: TrayView | null, safeMode: boolean, act: DockActions): HTMLElement {
  return card(
    "Значки приложений (трей)",
    "dock-tray",
    setting(
      "dock-tray-host",
      "Свой трей ARC",
      chips("dock-tray-host", ON_OFF, config.tray.host, (host) => act.tray({ ...config.tray, host })),
      "ARC принимает значки приложений и показывает их в Dock, остальные — по стрелке. Трей Windows тоже получает всё, поэтому при выключении или закрытии ARC ничего не пропадает.",
      config.tray.host ? trayScene() : taskbarScene("coexist"),
    ),
    trayRows(config.tray, tray, safeMode, act.tray),
  );
}

function dockPage(
  config: ArcConfig,
  names: readonly string[] | null,
  tray: TrayView | null,
  safeMode: boolean,
  act: DockActions,
): HTMLElement[] {
  // Names Windows shows for the apps, once ARC Core has resolved them.
  const pinned = names ?? config.dock.pinned.map((pin) => pin.name ?? pin.id);
  const off = !config.dock.enabled;
  return [
    card(
      "ARC Dock",
      "dock-title",
      chips(
        "dock-title",
        [
          { value: true, label: "Включён" },
          { value: false, label: "Выключен" },
        ],
        config.dock.enabled,
        act.toggle,
      ),
      setting(
        "dock-displays",
        "Мониторы",
        chips(
          "dock-displays",
          [
            { value: "primary" as const, label: "Только основной" },
            { value: "all" as const, label: "Все мониторы" },
          ],
          config.dock.displays,
          act.displays,
          off,
        ),
        "На каждом мониторе — те же приложения, как параметр Windows «Показывать приложения на всех панелях задач».",
        displaysScene(config.dock.displays === "all"),
      ),
      setting(
        "dock-reserve",
        "Резервировать место на экране",
        chips("dock-reserve", ON_OFF, config.dock.reserveSpace, act.reserve, off),
        "Развёрнутые окна заканчиваются над ARC Dock, а не под ним. ARC Dock при этом не плавает над окнами.",
        reserveScene(config.dock.reserveSpace),
      ),
    ),
    magnifyCard(config, act),
    trayCard(config, tray, safeMode, act),
    card(
      "Закреплённые приложения",
      "dock-pins",
      pinned.length > 0
        ? h("ul", { class: "pin-list" }, ...pinned.map((name) => h("li", { class: "pin" }, name)))
        : h("p", { class: "card-note" }, "Ничего не закреплено."),
      h(
        "p",
        { class: "card-note" },
        "Закрепляйте и открепляйте приложения через контекстное меню ARC Dock, меняйте порядок перетаскиванием.",
      ),
    ),
  ];
}

interface TaskbarActions {
  pick: (level: ReplacementLevel) => void;
  confirmHidden: () => void;
  cancelHidden: () => void;
  safeMode: (enabled: boolean) => void;
  restore: () => void;
}

function canRestore(status: GuardStatus): boolean {
  return status.applied !== "coexist" || status.configured !== "coexist";
}

/** The three levels as picture cards: what the desktop looks like in each. */
function levelCards(selected: ReplacementLevel, applied: ReplacementLevel, onPick: (level: ReplacementLevel) => void): HTMLElement {
  const group = h("div", { class: "opt-grid is-three", role: "radiogroup", "aria-labelledby": "taskbar-title" });
  for (const level of LEVELS) {
    const el = h(
      "button",
      { class: "opt", type: "button", role: "radio", "aria-checked": String(level.value === selected) },
      h("span", { class: "opt-scene" }, taskbarScene(level.value)),
      h(
        "span",
        { class: "opt-text" },
        h("span", { class: "opt-label" }, level.label, level.value === applied ? h("span", { class: "opt-tag" }, "сейчас") : null),
        h("span", { class: "opt-note" }, level.description),
      ),
      h("span", { class: "opt-check", "aria-hidden": "true" }),
    );
    el.addEventListener("click", () => {
      if (level.value !== selected) onPick(level.value);
    });
    group.append(el);
  }
  return group;
}

function taskbarPage(status: GuardStatus, consentPending: boolean, act: TaskbarActions): HTMLElement[] {
  const summary = guardSummary(status);
  const selected = consentPending ? "hidden" : status.configured;

  const consent = consentPending
    ? h(
        "div",
        { class: "consent", role: "group", "aria-labelledby": "consent-title" },
        h("h3", { class: "setting-title", id: "consent-title" }, "Скрыть панель задач Windows?"),
        ...HIDDEN_CONSENT.map((line) => h("p", { class: "consent-text" }, line)),
        h(
          "div",
          { class: "actions" },
          button("Скрыть панель задач", "primary", act.confirmHidden),
          button("Отмена", "secondary", act.cancelHidden),
        ),
      )
    : null;

  return [
    card(
      "Режим панели задач Windows",
      "taskbar-title",
      levelCards(selected, status.applied, act.pick),
      consent,
      h("p", { class: "status-line" }, h("span", { class: "status-dot", "data-ok": String(!status.error) }), summary.state),
      ...summary.notes.map((note) => h("p", { class: "notice" }, note)),
      status.error ? h("p", { class: "notice notice-warn", role: "alert" }, status.error) : null,
    ),
    h(
      "div",
      { class: "card-grid" },
      card(
        "Безопасный режим",
        "safe-mode",
        chips("safe-mode", ON_OFF, status.safeMode, act.safeMode),
        h("p", { class: "card-note" }, "Пока он включён, ARC не меняет панель задач Windows. Выключается при перезапуске ARC."),
      ),
      card(
        "Если что-то пошло не так",
        "taskbar-restore",
        h("ul", { class: "hint-list" }, ...recoveryHints(status).map((hint) => h("li", {}, hint))),
        canRestore(status)
          ? h("div", { class: "actions" }, button("Вернуть панель задач Windows", "secondary", act.restore))
          : null,
      ),
    ),
  ];
}

function appearancePage(config: ArcConfig, onPick: (theme: ThemePreference) => void): HTMLElement[] {
  const group = h("div", { class: "opt-grid is-themes", role: "radiogroup", "aria-labelledby": "theme-title" });
  for (const { value, label, hint } of THEMES) {
    // "Как в Windows" shows both halves: light, and dark.
    const scenes = value === "system" ? [themeScene("light"), themeScene("dark")] : [themeScene(value)];
    const tile = h(
      "button",
      { class: "opt", type: "button", role: "radio", "aria-checked": String(config.appearance.theme === value), title: hint },
      h("span", { class: "opt-scene" }, h("span", { class: `theme-preview${value === "system" ? " is-split" : ""}` }, ...scenes)),
      h("span", { class: "opt-text" }, h("span", { class: "opt-label" }, label), h("span", { class: "opt-note" }, hint)),
      h("span", { class: "opt-check", "aria-hidden": "true" }),
    );
    tile.addEventListener("click", () => {
      if (config.appearance.theme !== value) onPick(value);
    });
    group.append(tile);
  }
  return [
    card(
      "Тема",
      "theme-title",
      group,
      h("p", { class: "card-note" }, "Тема меняется сразу во всех окнах ARC: в Dock, меню, панелях виджетов и здесь."),
    ),
  ];
}

function systemPage(
  info: AppInfo,
  autostart: boolean | null,
  onAutostart: (enabled: boolean) => void,
  onGuide: () => void,
): HTMLElement[] {
  const os = info.os;
  return [
    h(
      "div",
      { class: "card-grid" },
      card(
        "Автозапуск",
        "autostart-title",
        chips("autostart-title", ON_OFF, autostart, onAutostart, autostart === null),
        h(
          "p",
          { class: "card-note" },
          "Запускать ARC при входе в Windows. Используется стандартный список автозагрузки текущего пользователя — его видно в Диспетчере задач.",
        ),
      ),
      card(
        "Знакомство",
        "guide-title",
        h("p", { class: "card-note" }, "Пять вопросов с примерами: панель задач, тема, Dock, виджеты и трей."),
        h("div", { class: "actions" }, button("Пройти заново", "secondary", onGuide)),
      ),
    ),
    card(
      "Версия",
      "system-title",
      h(
        "dl",
        { class: "facts" },
        h("dt", {}, "ARC"),
        h("dd", {}, `версия ${info.version}`),
        h("dt", {}, "Windows"),
        h("dd", {}, `${OS_NAMES[os.family]} · сборка ${os.build}`),
        h("dt", {}, "Поддержка"),
        h(
          "dd",
          { class: os.supported ? "status-ok" : "status-warn" },
          os.supported ? "Поддерживается" : "Ниже минимальной версии (Win11 22H2 / Win10 22H2)",
        ),
      ),
    ),
    card(
      "Файлы",
      "files-title",
      h(
        "dl",
        { class: "facts" },
        h("dt", {}, "Настройки"),
        h("dd", {}, info.paths.configFile),
        h("dt", {}, "Логи"),
        h("dd", {}, info.paths.logDir),
      ),
      h("p", { class: "card-note" }, "Папку логов можно открыть из меню значка ARC в трее."),
    ),
  ];
}

interface HomeFacts {
  config: ArcConfig;
  guard: GuardStatus;
  catalog: readonly WidgetManifest[] | null;
  info: AppInfo;
  go: (page: PageId, anchor?: string) => void;
  guide: () => void;
}

/** «Что нового»: recent ARC changes, each with its picture and a way there. */
const NEWS: ReadonlyArray<{ date: string; title: string; note: string; page: PageId; anchor?: string; scene: () => HTMLElement }> = [
  { date: "10 дек", title: "Свой трей", note: "Значки приложений прямо в Dock, остальные — по стрелке.", page: "dock", anchor: "dock-tray", scene: trayScene },
  { date: "09 дек", title: "Восемь тем", note: "Бежевая, Иней, Графит, OLED, Сумерки — для всего ARC сразу.", page: "appearance", scene: themesScene },
  { date: "09 дек", title: "Дуга и волна", note: "Значки растут под курсором, фон Dock поднимается волной.", page: "dock", anchor: "dock-magnify", scene: dockScene },
  { date: "08 дек", title: "Виджеты в Dock", note: "Музыка, загрузка системы, часы — перетащите на Dock.", page: "widgets", scene: widgetsScene },
];

function homePage({ config, guard, catalog, info, go, guide }: HomeFacts): HTMLElement[] {
  const widgetNames = config.widgets.map((w) => catalog?.find((m) => m.id === w.widget)?.name ?? w.widget).join(", ");
  const tile = (page: PageId, value: string, note: string, warn = false): HTMLElement => {
    const el = h(
      "button",
      { class: `tile${warn ? " is-warn" : ""}`, type: "button" },
      h("span", { class: "tile-head" }, h("span", { class: "tile-icon" }, icon[PAGE_ICONS[page]]()), h("span", { class: "tile-label" }, pageOf(page).label)),
      h("span", { class: "tile-value" }, value),
      h("span", { class: "tile-note" }, note),
      h("span", { class: "tile-go" }, icon.arrowRight()),
    );
    el.addEventListener("click", () => go(page));
    return el;
  };
  const guardWarn = guard.safeMode || guard.recovered || Boolean(guard.error) || guard.applied !== guard.configured;
  const news = NEWS.map((item) => {
    const el = h(
      "button",
      { class: "news", type: "button" },
      h("span", { class: "news-scene" }, item.scene()),
      h("span", { class: "news-date" }, item.date),
      h("span", { class: "news-title" }, item.title),
      h("span", { class: "news-note" }, item.note),
      h("span", { class: "news-more" }, "Открыть", icon.arrowRight()),
    );
    el.addEventListener("click", () => go(item.page, item.anchor));
    return el;
  });
  return [
    sectionHead("Сейчас", "Как работает ARC"),
    h(
      "div",
      { class: "tiles stagger" },
      tile("taskbar", levelLabel(guard.applied), guard.error ?? guardSummary(guard).notes[0] ?? "ARC Guard следит за панелью", guardWarn),
      tile("dock", config.dock.enabled ? "Включён" : "Выключен", config.dock.displays === "all" ? "На всех мониторах" : "На основном мониторе"),
      tile("widgets", `${config.widgets.length} в Dock`, widgetNames || "Ни одного виджета"),
      tile("appearance", THEMES.find((t) => t.value === config.appearance.theme)?.label ?? "", "Тема всех окон ARC"),
      tile("system", `ARC ${info.version}`, `${OS_NAMES[info.os.family]} · сборка ${info.os.build}`, !info.os.supported),
    ),
    sectionHead("Что нового", "Последние изменения"),
    h("div", { class: "news-row stagger" }, ...news),
    h(
      "section",
      { class: "cta" },
      h("div", { class: "cta-scene" }, flowScene()),
      h(
        "div",
        { class: "cta-text" },
        h("p", { class: "eyebrow" }, "Знакомство"),
        h("h2", { class: "cta-title" }, "Настроить ARC за минуту"),
        h("p", { class: "cta-note" }, "Пять вопросов с живыми примерами — и ARC подстроится под вас."),
        h("div", { class: "actions" }, button("Начать знакомство", "primary", guide), button("Все настройки Dock", "secondary", () => go("dock"))),
      ),
    ),
  ];
}

// ---- the shell (E19: ARC Noir) -------------------------------------------------------

interface Shell {
  frame: HTMLElement;
  navItems: Map<PageId, HTMLButtonElement>;
  nav: HTMLElement;
  tab: HTMLElement;
  search: HTMLInputElement;
  results: HTMLElement;
  guardPill: HTMLButtonElement;
  guide: HTMLButtonElement;
  eyebrow: HTMLElement;
  title: HTMLElement;
  lead: HTMLElement;
  stage: HTMLElement;
  error: HTMLElement;
  page: HTMLElement;
  foot: HTMLElement;
  scroller: HTMLElement;
  maximize: HTMLButtonElement;
}

function windowButton(name: IconName, label: string, extra = ""): HTMLButtonElement {
  return h("button", { class: `window-button${extra}`, type: "button", "aria-label": label, title: label }, icon[name]());
}

function buildShell(root: HTMLElement): Shell {
  const navItems = new Map<PageId, HTMLButtonElement>();
  const tab = h("span", { class: "nav-tab", "aria-hidden": "true" });
  const nav = h("nav", { class: "top-nav", "aria-label": "Разделы ARC Studio" }, tab);
  for (const page of PAGES) {
    const item = h(
      "button",
      { class: "nav-item", type: "button", "data-page": page.id },
      h("span", { class: "nav-label" }, page.label),
      h("span", { class: "nav-badge", hidden: true }),
    );
    navItems.set(page.id, item);
    nav.append(item);
  }

  const brand = h(
    "div",
    { class: "brand", "data-tauri-drag-region": true },
    h("span", { class: "brand-mark", "aria-hidden": "true" }, icon.logo()),
    h("span", { class: "brand-name", "data-tauri-drag-region": true }, "ARC"),
    h("span", { class: "brand-sub", "data-tauri-drag-region": true }, "Studio"),
  );

  const search = h("input", {
    class: "search-input",
    type: "search",
    placeholder: "Поиск",
    "aria-label": "Поиск настроек",
    "aria-controls": "search-results",
    autocomplete: "off",
    spellcheck: "false",
  });
  const searchBox = h(
    "label",
    { class: "top-search", title: "Поиск настроек (Ctrl+K)" },
    h("span", { class: "search-icon" }, icon.search()),
    search,
    h("kbd", { class: "search-kbd" }, "Ctrl K"),
  );
  const results = h("div", { class: "search-results", id: "search-results", role: "listbox", hidden: true });
  const guardPill = h("button", { class: "guard-pill", type: "button" });
  const guide = h("button", { class: "button button-primary button-small top-guide", type: "button" }, "Знакомство");

  const maximize = windowButton("maximize", "Развернуть");
  const minimize = windowButton("minimize", "Свернуть");
  const closeButton = windowButton("close", "Закрыть", " is-close");
  const top = h(
    "header",
    { class: "top", "data-tauri-drag-region": true },
    brand,
    nav,
    h("div", { class: "top-tools" }, h("div", { class: "search-wrap" }, searchBox, results), guardPill, guide),
    h("div", { class: "window-controls" }, minimize, maximize, closeButton),
  );

  const eyebrow = h("p", { class: "eyebrow hero-eyebrow" });
  const title = h("h1", { class: "main-title" });
  const lead = h("p", { class: "main-lead" });
  const stage = h("div", { class: "hero-stage" });
  const hero = h("section", { class: "hero" }, eyebrow, title, lead, stage);
  const error = h("div", { class: "error-banner", role: "alert", hidden: true });
  const page = h("div", { class: "page" });
  const foot = h("footer", { class: "foot" });
  const scroller = h(
    "main",
    { class: "main-scroll" },
    h("div", { class: "backdrop", "aria-hidden": "true" }),
    h("div", { class: "column" }, hero, error, page),
    foot,
  );
  const frame = h("div", { class: "frame" }, top, scroller, h("div", { class: "grain", "aria-hidden": "true" }));
  root.replaceChildren(frame);

  const win = getCurrentWindow();
  minimize.addEventListener("click", () => void win.minimize());
  maximize.addEventListener("click", () => void win.toggleMaximize());
  closeButton.addEventListener("click", () => void win.close());

  return { frame, navItems, nav, tab, search, results, guardPill, guide, eyebrow, title, lead, stage, error, page, foot, scroller, maximize };
}

/** Slides the pill behind the selected section. */
function placeTab(shell: Shell, page: PageId, instant: boolean): void {
  const item = shell.navItems.get(page);
  if (!item) return;
  if (instant) shell.tab.classList.add("is-instant");
  shell.tab.style.setProperty("--tab-x", `${item.offsetLeft}px`);
  shell.tab.style.setProperty("--tab-w", `${item.offsetWidth}px`);
  if (instant) {
    void shell.tab.offsetWidth;
    shell.tab.classList.remove("is-instant");
  }
}

/** The picture at the top of each page; `key` changes when it should be rebuilt. */
function heroScene(id: PageId, status: GuardStatus, info: AppInfo): { key: string; build: () => HTMLElement } {
  switch (id) {
    case "home":
      return {
        key: "home",
        build: () =>
          carousel([
            { title: "Все приложения — в одном Dock", note: "Запущенные и закреплённые программы, превью окон, значки трея.", scene: flowScene },
            { title: "Dock, который отвечает на курсор", note: "Значки растут дугой, фон поднимается волной.", scene: dockScene },
            { title: "Виджеты прямо в Dock", note: "Музыка, загрузка системы, часы — и большие панели по щелчку.", scene: widgetsScene },
            { title: "Свой трей", note: "Значки приложений в Dock, остальные — в панели по стрелке.", scene: trayScene },
            { title: "Восемь тем", note: "Весь ARC меняется сразу: Dock, панели и это окно.", scene: themesScene },
          ]),
      };
    case "taskbar":
      return { key: `taskbar:${status.applied}`, build: () => taskbarScene(status.applied) };
    case "dock":
      return { key: "dock", build: dockScene };
    case "widgets":
      return { key: "widgets", build: widgetsScene };
    case "appearance":
      return { key: "appearance", build: themesScene };
    case "system":
      return { key: "system", build: () => bootScene(info.version) };
  }
}

/** Display titles: the home page names the product, the others their section. */
const HERO_TITLES: Record<PageId, string> = {
  home: "ARC Studio",
  taskbar: "Панель задач",
  dock: "ARC Dock",
  widgets: "Виджеты",
  appearance: "Оформление",
  system: "Система",
};

/** A title whose words rise in one after another (CSS «hero-word»). */
function fillTitle(el: HTMLElement, text: string): void {
  el.replaceChildren();
  text.split(" ").forEach((word, i) => {
    const w = h("span", { class: "w" }, h("span", { class: "w-in" }, word));
    w.style.setProperty("--k", String(i));
    el.append(w, " ");
  });
}

// ---- app ---------------------------------------------------------------------------

async function main(): Promise<void> {
  forwardErrorsToLog();
  const root = document.getElementById("app");
  if (!root) return;

  const [info, initialConfig, initialGuard] = await Promise.all([
    arc.getAppInfo(),
    arc.getConfig(),
    arc.getGuardStatus(),
  ]);
  const config = createStore(initialConfig);
  const guard = createStore(initialGuard);
  const consentPending = createStore(false);
  const autostart = createStore<boolean | null>(null);
  const catalog = createStore<readonly WidgetManifest[] | null>([]);
  const error = createStore<string | null>(null);
  const pinnedNames = createStore<readonly string[] | null>(null);
  const trayIcons = createStore<TrayView | null>(null);
  const page = createStore<PageId>(pageOf(localStorage.getItem(STORAGE_PAGE)).id);
  const query = createStore("");
  let stopFollowingTheme = applyTheme(initialConfig.appearance.theme);
  applyReducedMotion(initialConfig.appearance.reduceMotion);

  const shell = buildShell(root);

  /** Runs a command; on failure shows `fallback` (or the backend message). */
  const attempt = async <T>(run: () => Promise<T>, done: (value: T) => void, fallback: string) => {
    try {
      done(await run());
      error.set(null);
    } catch (e) {
      error.set(messageOf(e, fallback));
    }
  };

  const dockActions: DockActions = {
    toggle: (enabled) => void attempt(() => arc.setDockEnabled(enabled), config.set, "Не удалось переключить ARC Dock"),
    displays: (displays) =>
      void attempt(() => arc.setDockDisplays(displays), config.set, "Не удалось изменить мониторы"),
    reserve: (enabled) =>
      void attempt(() => arc.setDockReserveSpace(enabled), config.set, "Не удалось изменить резервирование места"),
    magnify: (magnify) =>
      void attempt(() => arc.setDockMagnify(magnify), config.set, "Не удалось изменить увеличение значков"),
    tray: (next) => void attempt(() => arc.setTrayConfig(next), config.set, "Не удалось изменить трей"),
  };

  const setLevel = (level: ReplacementLevel, consent: boolean): void => {
    consentPending.set(false);
    void attempt(() => arc.setReplacementLevel(level, consent), guard.set, "Не удалось изменить режим панели задач");
  };

  const taskbarActions: TaskbarActions = {
    // Level 2 asks first; the other levels apply at once.
    pick: (level) => (level === "hidden" ? consentPending.set(true) : setLevel(level, false)),
    confirmHidden: () => setLevel("hidden", true),
    cancelHidden: () => consentPending.set(false),
    safeMode: (enabled) =>
      void attempt(() => arc.setSafeMode(enabled), guard.set, "Не удалось переключить безопасный режим"),
    restore: () => void attempt(() => arc.restoreWindowsTaskbar(), guard.set, "Не удалось вернуть панель задач"),
  };

  const widgetActions: WidgetActions = {
    add: (widget, size) =>
      void attempt(() => arc.widgetAdd(widget, null, size), config.set, "Не удалось добавить виджет"),
    remove: (instance) =>
      void attempt(() => arc.widgetRemove(instance), config.set, "Не удалось убрать виджет"),
    drag: (widget, size, phase) =>
      void arc.widgetDrag(widget, size, phase).catch((e: unknown) => void arc.log("warn", `widget_drag failed: ${String(e)}`)),
    size: (instance, size) =>
      void attempt(() => arc.setWidgetSize(instance, size), config.set, "Не удалось изменить размер виджета"),
    setting: (instance, key, value) =>
      void attempt(() => arc.setWidgetSetting(instance, key, value), config.set, "Не удалось сохранить настройку виджета"),
  };

  const setTheme = (theme: ThemePreference): void =>
    void attempt(() => arc.setTheme(theme), config.set, "Не удалось изменить тему");
  const pickAutostart = (enabled: boolean): void =>
    void attempt(() => arc.setAutostart(enabled), autostart.set, "Не удалось изменить автозапуск");

  // ---- the guide (E19) -----------------------------------------------------------

  let guideOpen = false;
  /** Applies the guide's answers one by one; the first failure stops it. */
  const applyAnswers = async (a: GuideAnswers): Promise<void> => {
    const step = async <T>(run: () => Promise<T>, done: (value: T) => void, fallback: string): Promise<void> => {
      try {
        done(await run());
      } catch (e) {
        throw new Error(messageOf(e, fallback));
      }
    };
    if (a.level !== guard.get().configured) {
      await step(() => arc.setReplacementLevel(a.level, a.level === "hidden"), guard.set, "Не удалось изменить режим панели задач");
    }
    const m = config.get().dock.magnify;
    if (a.magnify.enabled !== m.enabled || a.magnify.size !== m.size || a.magnify.water !== m.water) {
      await step(() => arc.setDockMagnify(a.magnify), config.set, "Не удалось изменить увеличение значков");
    }
    for (const w of a.widgets) {
      await step(() => arc.widgetAdd(w.id, null, w.size), config.set, "Не удалось добавить виджет");
    }
    if (a.trayHost !== config.get().tray.host) {
      await step(() => arc.setTrayConfig({ ...config.get().tray, host: a.trayHost }), config.set, "Не удалось изменить трей");
    }
    if (a.autostart !== null && a.autostart !== autostart.get()) {
      await step(() => arc.setAutostart(a.autostart as boolean), autostart.set, "Не удалось изменить автозапуск");
    }
    await step(() => arc.setOnboarded(true), config.set, "Не удалось сохранить настройки");
  };
  const showGuide = (): void => {
    if (guideOpen) return;
    guideOpen = true;
    for (const el of [shell.nav, shell.scroller, shell.guardPill, shell.guide, shell.search]) el.inert = true;
    const done = (): void => {
      guideOpen = false;
      for (const el of [shell.nav, shell.scroller, shell.guardPill, shell.guide, shell.search]) el.inert = false;
    };
    openGuide(shell.frame, {
      config: config.get,
      guard: guard.get,
      catalog: catalog.get,
      autostart: autostart.get,
      previewTheme: setTheme,
      finish: (answers) => applyAnswers(answers).then(done),
      skip: () => {
        done();
        void attempt(() => arc.setOnboarded(true), config.set, "Не удалось сохранить настройки");
      },
    });
  };
  shell.guide.addEventListener("click", showGuide);

  // ---- navigation --------------------------------------------------------------

  let pendingAnchor: string | undefined;
  const go = (next: PageId, anchor?: string): void => {
    pendingAnchor = anchor;
    if (page.get() === next) {
      revealAnchor();
      return;
    }
    page.set(next);
  };

  /** Scrolls to the searched setting and flashes it. */
  const revealAnchor = (): void => {
    const anchor = pendingAnchor;
    pendingAnchor = undefined;
    if (!anchor) return;
    const target = document.getElementById(anchor)?.closest<HTMLElement>(".card, .setting") ?? null;
    if (!target) return;
    target.scrollIntoView({ block: "center", behavior: "smooth" });
    target.classList.remove("is-found");
    void target.offsetWidth;
    target.classList.add("is-found");
  };

  for (const [id, item] of shell.navItems) {
    item.addEventListener("click", () => go(id));
  }
  shell.nav.addEventListener("keydown", (e) => {
    if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
    e.preventDefault();
    const next = stepPage(page.get(), e.key === "ArrowRight" ? 1 : -1);
    go(next);
    shell.navItems.get(next)?.focus();
  });
  // The pill follows its section when the window (and so the bar) resizes.
  new ResizeObserver(() => placeTab(shell, page.get(), true)).observe(shell.nav);
  shell.guardPill.addEventListener("click", () => go("taskbar"));

  // ---- search ------------------------------------------------------------------

  let found: SearchEntry[] = [];
  const pickResult = (entry: SearchEntry | undefined): void => {
    if (!entry) return;
    query.set("");
    shell.search.value = "";
    shell.search.blur();
    go(entry.page, entry.anchor);
  };
  const renderResults = (): void => {
    const q = query.get();
    found = searchSettings(q);
    shell.results.hidden = q.trim() === "";
    shell.results.replaceChildren(
      ...(found.length === 0
        ? [h("p", { class: "search-empty" }, "Ничего не нашлось")]
        : found.slice(0, 6).map((entry, i) => {
            const el = h(
              "button",
              { class: "search-result", type: "button", role: "option", "aria-selected": String(i === 0) },
              h("span", { class: "search-result-label" }, entry.label),
              h("span", { class: "search-result-page" }, pageOf(entry.page).label),
            );
            el.addEventListener("mousedown", (e) => e.preventDefault());
            el.addEventListener("click", () => pickResult(entry));
            return el;
          })),
    );
  };
  shell.search.addEventListener("input", () => query.set(shell.search.value));
  shell.search.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      pickResult(found[0]);
    } else if (e.key === "Escape") {
      query.set("");
      shell.search.value = "";
    }
  });
  shell.search.addEventListener("blur", () => {
    shell.results.hidden = true;
  });
  shell.search.addEventListener("focus", renderResults);
  query.subscribe(renderResults);
  document.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k" && !guideOpen) {
      e.preventDefault();
      shell.search.focus();
      shell.search.select();
    }
  });

  // ---- window ------------------------------------------------------------------

  const win = getCurrentWindow();
  const syncMaximized = async (): Promise<void> => {
    const max = await win.isMaximized().catch(() => false);
    shell.maximize.replaceChildren(max ? icon.unmaximize() : icon.maximize());
    shell.maximize.setAttribute("aria-label", max ? "Восстановить" : "Развернуть");
    shell.maximize.title = max ? "Восстановить" : "Развернуть";
    document.documentElement.dataset["maximized"] = String(max);
  };
  void win.onResized(() => void syncMaximized());
  void syncMaximized();

  // The top bar gets a hairline and a little blur once the page scrolls under it.
  shell.scroller.addEventListener("scroll", () => {
    shell.frame.classList.toggle("is-scrolled", shell.scroller.scrollTop > 8);
  });

  // ---- render ------------------------------------------------------------------

  const renderChrome = (): void => {
    const current = config.get();
    const status = guard.get();

    // Badges: a warning on Taskbar, the widget count on Widgets.
    const warn = status.safeMode || status.recovered || Boolean(status.error);
    const badge = (id: PageId, text: string | null, kind: "warn" | "count"): void => {
      const item = shell.navItems.get(id);
      const el = item?.querySelector<HTMLElement>(".nav-badge");
      if (!item || !el) return;
      el.hidden = text === null;
      el.textContent = text ?? "";
      el.dataset["kind"] = kind;
      const label = pageOf(id).label;
      item.setAttribute("aria-label", text === null ? label : kind === "warn" ? `${label}: требует внимания` : `${label}: ${text}`);
    };
    badge("taskbar", warn ? "!" : null, "warn");
    badge("widgets", current.widgets.length > 0 ? String(current.widgets.length) : null, "count");

    // ARC Guard at a glance.
    shell.guardPill.dataset["state"] = warn ? "warn" : "ok";
    shell.guardPill.replaceChildren(
      h("span", { class: "guard-dot", "aria-hidden": "true" }),
      h("span", { class: "guard-pill-text" }, status.safeMode ? "Безопасный режим" : `Панель: ${levelLabel(status.applied)}`),
    );
    shell.guardPill.title = "ARC Guard — открыть настройки панели задач";

    // The footer: the giant wordmark and the version.
    shell.foot.replaceChildren(
      h(
        "div",
        { class: "foot-line" },
        h("span", {}, `ARC ${info.version}`),
        h("span", {}, `${OS_NAMES[info.os.family]} · сборка ${info.os.build}`),
        h("span", {}, current.dock.enabled ? "ARC Dock включён" : "ARC Dock выключен"),
      ),
      h("div", { class: "wordmark", "aria-hidden": "true" }, "ARC"),
    );

    const message = error.get();
    shell.error.hidden = message === null;
    shell.error.textContent = message ?? "";
  };

  let shownPage: PageId | undefined;
  let shownHero = "";
  let consentShown = false;
  const renderPage = (): void => {
    const id = page.get();
    const current = config.get();
    const content: HTMLElement[] = (() => {
      switch (id) {
        case "home":
          return homePage({ config: current, guard: guard.get(), catalog: catalog.get(), info, go, guide: showGuide });
        case "taskbar":
          return taskbarPage(guard.get(), consentPending.get(), taskbarActions);
        case "dock":
          return dockPage(current, pinnedNames.get(), trayIcons.get(), guard.get().safeMode, dockActions);
        case "widgets":
          return widgetsPage(current, catalog.get(), widgetActions);
        case "appearance":
          return appearancePage(current, setTheme);
        case "system":
          return systemPage(info, autostart.get(), pickAutostart, showGuide);
      }
    })();

    // Keep keyboard focus on the same control across re-renders.
    const focused = document.activeElement;
    const keyOf = (el: Element): string =>
      `${el.closest("[role=radiogroup]")?.getAttribute("aria-labelledby") ?? ""}|${el.textContent ?? ""}`;
    const focusKey = focused instanceof HTMLElement && shell.page.contains(focused) ? keyOf(focused) : null;

    const changed = shownPage !== id;
    shell.page.replaceChildren(...content);
    shell.page.dataset["page"] = id;

    // The hero picture is rebuilt only when it shows something else.
    const hero = heroScene(id, guard.get(), info);
    if (hero.key !== shownHero) {
      shownHero = hero.key;
      const old = shell.stage.firstElementChild;
      const fresh = hero.build();
      fresh.classList.add("is-hero");
      if (old && !changed) {
        old.classList.add("is-leaving");
        setTimeout(() => old.remove(), 500);
        shell.stage.append(fresh);
      } else {
        shell.stage.replaceChildren(fresh);
      }
    }

    if (changed) {
      const meta = pageOf(id);
      const index = PAGES.findIndex((p) => p.id === id);
      shell.eyebrow.textContent = `${String(index + 1).padStart(2, "0")} · ${meta.label}`;
      fillTitle(shell.title, HERO_TITLES[id]);
      shell.lead.textContent = meta.lead;
      shell.frame.dataset["page"] = id;
      for (const [pid, item] of shell.navItems) {
        if (pid === id) item.setAttribute("aria-current", "page");
        else item.removeAttribute("aria-current");
      }
      placeTab(shell, id, shownPage === undefined);
      shell.scroller.scrollTop = 0;
      localStorage.setItem(STORAGE_PAGE, id);
      // The hero replays its entrance; the cards follow one after another.
      const hero = shell.title.parentElement as HTMLElement;
      hero.classList.remove("is-entering-hero");
      void hero.offsetWidth;
      hero.classList.add("is-entering-hero");
      const entering = ":scope > :not(.card-grid, .stagger), .card-grid > *, .stagger > *";
      shell.page.querySelectorAll<HTMLElement>(entering).forEach((el, i) => {
        el.style.setProperty("--i", String(i));
        el.classList.add("is-entering");
      });
      shownPage = id;
    }
    root.removeAttribute("aria-busy");

    // The consent panel opens with motion once, not on every re-render.
    const consent = shell.page.querySelector(".consent");
    if (consent && !consentShown) {
      animate(consent, [{ opacity: 0, translate: "0 -6px" }, { opacity: 1, translate: "0 0" }], "spring", "spring");
    }
    consentShown = consent !== null;
    if (focusKey) {
      const again = [...shell.page.querySelectorAll<HTMLElement>("button")].find((el) => keyOf(el) === focusKey);
      again?.focus();
    }
    if (pendingAnchor) requestAnimationFrame(revealAnchor);
  };

  const render = (): void => {
    renderChrome();
    renderPage();
  };

  shell.page.addEventListener("animationend", (e) => {
    (e.target as HTMLElement).classList.remove("is-entering", "is-found");
  });

  config.subscribe((next, previous) => {
    if (next.appearance.theme !== previous.appearance.theme) {
      stopFollowingTheme();
      stopFollowingTheme = applyTheme(next.appearance.theme);
    }
    applyReducedMotion(next.appearance.reduceMotion);
    render();
  });
  guard.subscribe(render);
  consentPending.subscribe(renderPage);
  autostart.subscribe(renderPage);
  error.subscribe(renderChrome);
  pinnedNames.subscribe(renderPage);
  trayIcons.subscribe(renderPage);
  catalog.subscribe(render);
  page.subscribe(render);
  // The tray menu, the hotkey and other windows change these too.
  await arc.onConfigChanged((next) => config.set(next));
  await arc.onGuardStatus((next) => guard.set(next));
  const showTray = (state: Parameters<typeof trayView>[0]): void => {
    const next = trayView(state);
    if (!sameTrayView(trayIcons.get(), next)) trayIcons.set(next);
  };
  await arc.onTrayState(showTray);
  arc
    .trayState()
    .then(showTray)
    .catch(() => undefined);
  // ARC Dock sends people here, e.g. a widget menu's «Все настройки в ARC Studio…».
  await arc.onStudioNavigate((next) => go(pageOf(next).id));

  render();
  // Pins only change by editing config.json (restart), so resolve them once.
  arc
    .getDockState()
    .then((state) => pinnedNames.set(state.pinned.map((item) => item.name)))
    .catch(() => pinnedNames.set(null));
  const catalogReady = arc
    .getWidgets()
    .then((snapshot) => catalog.set(snapshot.catalog))
    .catch(() => catalog.set(null));
  const autostartReady = arc
    .getAutostart()
    .then(autostart.set)
    .catch(() => autostart.set(null));
  // The first run (or an unfinished guide) opens «Знакомство» once the
  // widgets and autostart it asks about are known.
  if (!initialConfig.onboarded) {
    void Promise.all([catalogReady, autostartReady]).then(showGuide);
  }
}

main().catch((e: unknown) => {
  void arc.log("error", `ARC Studio failed to start: ${String(e)}`);
});
