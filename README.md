# ARC

Плавающая замена панели задач Windows 11 (и Windows 10) с системой интерактивных
виджетов. Rust + Tauri 2 + TypeScript, дизайн по [`DESIGN-apple.md`](DESIGN-apple.md).

> **Статус: Фаза 4 (ядро панели задач) завершена.** Над панелью задач Windows
> появляется плавающий ARC Dock: кнопка «Пуск», закреплённые и запущенные приложения
> с индикаторами, контекстное меню, часы. Панель задач Windows не меняется — Dock
> работает рядом с ней (уровень 0).

## Семейство ARC

| Имя | Назначение |
|---|---|
| **ARC Dock** | Плавающий Dock: Start, приложения, виджеты, трей, часы |
| **ARC Launcher** | Собственная поверхность «Пуск» |
| **ARC Widgets** / **ARC Widget SDK** | Движок виджетов и публичный контракт |
| **ARC Panels** | Expanded-представления виджетов |
| **ARC Tray** | Трей и системные индикаторы |
| **ARC Studio** | Настройки, внешний вид, галерея виджетов |
| **ARC Guard** | Safe Mode и восстановление панели задач Windows |
| **ARC Core** | Rust-ядро |

## Документы

| Документ | Что внутри |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | Стек, слои, окна, IPC, Win32-интеграция, виджеты, риски |
| [ROADMAP.md](ROADMAP.md) | Фазы 1–9 и spike-прототипы |
| [docs/decisions/](docs/decisions/README.md) | ADR-0001…0010 |
| [docs/windows-compatibility/](docs/windows-compatibility/README.md) | Матрица ОС, замена панели, трей |
| [docs/design/arc-design-system.md](docs/design/arc-design-system.md) | Применение DESIGN-apple.md + расширения |
| [docs/known-limitations.md](docs/known-limitations.md) | Известные ограничения |
| [docs/performance/baseline.md](docs/performance/baseline.md) | Замеры CPU, памяти и времени запуска по фазам |

## Требования для сборки

- Windows 11 22H2+ (или Windows 10 22H2)
- Rust stable (`x86_64-pc-windows-msvc`) через rustup — версия задаётся `rust-toolchain.toml`
- Visual Studio 2022 Build Tools: «Desktop development with C++» + Windows SDK
- Node.js 20+ и npm
- WebView2 Runtime

## Команды

| Команда | Что делает |
|---|---|
| `npm install` | Установить зависимости фронтенда |
| `npm run dev` | Запустить ARC в режиме разработки (Vite + hot reload) |
| `npm run build` | Собрать релиз и установщик NSIS (`target/release/bundle/nsis/`) |
| `npx tauri build --no-bundle` | Только `target/release/arc.exe`, без установщика |
| `npm run check` | Всё сразу: rustfmt, clippy `-D warnings`, cargo test, актуальность TS-контрактов, tsc, vitest |
| `npm run contracts` | Перегенерировать TS-типы из `arc-contracts` в `shared/contracts/generated/` |

Запуск: `arc.exe` показывает ARC Dock и добавляет значок ARC в трей. ARC Studio
открывается при первом запуске, при повторном запуске `arc.exe` и из меню значка в
трее. Закрытие Studio не завершает ARC — выход через меню значка в трее.

ARC Dock включается и выключается в ARC Studio. Что умеет Dock:

- Показывает закреплённые приложения и окна запущенных, сгруппированные по
  приложению. Окна других виртуальных рабочих столов не показываются.
- Под значком точка — приложение запущено, капсула — его окно активно, пульсирующая
  капсула — окно просит внимания.
- Клик: запустить, если окон нет; одно окно — активировать или свернуть, если оно
  уже активно; несколько окон — переключать по очереди. Средний клик — новое окно.
