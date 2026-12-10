/**
 * ARC Studio → «Знакомство» (E19): the first-run guide. A few questions,
 * each with live pictures; the answers are applied together at the end
 * (the theme changes at once, so it can be seen on the whole window).
 * Shown until it is finished or skipped (`ArcConfig.onboarded`), and again
 * from the «Знакомство» button.
 */
import type { ArcConfig } from "@contracts/ArcConfig";
import type { DockMagnify } from "@contracts/DockMagnify";
import type { GuardStatus } from "@contracts/GuardStatus";
import type { MagnifySize } from "@contracts/MagnifySize";
import type { ReplacementLevel } from "@contracts/ReplacementLevel";
import type { ThemePreference } from "@contracts/ThemePreference";
import type { WidgetManifest } from "@contracts/WidgetManifest";
import type { WidgetSize } from "@contracts/WidgetSize";
import { h } from "../components/dom";
import type { CompactView } from "../widgets/sdk";
import { HIDDEN_CONSENT, LEVELS, levelLabel } from "./guard";
import { magnifyPreview } from "./magnify-preview";
import { THEMES, flowScene, taskbarScene, themeScene, trayScene } from "./scenes";
import { mountPreview } from "./widgets-page";

export interface GuideAnswers {
  level: ReplacementLevel;
  theme: ThemePreference;
  magnify: DockMagnify;
  /** Widgets to add to the Dock (those already there are not repeated). */
  widgets: Array<{ id: string; size: WidgetSize }>;
  trayHost: boolean;
  /** `null`: autostart is unknown, leave it alone. */
  autostart: boolean | null;
}

export interface GuideHost {
  config(): ArcConfig;
  guard(): GuardStatus;
  catalog(): readonly WidgetManifest[] | null;
  autostart(): boolean | null;
  /** Applies a theme at once (it is the preview). */
  previewTheme(theme: ThemePreference): void;
  /** Applies the answers and marks the guide done; throws a message on failure. */
  finish(answers: GuideAnswers): Promise<void>;
  /** Marks the guide done without changing anything else. */
  skip(): void;
}

interface Step {
  id: string;
  eyebrow: string;
  title: string;
  lead: string;
  body: () => HTMLElement;
}

type Magnifying = "off" | MagnifySize;

const MAGNIFY_OPTIONS: ReadonlyArray<{ value: Magnifying; label: string }> = [
  { value: "off", label: "Без увеличения" },
  { value: "small", label: "Небольшое" },
  { value: "medium", label: "Среднее" },
  { value: "large", label: "Большое" },
];

/** A title whose words rise in one after another. */
function risingTitle(text: string, cls: string): HTMLElement {
  const el = h("h1", { class: cls });
  text.split(" ").forEach((word, i) => {
    const w = h("span", { class: "w" }, h("span", { class: "w-in" }, word));
    w.style.setProperty("--k", String(i));
    el.append(w, " ");
  });
  return el;
}

function stagger(el: HTMLElement, i: number): HTMLElement {
  el.style.setProperty("--k", String(i));
  return el;
}

interface Option<T> {
  value: T;
  label: string;
  note?: string;
  scene?: () => HTMLElement;
}

/** Big picture cards, one of which is picked. */
function optionCards<T>(label: string, options: ReadonlyArray<Option<T>>, selected: T, onPick: (value: T) => void, cls = ""): HTMLElement {
  const group = h("div", { class: `opt-grid ${cls}`, role: "radiogroup", "aria-label": label });
  options.forEach((option, i) => {
    const card = h(
      "button",
      { class: "opt", type: "button", role: "radio", "aria-checked": String(option.value === selected) },
      option.scene ? h("span", { class: "opt-scene" }, option.scene()) : null,
      h("span", { class: "opt-text" }, h("span", { class: "opt-label" }, option.label), option.note ? h("span", { class: "opt-note" }, option.note) : null),
      h("span", { class: "opt-check", "aria-hidden": "true" }),
    );
    card.addEventListener("click", () => {
      for (const other of group.children) other.setAttribute("aria-checked", String(other === card));
      onPick(option.value);
    });
    group.append(stagger(card, i));
  });
  return group;
}

