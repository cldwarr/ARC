/**
 * ARC Studio sections and the settings search. Pure, so they can be tested.
 */

export type PageId = "home" | "taskbar" | "dock" | "widgets" | "appearance" | "system";

export interface Page {
  id: PageId;
  label: string;
  /** One line under the page title. */
  lead: string;
}

export const PAGES: readonly Page[] = [
  { id: "home", label: "Главная", lead: "Коротко о том, как сейчас работает ARC." },
  {
    id: "taskbar",
    label: "Панель задач",
    lead: "Что ARC делает со стандартной панелью задач Windows и как её вернуть.",
  },
  { id: "dock", label: "ARC Dock", lead: "Плавающая панель: мониторы, место на экране, увеличение значков и трей." },
  { id: "widgets", label: "Виджеты", lead: "Какие виджеты показывать в ARC Dock и как." },
  { id: "appearance", label: "Оформление", lead: "Тема ARC: светлая, тёмная или как в Windows." },
  { id: "system", label: "Система", lead: "Автозапуск, версия ARC и Windows, файлы настроек и логов." },
];

export function pageOf(id: string | null | undefined): Page {
  return PAGES.find((p) => p.id === id) ?? (PAGES[0] as Page);
}

/** The id of a widget's block on the Widgets page. */
export function widgetAnchor(widget: string): string {
  return `widget-${widget.toLowerCase().replace(/[^a-z0-9-]/g, "-")}`;
}

/** One searchable setting: where it lives and the element to scroll to. */
export interface SearchEntry {
  page: PageId;
  label: string;
  /** id of the element on the page, if not the whole page. */
  anchor?: string;
  keywords: readonly string[];
}

export const SEARCH_INDEX: readonly SearchEntry[] = [
  { page: "taskbar", label: "Режим панели задач Windows", anchor: "taskbar-title", keywords: ["скрыть", "автоскрытие", "не трогать", "taskbar", "guard"] },
  { page: "taskbar", label: "Безопасный режим", anchor: "safe-mode", keywords: ["safe mode", "guard"] },
  { page: "taskbar", label: "Вернуть панель задач Windows", anchor: "taskbar-restore", keywords: ["восстановить", "restore", "горячая клавиша"] },
  { page: "dock", label: "Включить или выключить ARC Dock", anchor: "dock-title", keywords: ["dock", "док"] },
  { page: "dock", label: "Мониторы", anchor: "dock-displays", keywords: ["экран", "дисплей", "все мониторы"] },
  { page: "dock", label: "Резервировать место на экране", anchor: "dock-reserve", keywords: ["развёрнутые окна", "место"] },
  { page: "dock", label: "Свой трей ARC и значки приложений", anchor: "dock-tray", keywords: ["трей", "tray", "значки", "скрытые значки", "область уведомлений"] },
  { page: "dock", label: "Закреплённые приложения", anchor: "dock-pins", keywords: ["закрепить", "pin", "порядок"] },
  { page: "widgets", label: "Музыка", anchor: widgetAnchor("arc.media"), keywords: ["media", "трек", "плеер"] },
  { page: "widgets", label: "Монитор системы", anchor: widgetAnchor("arc.system-monitor"), keywords: ["процессор", "память", "видеокарта", "cpu", "gpu"] },
  { page: "widgets", label: "Часы", anchor: widgetAnchor("arc.clock"), keywords: ["время", "часовой пояс", "clock"] },
  { page: "widgets", label: "Размер виджета", keywords: ["компактный", "обычный"] },
  { page: "appearance", label: "Тема", anchor: "theme-title", keywords: ["светлая", "тёмная", "темная", "dark", "light"] },
  { page: "system", label: "Автозапуск", anchor: "autostart-title", keywords: ["запуск при входе", "автозагрузка"] },
  { page: "system", label: "Версия ARC и Windows", anchor: "system-title", keywords: ["сборка", "версия"] },
  { page: "system", label: "Файлы настроек и логов", anchor: "files-title", keywords: ["config.json", "логи", "журнал"] },
];

function normalize(text: string): string {
  return text.toLocaleLowerCase("ru").replaceAll("ё", "е").trim();
}

/**
 * Settings matching `query`: every word must appear in the label, a keyword
 * or the page name. Label matches first. Empty query: nothing.
 */
export function searchSettings(query: string, index: readonly SearchEntry[] = SEARCH_INDEX): SearchEntry[] {
  const words = normalize(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  const scored: Array<{ entry: SearchEntry; score: number; order: number }> = [];
  index.forEach((entry, order) => {
    const label = normalize(entry.label);
    const rest = normalize([...entry.keywords, pageOf(entry.page).label].join(" "));
    let score = 0;
    for (const word of words) {
      if (label.startsWith(word)) score += 3;
      else if (label.includes(word)) score += 2;
      else if (rest.includes(word)) score += 1;
      else return;
    }
    scored.push({ entry, score, order });
  });
  return scored.sort((a, b) => b.score - a.score || a.order - b.order).map((s) => s.entry);
}

/** The next section for the arrow keys, wrapping around. */
export function stepPage(current: PageId, step: 1 | -1): PageId {
  const i = PAGES.findIndex((p) => p.id === current);
  const next = (i + step + PAGES.length) % PAGES.length;
  return (PAGES[next] as Page).id;
}
