/**
 * ARC Studio — Phase 2: diagnostics and the theme preference.
 * Later phases add Dock, widgets and taskbar settings here.
 */
import "@fontsource-variable/inter";
import "../styles/base.css";
import "./studio.css";

import type { AppInfo } from "@contracts/AppInfo";
import type { ArcConfig } from "@contracts/ArcConfig";
import type { ThemePreference } from "@contracts/ThemePreference";
import { h } from "../components/dom";
import { ArcIpcError, arc, forwardErrorsToLog } from "../services/ipc";
import { applyReducedMotion, applyTheme } from "../services/theme";
import { createStore } from "../store/store";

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

function themeCard(config: ArcConfig, onPick: (theme: ThemePreference) => void): HTMLElement {
  const group = h("div", { class: "chips", role: "radiogroup", "aria-labelledby": "theme-title" });
  for (const { value, label } of THEMES) {
    const selected = config.appearance.theme === value;
    const chip = h(
      "button",
      { class: "chip", type: "button", role: "radio", "aria-checked": String(selected) },
      label,
    );
    chip.addEventListener("click", () => onPick(value));
    group.append(chip);
  }
  return h(
    "section",
    { class: "card" },
    h("h2", { class: "card-title", id: "theme-title" }, "Оформление"),
    group,
  );
}

function dockCard(
  config: ArcConfig,
  names: readonly string[] | null,
  onToggle: (enabled: boolean) => void,
): HTMLElement {
  const group = h("div", { class: "chips", role: "radiogroup", "aria-labelledby": "dock-title" });
  for (const [enabled, label] of [
    [true, "Включён"],
    [false, "Выключен"],
  ] as const) {
    const selected = config.dock.enabled === enabled;
    const chip = h(
      "button",
      { class: "chip", type: "button", role: "radio", "aria-checked": String(selected) },
      label,
    );
    chip.addEventListener("click", () => onToggle(enabled));
    group.append(chip);
  }
  // Names Windows shows for the apps, once ARC Core has resolved them.
  const pins = (names ?? config.dock.pinned.map((pin) => pin.name ?? pin.id)).join(", ");
  return h(
    "section",
    { class: "card" },
    h("h2", { class: "card-title", id: "dock-title" }, "ARC Dock"),
    group,
    h("p", { class: "card-note" }, `Закреплено: ${pins || "ничего"}.`),
    h(
      "p",
      { class: "card-note" },
      "Закрепляйте и открепляйте приложения через контекстное меню ARC Dock, меняйте порядок перетаскиванием.",
    ),
  );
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
      h("dt", {}, "Режим"),
      h("dd", {}, info.safeMode ? "Safe Mode — панель задач Windows не изменяется" : "Обычный"),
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

async function main(): Promise<void> {
  forwardErrorsToLog();
  const root = document.getElementById("app");
  if (!root) return;

  const [info, initialConfig] = await Promise.all([arc.getAppInfo(), arc.getConfig()]);
  const config = createStore(initialConfig);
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

  const pickTheme = async (theme: ThemePreference): Promise<void> => {
    try {
      config.set(await arc.setTheme(theme));
      error.set(null);
    } catch (e) {
      error.set(e instanceof ArcIpcError ? e.message : "Не удалось изменить тему");
    }
  };

  const toggleDock = async (enabled: boolean): Promise<void> => {
    try {
      config.set(await arc.setDockEnabled(enabled));
      error.set(null);
    } catch (e) {
      error.set(e instanceof ArcIpcError ? e.message : "Не удалось переключить ARC Dock");
    }
  };

  const render = (): void => {
    const current = config.get();
    const message = error.get();
    const children: Node[] = [
      h(
        "header",
        { class: "studio-header" },
        h("h1", { class: "studio-title" }, "ARC Studio"),
        h("p", { class: "studio-lead" }, "Прототип ARC Dock. Виджеты появятся в следующих фазах."),
      ),
      message ? h("div", { class: "error-banner", role: "alert" }, message) : null,
      themeCard(current, (theme) => void pickTheme(theme)),
      dockCard(current, pinnedNames.get(), (enabled) => void toggleDock(enabled)),
      systemCard(info),
      filesCard(info),
    ].filter((node): node is HTMLElement => node !== null);
    root.replaceChildren(...children);
    root.removeAttribute("aria-busy");
  };

  config.subscribe((next, previous) => {
    if (next.appearance.theme !== previous.appearance.theme) {
      stopFollowingTheme();
      stopFollowingTheme = applyTheme(next.appearance.theme);
    }
    applyReducedMotion(next.appearance.reduceMotion);
    render();
  });
  error.subscribe(render);
  pinnedNames.subscribe(render);
  // Another window (or a future ARC Studio instance) may change the config.
  await arc.onConfigChanged((next) => config.set(next));

  render();
  // Pins only change by editing config.json (restart), so resolve them once.
  refreshPinnedNames();
}

main().catch((e: unknown) => {
  void arc.log("error", `ARC Studio failed to start: ${String(e)}`);
});
