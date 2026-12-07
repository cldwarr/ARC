/**
 * ARC Studio — diagnostics and settings: theme, ARC Dock, the Windows taskbar
 * (ARC Guard), monitors, autostart and ARC Widgets.
 */
import "@fontsource-variable/inter";
import "../styles/base.css";
import "./studio.css";

import type { AppInfo } from "@contracts/AppInfo";
import type { ArcConfig } from "@contracts/ArcConfig";
import type { DockDisplays } from "@contracts/DockDisplays";
import type { GuardStatus } from "@contracts/GuardStatus";
import type { ReplacementLevel } from "@contracts/ReplacementLevel";
import type { ThemePreference } from "@contracts/ThemePreference";
import type { WidgetInstanceConfig } from "@contracts/WidgetInstanceConfig";
import type { WidgetManifest } from "@contracts/WidgetManifest";
import type { WidgetSettingSpec } from "@contracts/WidgetSettingSpec";
import type { WidgetSize } from "@contracts/WidgetSize";
import { h } from "../components/dom";
import { animate } from "../components/motion";
import { ArcIpcError, arc, forwardErrorsToLog } from "../services/ipc";
import { applyReducedMotion, applyTheme } from "../services/theme";
import { createStore } from "../store/store";
import { HIDDEN_CONSENT, LEVELS, guardSummary, recoveryHints } from "./guard";

const THEMES: ReadonlyArray<{ value: ThemePreference; label: string }> = [
  { value: "system", label: "Как в Windows" },
  { value: "light", label: "Светлая" },
  { value: "dark", label: "Тёмная" },
];

const OS_NAMES: Record<AppInfo["os"]["family"], string> = {
  windows11: "Windows 11",
  windows10: "Windows 10",
  unknown: "Неизвестная версия Windows",
};

const ON_OFF = [
  { value: true, label: "Включено" },
  { value: false, label: "Выключено" },
] as const;

/** A row of radio chips (configurator-option-chip). */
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

function setting(id: string, title: string, control: HTMLElement, note?: string): HTMLElement {
  return h(
    "div",
    { class: "setting" },
    h("h3", { class: "setting-title", id }, title),
    control,
    note ? h("p", { class: "card-note" }, note) : null,
  );
}

function themeCard(config: ArcConfig, onPick: (theme: ThemePreference) => void): HTMLElement {
  return h(
    "section",
    { class: "card" },
    h("h2", { class: "card-title", id: "theme-title" }, "Оформление"),
    chips("theme-title", THEMES, config.appearance.theme, onPick),
  );
}

interface DockActions {
  toggle: (enabled: boolean) => void;
  displays: (displays: DockDisplays) => void;
  reserve: (enabled: boolean) => void;
}

function dockCard(config: ArcConfig, names: readonly string[] | null, act: DockActions): HTMLElement {
  // Names Windows shows for the apps, once ARC Core has resolved them.
  const pins = (names ?? config.dock.pinned.map((pin) => pin.name ?? pin.id)).join(", ");
  const off = !config.dock.enabled;
  return h(
    "section",
    { class: "card" },
    h("h2", { class: "card-title", id: "dock-title" }, "ARC Dock"),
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
    ),
    setting(
      "dock-reserve",
      "Резервировать место на экране",
      chips("dock-reserve", ON_OFF, config.dock.reserveSpace, act.reserve, off),
      "Развёрнутые окна заканчиваются над ARC Dock, а не под ним. ARC Dock при этом не плавает над окнами.",
    ),
    h("p", { class: "card-note" }, `Закреплено: ${pins || "ничего"}.`),
    h(
      "p",
      { class: "card-note" },
      "Закрепляйте и открепляйте приложения через контекстное меню ARC Dock, меняйте порядок перетаскиванием.",
    ),
  );
}

const SIZES: ReadonlyArray<{ value: WidgetSize; label: string }> = [
  { value: "s", label: "Компактный" },
  { value: "m", label: "Обычный" },
];