- Правый клик — меню: «Новое окно» или «Открыть», «Закрепить в ARC Dock» или
  «Открепить от ARC Dock», «Закрыть окно» или «Закрыть все окна». Стрелки, Tab и
  Enter работают в меню, Esc закрывает его и возвращает фокус.
- Закреплённые значки можно перетаскивать, порядок сохраняется.

Закреплённые приложения хранятся в `config.json` (`dock.pinned`). Своё имя или
путь можно задать вручную, изменения применятся после перезапуска ARC:

```json
{ "id": "calc", "target": { "kind": "appUserModelId", "id": "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App" } },
{ "id": "cmd", "name": "Командная строка", "target": { "kind": "path", "path": "%WINDIR%\\System32\\cmd.exe" } }
```

`id` — латиница, цифры, `-` и `_`, уникальный. `name` необязателен: по умолчанию
используется имя, которое показывает Windows. `arc.exe --safe-mode` — запуск без
изменений панели задач (имеет смысл с Фазы 5). Уровень логов: переменная `ARC_LOG`
(`ARC_LOG=debug`). Для диагностики памяти переменная `ARC_WEBVIEW_ARGS` добавляет
аргументы браузера WebView2 к стандартным (по умолчанию ARC отключает GPU WebView2,
см. `docs/performance/baseline.md`).

## Где ARC хранит данные

| Что | Путь |
|---|---|
| Настройки | `%APPDATA%\ARC\config.json` (+ `config.json.bak`) |
| Повреждённые настройки | `%APPDATA%\ARC\config.corrupt-<время>.json` — сохраняются, не удаляются |
| Логи | `%LOCALAPPDATA%\ARC\logs\arc.<дата>.log`, хранится 7 дней |
| Данные WebView2 | `%LOCALAPPDATA%\dev.arc.app\` |

## Структура

```
crates/arc-contracts         типы IPC и конфига → TS-типы
crates/arc-core              логика без Windows: конфиг, миграции, версии ОС, раскладка Dock
crates/arc-platform-windows  единственный крейт с Win32 и unsafe: окна, оболочка, иконки, ввод
src-tauri/                   приложение: окна (Dock, Studio), команды, arc-icon://, трей, логи
frontend/                    TypeScript + CSS: dock.html, studio.html; токены в styles/tokens.css
shared/contracts/generated/  сгенерированные TS-типы (не править руками)
```

Зависимости и причины их появления — [docs/dependencies.md](docs/dependencies.md).

## Безопасность для системы

ARC никогда не завершает Explorer, не патчит системные файлы, не внедряется в
`explorer.exe`. Любое изменение панели задач Windows обратимо. Если что-то пошло не
так: `Ctrl+Shift+Esc` → «Проводник» → «Перезапустить».

## Принятые решения (утверждены 2026-12-07, по рекомендациям)

| # | Решение | Принято |
|---|---|---|
| D1 | Стек: Tauri 2.13 + vanilla TS + Vite, без UI-фреймворка | Принять |
| D2 | Cargo workspace из 5 крейтов вместо одного `src-tauri` | Принять |
| D3 | Минимум ОС: Win11 22H2 / Win10 22H2; Win10 без размытия | Принять |
| D4 | Уровень 2 замены (скрытие `Shell_TrayWnd`, недокументированно) — разрешить разработку после ARC Guard | Разрешить как опцию, выкл. по умолчанию |
| D5 | Трей, вариант B (перехват как tray-host, недокументированно) — разрешить spike S4 | Разрешить spike, решение после |
| D6 | Шрифт: Inter (встроенный) vs Segoe UI Variable (системный) | Inter — так требует DESIGN-apple.md |
| D7 | Отделение Dock от обоев: hairline без тени (E3-А) vs системная тень (E3-Б) | E3-А |
| D8 | Остальные расширения дизайна E1–E9 | Принять списком |
| D9 | Установка Rust (rustup) и VS Build Tools на эту машину | Нужно для Фазы 2 |
| D10 | `git init` в `D:\ARC` | Да |