/** Small pills, one of which is picked; updates itself. */
function pills<T>(label: string, options: ReadonlyArray<{ value: T; label: string }>, selected: T, onPick: (value: T) => void): HTMLElement {
  const group = h("div", { class: "chips", role: "radiogroup", "aria-label": label });
  for (const option of options) {
    const chip = h("button", { class: "chip", type: "button", role: "radio", "aria-checked": String(option.value === selected) }, option.label);
    chip.addEventListener("click", () => {
      for (const other of group.children) other.setAttribute("aria-checked", String(other === chip));
      onPick(option.value);
    });
    group.append(chip);
  }
  return group;
}

export function openGuide(mount: HTMLElement, host: GuideHost): { close(): void } {
  const config = host.config();
  const guard = host.guard();
  const catalog = host.catalog() ?? [];
  const placed = new Set(config.widgets.map((w) => w.widget));
  const answers: GuideAnswers = {
    level: guard.configured,
    theme: config.appearance.theme,
    magnify: { ...config.dock.magnify },
    widgets: [],
    trayHost: config.tray.host,
    autostart: host.autostart(),
  };
  const views: CompactView[] = [];
  const dropViews = (): void => {
    for (const view of views.splice(0)) {
      try {
        view.destroy?.();
      } catch {
        // A preview going away never breaks the guide.
      }
    }
  };

  // ---- steps -------------------------------------------------------------------------

  const taskbarBody = (): HTMLElement => {
    const consent = h(
      "div",
      { class: "guide-consent", hidden: answers.level !== "hidden" },
      h("p", { class: "guide-consent-title" }, "Выбирая «Скрыть», вы соглашаетесь:"),
      ...HIDDEN_CONSENT.map((line) => h("p", { class: "guide-consent-text" }, line)),
    );
    const cards = optionCards(
      "Панель задач Windows",
      LEVELS.map((l) => ({ value: l.value, label: l.label, note: l.description, scene: () => taskbarScene(l.value) })),
      answers.level,
      (level) => {
        answers.level = level;
        consent.hidden = level !== "hidden";
      },
      "is-three",
    );
    return h("div", { class: "guide-stack" }, cards, consent);
  };

  const themeBody = (): HTMLElement =>
    optionCards(
      "Тема",
      THEMES.map((t) => ({
        value: t.value,
        label: t.label,
        note: t.hint,
        scene: () =>
          h(
            "span",
            { class: `theme-preview${t.value === "system" ? " is-split" : ""}` },
            ...(t.value === "system" ? [themeScene("light"), themeScene("dark")] : [themeScene(t.value)]),
          ),
      })),
      answers.theme,
      (theme) => {
        answers.theme = theme;
        host.previewTheme(theme);
      },
      "is-themes",
    );

  const dockBody = (): HTMLElement => {
    const stage = h("div", { class: "guide-mag" });
    const show = (): void => {
      stage.replaceChildren(magnifyPreview(answers.magnify), h("p", { class: "guide-hint" }, "Наведите курсор на Dock выше"));
    };
    show();
    const current: Magnifying = answers.magnify.enabled ? answers.magnify.size : "off";
    const water = pills(
      "Волна фона",
      [
        { value: true, label: "С волной" },
        { value: false, label: "Без волны" },
      ],
      answers.magnify.water,
      (on) => {
        answers.magnify = { ...answers.magnify, water: on };
        show();
      },
    );
    return h(
      "div",
      { class: "guide-stack" },
      stage,
      h(
        "div",
        { class: "guide-controls" },
        h("div", { class: "guide-control" }, h("span", { class: "eyebrow" }, "Увеличение"), pills("Увеличение значков", MAGNIFY_OPTIONS, current, (value) => {
          answers.magnify = value === "off" ? { ...answers.magnify, enabled: false } : { ...answers.magnify, enabled: true, size: value };
          show();
        })),
        h("div", { class: "guide-control" }, h("span", { class: "eyebrow" }, "Фон"), water),
      ),
    );
  };

  const widgetsBody = (): HTMLElement => {
    dropViews();
    if (catalog.length === 0) return h("p", { class: "guide-hint" }, "Список виджетов не загрузился — их можно добавить позже на странице «Виджеты».");
    const grid = h("div", { class: "opt-grid is-widgets", role: "group", "aria-label": "Виджеты" });
    catalog.forEach((manifest, i) => {
      const there = placed.has(manifest.id);
      const chosen = (): boolean => answers.widgets.some((w) => w.id === manifest.id);
      const preview = mountPreview(manifest, manifest.defaultSize, views);
      const card = h(
        "button",
        { class: "opt", type: "button", role: "checkbox", "aria-checked": String(there || chosen()), disabled: there },
        h("span", { class: "opt-scene is-widget" }, preview.slot),
        h(
          "span",
          { class: "opt-text" },
          h("span", { class: "opt-label" }, manifest.name),
          h("span", { class: "opt-note" }, there ? "Уже в Dock" : manifest.description),
        ),
        h("span", { class: "opt-check", "aria-hidden": "true" }),
      );
      card.addEventListener("click", () => {
        if (chosen()) answers.widgets = answers.widgets.filter((w) => w.id !== manifest.id);
        else answers.widgets.push({ id: manifest.id, size: manifest.defaultSize });
        card.setAttribute("aria-checked", String(chosen()));
      });
      grid.append(stagger(card, i));
    });
    return grid;
  };

  const trayBody = (): HTMLElement =>
    optionCards(
      "Трей",
      [
        { value: true, label: "Значки в ARC Dock", note: "Важные значки — рядом с часами в Dock, остальные — в панели по стрелке.", scene: trayScene },
        { value: false, label: "Как в Windows", note: "Значки остаются в трее Windows, ARC их не трогает.", scene: () => taskbarScene("coexist") },
      ],
      answers.trayHost,
      (host_) => {
        answers.trayHost = host_;
      },
      "is-two",
    );

  const doneBody = (): HTMLElement => {
    const names = answers.widgets.map((w) => catalog.find((m) => m.id === w.id)?.name ?? w.id);
    const rows: Array<[string, string]> = [
      ["Панель задач", levelLabel(answers.level)],
      ["Тема", THEMES.find((t) => t.value === answers.theme)?.label ?? answers.theme],
      ["Увеличение", answers.magnify.enabled ? (MAGNIFY_OPTIONS.find((o) => o.value === answers.magnify.size)?.label ?? "") : "Без увеличения"],
      ["Новые виджеты", names.length > 0 ? names.join(", ") : "Без новых"],
      ["Трей", answers.trayHost ? "В ARC Dock" : "Как в Windows"],
    ];
    return h(
      "div",
      { class: "guide-stack" },
      h(
        "dl",
        { class: "guide-summary" },
        ...rows.flatMap(([k, v], i) => [stagger(h("dt", {}, k), i), stagger(h("dd", {}, v), i)]),
      ),
      answers.autostart === null
        ? null
        : h(
            "div",
            { class: "guide-control" },
            h("span", { class: "eyebrow" }, "Запускать вместе с Windows"),
            pills(
              "Автозапуск",
              [
                { value: true, label: "Да" },
                { value: false, label: "Нет" },
              ],
              answers.autostart,
              (on) => {
                answers.autostart = on;
              },
            ),
          ),
      h("p", { class: "guide-hint" }, "Всё это можно поменять потом в ARC Studio, а знакомство — пройти заново."),
    );
  };

  const steps: Step[] = [
    {
      id: "intro",
      eyebrow: "Знакомство",
      title: "Привет. Это ARC",
      lead: "Плавающая панель вместо панели задач Windows: приложения, трей и виджеты в одном Dock. Пять коротких вопросов — и ARC будет настроен под вас.",
      body: () => h("div", { class: "guide-hero" }, flowScene()),
    },
    {
      id: "taskbar",
      eyebrow: "Вопрос 1 из 5 · Панель задач",
      title: "Что делать с панелью Windows?",
      lead: guard.recoveryHotkey
        ? `ARC Dock работает в любом режиме. Вернуть панель Windows можно в один щелчок или сочетанием ${guard.recoveryHotkey}.`
        : "ARC Dock работает в любом режиме. Вернуть панель Windows можно в один щелчок из меню ARC в трее.",
      body: taskbarBody,
    },
    {
      id: "theme",
      eyebrow: "Вопрос 2 из 5 · Оформление",
      title: "Какой ARC вам ближе?",
      lead: "Тема меняется сразу — посмотрите на это окно.",
      body: themeBody,
    },
    {
      id: "dock",
      eyebrow: "Вопрос 3 из 5 · ARC Dock",
      title: "Как Dock встречает курсор?",
      lead: "Значок под курсором растёт, соседние — меньше, дугой. Попробуйте прямо здесь.",
      body: dockBody,
    },
    {
      id: "widgets",
      eyebrow: "Вопрос 4 из 5 · Виджеты",
      title: "Что держать под рукой?",
      lead: "Виджеты живут в Dock рядом с приложениями, а по щелчку открывают большую панель.",
      body: widgetsBody,
    },
    {
      id: "tray",
      eyebrow: "Вопрос 5 из 5 · Трей",
      title: "Где показывать значки приложений?",
      lead: "Трей Windows всё равно получает все значки, так что без ARC ничего не пропадёт.",
      body: trayBody,
    },
    {
      id: "done",
      eyebrow: "Готово",
      title: "Всё готово",
      lead: "Вот что получится. Нажмите «Готово» — ARC применит выбранное.",
      body: doneBody,
    },
  ];

  // ---- frame -------------------------------------------------------------------------

  const progress = h("div", { class: "guide-progress", "aria-hidden": "true" }, ...steps.map(() => h("span", { class: "guide-seg" }, h("span", {}))));
  const counter = h("span", { class: "guide-counter" });
  const skip = h("button", { class: "guide-skip", type: "button" }, "Пропустить");
  const stage = h("div", { class: "guide-stage" });
  const back = h("button", { class: "button button-secondary", type: "button" }, "Назад");
  const next = h("button", { class: "button button-primary", type: "button" });
  const status = h("p", { class: "guide-status", role: "status" });
  const el = h(
    "div",
    { class: "guide", role: "dialog", "aria-modal": "true", "aria-label": "Знакомство с ARC", tabindex: "-1" },
    h("div", { class: "guide-wordmark", "aria-hidden": "true" }, "ARC"),
    h("div", { class: "guide-head" }, counter, progress, skip),
    stage,
    h("div", { class: "guide-foot" }, back, status, next),
  );
  mount.append(el);
  mount.classList.add("has-guide");

  let index = -1;
  let busy = false;
  const show = (to: number): void => {
    const step = steps[to];
    if (!step) return;
    const forward = to >= index;
    const old = stage.firstElementChild;
    if (old) {
      old.classList.add(forward ? "is-out-back" : "is-out-forward");
      old.setAttribute("inert", "");
      setTimeout(() => old.remove(), 420);
    }
    const page = h(
      "section",
      { class: `guide-step is-${step.id} ${forward ? "is-in-forward" : "is-in-back"}` },
      h("p", { class: "eyebrow" }, step.eyebrow),
      risingTitle(step.title, "guide-title"),
      h("p", { class: "guide-lead" }, step.lead),
      h("div", { class: "guide-body" }, step.body()),
    );
    stage.append(page);
    index = to;
    counter.textContent = `${String(to + 1).padStart(2, "0")} / ${String(steps.length).padStart(2, "0")}`;
    [...progress.children].forEach((seg, i) => {
      seg.classList.toggle("is-done", i < to);
      seg.classList.toggle("is-on", i === to);
    });
    back.hidden = to === 0;
    next.textContent = to === 0 ? "Начнём" : to === steps.length - 1 ? "Готово" : "Дальше";
    // Hidden, not removed: the header keeps its height on the last step.
    skip.style.visibility = to === steps.length - 1 ? "hidden" : "";
    status.textContent = "";
    stage.scrollTop = 0;
  };

  const close = (): void => {
    el.classList.add("is-leaving");
    mount.classList.remove("has-guide");
    dropViews();
    setTimeout(() => el.remove(), 480);
  };

  back.addEventListener("click", () => show(index - 1));
  next.addEventListener("click", () => {
    if (busy) return;
    if (index < steps.length - 1) {
      show(index + 1);
      return;
    }
    busy = true;
    next.disabled = true;
    back.disabled = true;
    next.textContent = "Применяю…";
    host
      .finish(answers)
      .then(close)
      .catch((e: unknown) => {
        status.textContent = e instanceof Error ? e.message : String(e);
        next.textContent = "Готово";
      })
      .finally(() => {
        busy = false;
        next.disabled = false;
        back.disabled = false;
      });
  });
  skip.addEventListener("click", () => {
    host.skip();
    close();
  });

  show(0);
  el.focus();
  return { close };
}