interface WidgetActions {
  enable: (widget: string, enabled: boolean) => void;
  size: (instance: string, size: WidgetSize) => void;
  setting: (instance: string, key: string, value: string) => void;
}

/** A select or text field for one widget setting; commits on change. */
function settingField(
  instance: WidgetInstanceConfig,
  spec: WidgetSettingSpec,
  act: WidgetActions,
): HTMLElement {
  const id = `widget-${instance.id}-${spec.key}`;
  const value = instance.settings?.[spec.key] ?? spec.default;
  let control: HTMLInputElement | HTMLSelectElement;
  if (spec.kind.kind === "choice") {
    const select = h("select", { class: "field", id });
    for (const option of spec.kind.options) {
      select.append(h("option", { value: option.value, selected: option.value === value }, option.label));
    }
    control = select;
  } else {
    control = h("input", {
      class: "field",
      id,
      type: "text",
      value,
      maxlength: String(spec.kind.maxLen),
      placeholder: "По названию пояса",
    });
  }
  control.addEventListener("change", () => act.setting(instance.id, spec.key, control.value));
  return h("label", { class: "field-row", for: id }, h("span", { class: "field-label" }, spec.label), control);
}

function widgetsCard(
  config: ArcConfig,
  catalog: readonly WidgetManifest[] | null,
  act: WidgetActions,
): HTMLElement {
  const rows = (catalog ?? []).map((m) => {
    const instance = config.widgets.find((w) => w.widget === m.id);
    const titleId = `widget-${m.id.replace(".", "-")}`;
    const sizes = SIZES.filter((s) => m.sizes.includes(s.value));
    return h(
      "div",
      { class: "setting widget-setting" },
      h("h3", { class: "setting-title", id: titleId }, m.name),
      h("p", { class: "card-note" }, m.description),
      chips(titleId, ON_OFF, instance !== undefined, (enabled) => act.enable(m.id, enabled)),
      instance && sizes.length > 1
        ? chips(`${titleId}-size`, sizes, instance.size ?? m.defaultSize, (size) => act.size(instance.id, size))
        : null,
      ...(instance ? m.settings.map((spec) => settingField(instance, spec, act)) : []),
    );
  });
  return h(
    "section",
    { class: "card" },
    h("h2", { class: "card-title" }, "ARC Widgets"),
    h(
      "p",
      { class: "card-note" },
      "Виджеты показываются в ARC Dock между приложениями и системными значками. «Музыка» видна, только пока что-то играет.",
    ),
    catalog === null ? h("p", { class: "card-note" }, "Не удалось загрузить список виджетов.") : null,
    ...rows,
  );
}

interface TaskbarActions {
  pick: (level: ReplacementLevel) => void;
  confirmHidden: () => void;
  cancelHidden: () => void;
  safeMode: (enabled: boolean) => void;
  restore: () => void;
}

function taskbarCard(status: GuardStatus, consentPending: boolean, act: TaskbarActions): HTMLElement {
  const summary = guardSummary(status);
  const selected = consentPending ? "hidden" : status.configured;
  const description = LEVELS.find((option) => option.value === selected)?.description;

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

  const canRestore = status.applied !== "coexist" || status.configured !== "coexist";

  return h(
    "section",
    { class: "card" },
    h("h2", { class: "card-title", id: "taskbar-title" }, "Панель задач Windows"),
    chips("taskbar-title", LEVELS, selected, act.pick),
    description ? h("p", { class: "card-note" }, description) : null,
    consent,
    h("p", { class: "status-line" }, summary.state),
    ...summary.notes.map((note) => h("p", { class: "notice" }, note)),
    status.error ? h("p", { class: "notice notice-warn", role: "alert" }, status.error) : null,
    setting(
      "safe-mode",
      "Безопасный режим",
      chips("safe-mode", ON_OFF, status.safeMode, act.safeMode),
      "Пока он включён, ARC не меняет панель задач Windows. Выключается при перезапуске ARC.",
    ),
    canRestore
      ? h("div", { class: "actions" }, button("Вернуть панель задач Windows", "secondary", act.restore))
      : null,
    h(
      "div",
      { class: "hints" },
      h("h3", { class: "setting-title" }, "Если что-то пошло не так"),
      h("ul", { class: "hint-list" }, ...recoveryHints(status).map((hint) => h("li", {}, hint))),
    ),
  );
}

