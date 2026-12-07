/** ARC Guard texts for ARC Studio (ADR-0005). Pure, so they can be tested. */
import type { GuardStatus } from "@contracts/GuardStatus";
import type { ReplacementLevel } from "@contracts/ReplacementLevel";

export interface LevelOption {
  value: ReplacementLevel;
  label: string;
  description: string;
}

export const LEVELS: readonly LevelOption[] = [
  {
    value: "coexist",
    label: "Не трогать",
    description: "Панель задач Windows остаётся как есть, ARC Dock работает рядом с ней.",
  },
  {
    value: "autoHide",
    label: "Автоскрытие",
    description:
      "ARC включает стандартную настройку Windows «Автоматически скрывать панель задач». Панель выезжает, если подвести указатель к краю экрана.",
  },
  {
    value: "hidden",
    label: "Скрыть",
    description:
      "ARC прячет окна панели задач Windows. Это недокументированный режим: Windows может временно показать панель снова, ARC сразу её спрячет.",
  },
];

export function levelLabel(level: ReplacementLevel): string {
  return LEVELS.find((option) => option.value === level)?.label ?? level;
}

/** The consent text shown before level 2 is turned on. */
export const HIDDEN_CONSENT = [
  "Панель задач Windows будет скрыта, пока работает ARC. Её функции — Пуск, окна, трей, часы — заменяет ARC Dock.",
  "Windows официально не поддерживает такой режим: после обновлений, смены мониторов или перезапуска Проводника панель может мигнуть или показаться на мгновение.",
  "Панель возвращается сама при выходе из ARC, при выключении компьютера и после сбоя ARC (при следующем запуске).",
] as const;

export interface GuardSummary {
  /** One line: what is applied now. */
  state: string;
  /** Extra notes (Safe Mode, recovery, fallback). */
  notes: string[];
}

export function guardSummary(status: GuardStatus): GuardSummary {
  const notes: string[] = [];
  if (status.recovered) {
    notes.push(
      "Прошлый сеанс ARC завершился без возврата панели задач. ARC вернул её и включил безопасный режим.",
    );
  }
  if (status.safeMode) {
    notes.push(
      "Безопасный режим: ARC не меняет панель задач Windows до выхода из него или до перезапуска ARC.",
    );
  } else if (status.applied !== status.configured) {
    notes.push(
      `Выбрано «${levelLabel(status.configured)}», но сейчас применено «${levelLabel(status.applied)}».`,
    );
  }
  return { state: `Сейчас: ${levelLabel(status.applied)}`, notes };
}

/** How to get the standard taskbar back, for the card's footer. */
export function recoveryHints(status: GuardStatus): string[] {
  const hints: string[] = [];
  if (status.recoveryHotkey) hints.push(`Сочетание клавиш ${status.recoveryHotkey} — вернуть панель задач Windows.`);
  hints.push("Меню значка ARC в трее — «Вернуть панель задач Windows».");
  if (status.recoveryShortcut) {
    hints.push("Меню Пуск → ARC → «Восстановить панель задач Windows» — работает, даже если ARC не запущен.");
  }
  return hints;
}