function autostartCard(enabled: boolean | null, onPick: (enabled: boolean) => void): HTMLElement {
  return h(
    "section",
    { class: "card" },
    h("h2", { class: "card-title", id: "autostart-title" }, "Автозапуск"),
    chips("autostart-title", ON_OFF, enabled, onPick, enabled === null),
    h(
      "p",
      { class: "card-note" },
      "Запускать ARC при входе в Windows. Используется стандартный список автозагрузки текущего пользователя — его видно в Диспетчере задач.",
    ),
  );
}

function button(label: string, kind: "primary" | "secondary", onClick: () => void): HTMLButtonElement {
  const el = h("button", { class: `button button-${kind}`, type: "button" }, label);
  el.addEventListener("click", onClick);
  return el;
}

function systemCard(info: AppInfo): HTMLElement {
  const os = info.os;
  const osLine = `${OS_NAMES[os.family]} · сборка ${os.build}`;
  return h(
    "section",
    { class: "card" },
    h("h2", { class: "card-title" }, "Система"),
    h(
      "dl",
      { class: "facts" },
      h("dt", {}, "ARC"),
      h("dd", {}, `версия ${info.version}`),
      h("dt", {}, "Windows"),
      h("dd", {}, osLine),
      h("dt", {}, "Поддержка"),
      h(
        "dd",
        { class: os.supported ? "status-ok" : "status-warn" },
        os.supported ? "Поддерживается" : "Ниже минимальной версии (Win11 22H2 / Win10 22H2)",
      ),
    ),
  );
}

function filesCard(info: AppInfo): HTMLElement {
  return h(
    "section",
    { class: "card" },
    h("h2", { class: "card-title" }, "Файлы"),
    h(
      "dl",
      { class: "facts" },
      h("dt", {}, "Настройки"),
      h("dd", {}, info.paths.configFile),
      h("dt", {}, "Логи"),
      h("dd", {}, info.paths.logDir),
    ),
    h("p", { class: "card-note" }, "Папку логов можно открыть из меню значка ARC в трее."),
  );
}

function messageOf(e: unknown, fallback: string): string {
  return e instanceof ArcIpcError ? e.message : fallback;
}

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
  const refreshPinnedNames = (): void => {
    arc
      .getDockState()
      .then((state) => pinnedNames.set(state.pinned.map((item) => item.name)))
      .catch(() => pinnedNames.set(null));
  };
  let stopFollowingTheme = applyTheme(initialConfig.appearance.theme);
  applyReducedMotion(initialConfig.appearance.reduceMotion);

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
    toggle: (enabled) =>
      void attempt(() => arc.setDockEnabled(enabled), config.set, "Не удалось переключить ARC Dock"),
    displays: (displays) =>
      void attempt(() => arc.setDockDisplays(displays), config.set, "Не удалось изменить мониторы"),
    reserve: (enabled) =>
      void attempt(
        () => arc.setDockReserveSpace(enabled),
        config.set,
        "Не удалось изменить резервирование места",
      ),
  };

  const setLevel = (level: ReplacementLevel, consent: boolean): void => {
    consentPending.set(false);
    void attempt(
      () => arc.setReplacementLevel(level, consent),
      guard.set,
      "Не удалось изменить режим панели задач",
    );
  };

  const taskbarActions: TaskbarActions = {
    // Level 2 asks first; the other levels apply at once.
    pick: (level) => (level === "hidden" ? consentPending.set(true) : setLevel(level, false)),
    confirmHidden: () => setLevel("hidden", true),
    cancelHidden: () => consentPending.set(false),
    safeMode: (enabled) =>
      void attempt(() => arc.setSafeMode(enabled), guard.set, "Не удалось переключить безопасный режим"),
    restore: () =>
      void attempt(() => arc.restoreWindowsTaskbar(), guard.set, "Не удалось вернуть панель задач"),
  };

  const widgetActions: WidgetActions = {
    enable: (widget, enabled) =>
      void attempt(() => arc.setWidgetEnabled(widget, enabled), config.set, "Не удалось изменить виджеты"),
    size: (instance, size) =>
      void attempt(() => arc.setWidgetSize(instance, size), config.set, "Не удалось изменить размер виджета"),
    setting: (instance, key, value) =>
      void attempt(
        () => arc.setWidgetSetting(instance, key, value),
        config.set,
        "Не удалось сохранить настройку виджета",
      ),
  };

  const pickAutostart = (enabled: boolean): void =>
    void attempt(() => arc.setAutostart(enabled), autostart.set, "Не удалось изменить автозапуск");

  let consentShown = false;
  const render = (): void => {
    const current = config.get();
    const message = error.get();
    const children: Node[] = [
      h(
        "header",
        { class: "studio-header" },
        h("h1", { class: "studio-title" }, "ARC Studio"),
        h("p", { class: "studio-lead" }, "Настройки ARC: панель задач, ARC Dock, виджеты, оформление."),
      ),
      message ? h("div", { class: "error-banner", role: "alert" }, message) : null,
      taskbarCard(guard.get(), consentPending.get(), taskbarActions),
      dockCard(current, pinnedNames.get(), dockActions),
      widgetsCard(current, catalog.get(), widgetActions),
      themeCard(current, (theme) =>
        void attempt(() => arc.setTheme(theme), config.set, "Не удалось изменить тему"),
      ),
      autostartCard(autostart.get(), pickAutostart),
      systemCard(info),
      filesCard(info),
    ].filter((node): node is HTMLElement => node !== null);
    // Keep keyboard focus on the same control across re-renders.
    const focused = document.activeElement;
    const focusKey =
      focused instanceof HTMLElement && root.contains(focused)
        ? `${focused.closest("[role=radiogroup]")?.getAttribute("aria-labelledby") ?? ""}|${focused.textContent ?? ""}`
        : null;
    root.replaceChildren(...children);
    root.removeAttribute("aria-busy");
    // The consent panel opens with motion once, not on every re-render.
    const consent = root.querySelector(".consent");
    if (consent && !consentShown) {
      animate(
        consent,
        [
          { opacity: 0, translate: "0 -6px" },
          { opacity: 1, translate: "0 0" },
        ],
        "base",
        "emphasized",
      );
    }
    consentShown = consent !== null;
    if (focusKey) {
      const again = [...root.querySelectorAll<HTMLElement>("button")].find(
        (el) =>
          `${el.closest("[role=radiogroup]")?.getAttribute("aria-labelledby") ?? ""}|${el.textContent ?? ""}` ===
          focusKey,
      );
      again?.focus();
    }
  };

  config.subscribe((next, previous) => {
    if (next.appearance.theme !== previous.appearance.theme) {
      stopFollowingTheme();
      stopFollowingTheme = applyTheme(next.appearance.theme);
    }
    applyReducedMotion(next.appearance.reduceMotion);
    render();
  });
  guard.subscribe(render);
  consentPending.subscribe(render);
  autostart.subscribe(render);
  error.subscribe(render);
  pinnedNames.subscribe(render);
  catalog.subscribe(render);
  // The tray menu, the hotkey and other windows change these too.
  await arc.onConfigChanged((next) => config.set(next));
  await arc.onGuardStatus((next) => guard.set(next));

  render();
  // Pins only change by editing config.json (restart), so resolve them once.
  refreshPinnedNames();
  arc
    .getWidgets()
    .then((snapshot) => catalog.set(snapshot.catalog))
    .catch(() => catalog.set(null));
  arc
    .getAutostart()
    .then(autostart.set)
    .catch(() => autostart.set(null));
}

main().catch((e: unknown) => {
  void arc.log("error", `ARC Studio failed to start: ${String(e)}`);
});
