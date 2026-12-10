# ARC — Архитектура

> Статус: **Accepted** (2026-12-07). Документ описывает целевую архитектуру.
> Реализовано к концу Фазы 2: §3, §5.1 пп. 1–3 и 6, §10 (кроме состояния виджетов и
> Credential Manager). Фаза 6: §8.1 (Registry, Manager, Runtime, Permissions, Host),
> подробности — ADR-0011.
> Фаза 7: окна `panel`, размещение `arc_core::layout::place_panel`, ADR-0013.
> Фаза 8 (идёт): ARC Studio по разделам, окно без рамки, стиль ARC Glass — ADR-0014; перетаскивание в Dock, размеры виджетов 1×1–3×1 — ADR-0015.
> Остальное — следующие фазы, см. `ROADMAP.md`.

Легенда достоверности, используемая во всех документах ARC:

| Метка | Значение |
|---|---|
| ✅ **Проверено** | Проверено в среде разработки в этой сессии |
| 📘 **Документировано** | Поведение описано в официальной документации Microsoft / Tauri; на этой машине ещё не проверялось |
| ⚠️ **Недокументировано** | Работает на практике, но Microsoft это не гарантирует; может сломаться после обновления Windows |
| 🧪 **Нужен прототип** | Гипотеза; подтверждается или опровергается spike-прототипом до реализации |

---

## 1. Продукт и нейминг

**ARC** — плавающая замена панели задач Windows с системой интерактивных виджетов.
Все подсистемы именуются от корня `ARC`:

| Имя | Что это | Слой |
|---|---|---|
| **ARC** | Продукт и приложение (`arc.exe`) | — |
| **ARC Dock** | Плавающий Dock: Start, закреплённые и запущенные приложения, виджеты, трей, часы | UI + core |
| **ARC Launcher** | Собственная поверхность «Пуск»: поиск, закреплённые приложения, питание | UI + core |
| **ARC Widgets** | Движок виджетов (Registry, Manager, Host, Runtime, Layout, Permissions) | core + UI |
| **ARC Widget SDK** | Публичный версионированный контракт для виджетов | contracts |
| **ARC Panels** | Expanded-представления виджетов (всплывающие панели над Dock) | UI |
| **ARC Tray** | Область уведомлений: значки приложений в Dock и панель «Скрытые значки» (ARC как хост трея, ADR-0017), системные индикаторы | platform + UI |
| **ARC Quick** | Свои панели «Сеть» (Wi‑Fi, Bluetooth, авиарежим) и «Звук» (громкость, устройство, микшер) — встроенные ARC Panels (ADR-0016) | platform + UI |
| **ARC Studio** | Окно настроек: внешний вид, раскладка, галерея виджетов; стиль ARC Noir (E19) и «Знакомство» при первом запуске | UI |
| **ARC Guard** | Безопасный режим, восстановление панели задач Windows, диагностика | core + platform |
| **ARC Core** | Rust-ядро: состояние, события, конфигурация, раскладка | core |

---

## 2. Рекомендуемый стек

| Область | Выбор | Почему |
|---|---|---|
| Язык ядра | **Rust stable**, toolchain `x86_64-pc-windows-msvc` | Требование мастер-промта; безопасная работа с Win32 |
| Оболочка приложения | **Tauri 2** (актуально: `tauri 2.13.0`, ✅ проверено на crates.io 2026-12-07) | Лёгкий нативный хост WebView2, typed IPC, capabilities-модель безопасности |
| Windows API | **`windows` crate** (windows-rs, актуально `0.101.0`, ✅) | Официальные проекции Microsoft для Win32/COM/WinRT |
| Сериализация | `serde`, `serde_json` | Уже транзитивно приходят с Tauri — новых зависимостей нет |
| Логирование | `tracing`, `tracing-subscriber`, `tracing-appender` | Структурные логи, ротация файлов |
| Async | `tokio` — **только тот, что уже внутри Tauri** | Win32-хуки живут на отдельном потоке с message loop, не в tokio (ADR-0006) |
| TS-типы из Rust | `ts-rs` | Rust — единственный источник истины контрактов (ADR-0003) |
| Ошибки | `thiserror` (библиотечные крейты), `anyhow` только в `arc-app` | Типизированные ошибки на границах модулей |
| Фронтенд | **Vanilla TypeScript + Vite + CSS** (`vite 8.x`, `typescript 7.x`, ✅) | Без фреймворка: минимальный рантайм, полный контроль анимаций |
| Тесты фронта | `vitest` (`5.x`, ✅) | Быстро, нативно для Vite |
| Шрифт | **Inter** (OFL, встроен в приложение) — *ждёт решения* | SF Pro лицензионно нельзя использовать на Windows; DESIGN-apple.md сам рекомендует Inter |

Отвергнутые альтернативы и обоснование — в [ADR-0001](docs/decisions/0001-tech-stack.md).

---

## 3. Слои и границы модулей

```
┌──────────────────────────────────────────────────────────────────────┐
│ frontend/ (TypeScript, WebView2)                                     │
│   dock · launcher · panels · studio · widgets(ui) · tokens · motion  │
│   ─ знает только typed commands/events, НЕ знает про Win32 ─         │
└──────────────▲───────────────────────────────┬───────────────────────┘
               │ events (snapshot + delta)     │ commands (typed)
┌──────────────┴───────────────────────────────▼───────────────────────┐
│ arc-app  (src-tauri, бинарник)                                       │
│   Tauri lifecycle · окна · commands · capabilities · wiring          │
├──────────────────────────────────────────────────────────────────────┤
│ arc-widgets            │ arc-core                                    │
│  registry · manager    │  state · events · config · layout engine    │
│  runtime · permissions │  domain-модели · трейты платформы (ports)   │
├────────────────────────┴─────────────────────────────────────────────┤
│ arc-platform-windows  (windows-rs)                                   │
│  shell · window_tracker · app_identity · icons · displays · tray     │
│  appbar · audio · power · network · media · startup · hotkeys        │
├──────────────────────────────────────────────────────────────────────┤
│ arc-contracts  (serde-типы + ts-rs экспорт → shared/contracts/)      │
└──────────────────────────────────────────────────────────────────────┘
```

### 3.1 Cargo workspace (ADR-0002)

Вместо одного крейта `src-tauri` с папками — workspace из нескольких крейтов.
Граница крейта = граница модуля, которую компилятор не даст нарушить.

| Крейт | Зависит от | Запрещено |
|---|---|---|
| `arc-contracts` | serde, ts-rs | любая логика, Win32, Tauri |
| `arc-core` | arc-contracts | Win32, Tauri, UI. Тестируется на любой ОС |
| `arc-widgets` (с Фазы 6) | arc-contracts | Win32, Tauri, UI. Провайдеры с Windows-источниками подключает `arc-app` |
| `arc-platform-windows` | arc-core (трейты), windows-rs | Tauri, UI |
| `arc-app` | всё выше + tauri | бизнес-логика (только связывание) |

`arc-core` объявляет **порты** (трейты): `WindowSource`, `WindowController`,
`DisplaySource`, `IconProvider`, `ShellIntegration`, `SystemIndicators`.
`arc-platform-windows` их реализует. В тестах `arc-core` подставляются фейки —
это даёт юнит-тесты логики группировки, раскладки, конфигурации без Windows.

### 3.2 Структура репозитория (целевая)

```
D:\ARC\
├── DESIGN-apple.md            # источник истины дизайна (не трогаем)
├── MASTER_PROMPT.md
├── README.md · ARCHITECTURE.md · ROADMAP.md · CHANGELOG.md
├── Cargo.toml                 # workspace
├── crates/
│   ├── arc-contracts/
│   ├── arc-core/              # state, events, config, layout
│   ├── arc-widgets/           # widget engine
│   └── arc-platform-windows/  # shell, window_tracker, app_identity, icons,
│                              # displays, appbar, tray, indicators, startup
├── src-tauri/                 # arc-app: main.rs, commands/, windows/, capabilities/
├── frontend/
│   ├── index.html · dock.html · launcher.html · panel.html · studio.html
│   └── src/
│       ├── styles/tokens.css  # единственное место с визуальными значениями
│       ├── styles/motion.css
│       ├── services/ipc.ts    # обёртка над invoke/listen с типами
│       ├── store/             # маленький реактивный store (~100 строк)
│       ├── dock/ · launcher/ · panels/ · studio/ · widgets/ · components/
│       └── tests/
├── shared/contracts/generated/  # TS-типы, сгенерированные ts-rs (не редактировать)
├── docs/decisions/ · docs/windows-compatibility/ · docs/design/ · docs/modules/
└── assets/                    # оригинальные иконки ARC (никаких ассетов Apple)
```

Пустые папки «на будущее» не создаются — модуль появляется вместе с кодом.

---

## 4. Окна и процессы

Tauri-приложение — один процесс `arc.exe` + процессы WebView2 (browser + renderer'ы,
GPU), которые WebView2 разделяет между окнами одного приложения.

| Окно | Сколько | Свойства | Зачем отдельное |
|---|---|---|---|
| `dock:<monitor-id>` | по одному на монитор, где включён Dock | прозрачное, без рамки, topmost, `skipTaskbar`, **`WS_EX_NOACTIVATE`** | Клик по Dock не должен отнимать фокус у активного окна |
| `panel-<instanceId>` | 0–N, по одному на виджет, чью панель открывали (создаётся при первом открытии, дальше скрыто) | прозрачное, topmost, активируемое, `WS_EX_TOOLWINDOW`, регион по карточке (ADR-0013) | Виджетам нужен ввод с клавиатуры (Notes) |
| `launcher` | 0–1, создаётся лениво | активируемое | Поиск с клавиатуры |
| `studio` | 0–1, создаётся при открытии и **уничтожается** при закрытии | обычное окно с рамкой | Экономия памяти: настройки открывают редко |
| `preview` | 1, создаётся при старте скрытым | прозрачное, topmost, `WS_EX_NOACTIVATE`, регион по карточке; WebView рисует карточку, DWM — миниатюры поверх (ADR-0012) | DWM-превью рисуется поверх веб-контента, его нельзя смешать с HTML |

**Почему `WS_EX_NOACTIVATE` критичен** (🧪 нужен прототип с WebView2): классическая
проблема альтернативных панелей — к моменту обработки клика по иконке активного
приложения foreground уже переключился на саму панель, и логика «клик по активному →
свернуть» ломается. Неактивируемое окно сохраняет foreground за приложением
пользователя. Tauri 2 не выставляет этот стиль сам — он ставится через HWND окна в
`arc-platform-windows`.

**Прозрачные пиксели ловят клики.** У прозрачного окна WebView2 хит-тест
прямоугольный (📘). Поэтому окно Dock подгоняется точно под размер Dock, а панели —
под размер панели. Анимации «раскрытия» идут внутри окна (transform/opacity),
окно не ресайзится покадрово.

---

## 5. Поток данных и IPC (ADR-0003)

### 5.1 Принципы

1. Контракты описываются **в Rust** (`arc-contracts`), TS-типы генерируются `ts-rs`
   в `shared/contracts/generated/`. Ручных дубликатов типов нет.
2. **Commands** (frontend → backend): маленький явный набор, каждый проверяет вход.
3. **Events** (backend → frontend): модель **snapshot + delta с номером ревизии**.
   - При старте окно вызывает `get_taskbar_snapshot()` → полное состояние + `rev`.
   - Дальше приходят `taskbar://delta { rev, changes[] }`.
   - Пропуск ревизии → фронтенд запрашивает снапшот заново. Нет расхождений состояния.
4. **Коалесинг**: Win32-события (особенно `NAMECHANGE` заголовков) собираются в пачки
   с окном ~32 мс перед отправкой. **Никакого покадрового IPC**, никаких анимаций в Rust.
5. **Иконки не ходят через IPC base64.** Отдаются через кастомный протокол
   `arc-icon://<key>` (Tauri `register_uri_scheme_protocol`), из LRU-кэша в памяти и
   дискового кэша `%LOCALAPPDATA%\ARC\cache\icons`.
6. **Capabilities Tauri** на каждое окно: окно Dock не может вызвать команды Studio,
   виджетные iframe'ы вообще не имеют доступа к Tauri IPC.

### 5.2 Основной конвейер окон

```
Win32 (SetWinEventHook + RegisterShellHookWindow)
   │   [поток "arc-shell-events": собственный GetMessage-цикл]
   ▼
bounded channel (ёмкость 1024, политика переполнения: drop + полный ресинк)
   ▼
arc-core::TaskbarState  (фильтр «окно панели задач», идентичность, группировка)
   ▼
коалесинг 32 мс → delta{rev}
   ▼
Tauri emit → frontend store → Dock рендерит изменения
```

Polling не используется для окон. Polling допускается только там, где у Windows
нет событийного API, и это документируется (CPU/GPU-нагрузка для System Monitor).

### 5.3 Начальный набор контрактов (эскиз)

```rust
// arc-contracts
pub struct AppId(String);              // AUMID или нормализованный путь exe
pub struct WindowId(u64);              // HWND как непрозрачный идентификатор
pub struct TaskbarSnapshot { rev: u64, apps: Vec<AppEntry>, foreground: Option<WindowId> }
pub struct AppEntry { id: AppId, name: String, icon_key: String,
                      pinned: bool, windows: Vec<WindowEntry> }
pub struct WindowEntry { id: WindowId, title: String, minimized: bool,
                         flashing: bool, monitor: MonitorId }
pub enum TaskbarChange { AppAdded(AppEntry), AppRemoved(AppId),
                         WindowUpdated(WindowEntry), ForegroundChanged(Option<WindowId>) }
pub enum WindowAction { Activate, Minimize, Restore, Close }
```

---

## 6. Интеграция с Windows (обзор; детали — `docs/windows-compatibility/`)

| Задача | API | Достоверность |
|---|---|---|
| Перечисление окон | `EnumWindows` + фильтр (visible, не `WS_EX_TOOLWINDOW`, owner/`WS_EX_APPWINDOW`, не cloaked через `DwmGetWindowAttribute(DWMWA_CLOAKED)`) | 📘 API; 🧪 точность фильтра |
| События окон | `SetWinEventHook` (`EVENT_SYSTEM_FOREGROUND`, `EVENT_OBJECT_SHOW/HIDE/DESTROY/NAMECHANGE`, `MINIMIZESTART/END`), `WINEVENT_OUTOFCONTEXT` | 📘 |
| Shell-события | `RegisterShellHookWindow` (`HSHELL_WINDOWCREATED/DESTROYED/FLASH/RUDEAPPACTIVATED`) | 📘, но MS пишет «not intended for general use» |
| Виртуальные рабочие столы | `IVirtualDesktopManager::IsWindowOnCurrentVirtualDesktop` | 📘 |
| Идентичность приложения | `SHGetPropertyStoreForWindow` → `PKEY_AppUserModel_ID`; `GetApplicationUserModelId` для упакованных процессов; fallback `QueryFullProcessImageNameW` | 📘; 🧪 UWP через `ApplicationFrameHost.exe` |
| Иконки | `IShellItemImageFactory` (exe и `shell:AppsFolder\<AUMID>`), `WM_GETICON` | 📘 |
| Активация | `SetForegroundWindow`, `ShowWindow(SW_RESTORE)`, `WM_SYSCOMMAND SC_MINIMIZE/SC_CLOSE` | 📘; ограничения foreground lock снимаются тем, что ввод пришёл в наш процесс |
| Превью окон | `DwmRegisterThumbnail` в отдельное окно `preview` | 📘; ✅ проверено вживую 2026-12-08 (в том числе свёрнутые окна) |
| Мониторы/DPI | `EnumDisplayMonitors`, `GetMonitorInfoW` (`rcWork`), `GetDpiForMonitor`, `WM_DISPLAYCHANGE`, `WM_DPICHANGED`; Per-Monitor V2 | 📘 |
| Рабочая область | `SHAppBarMessage` (`ABM_NEW/QUERYPOS/SETPOS`) — опционально, режим «резервировать место» | 📘 |
| Рестарт Explorer | `RegisterWindowMessageW("TaskbarCreated")` | 📘 |
| Скрытие панели Windows | Уровни 0–2, см. §7 | 📘 / ⚠️ |
| Трей | См. `docs/windows-compatibility/system-tray.md` | ⚠️ самый рискованный пункт |
| Звук | Core Audio `IAudioEndpointVolume` + `IAudioEndpointVolumeCallback`, `IMMNotificationClient` | 📘 событийно |
| Сеть | `INetworkListManager` + события подключения | 📘 событийно |
| Батарея | `GetSystemPowerStatus` + `RegisterPowerSettingNotification` | 📘 событийно |
| Медиа | WinRT `GlobalSystemMediaTransportControlsSessionManager` | 📘 событийно |
| CPU / RAM / GPU | `GetSystemTimes`, `GlobalMemoryStatusEx`, PDH-счётчики `GPU Engine` | 📘, **polling** (событий нет) — 1–2 с, только пока виджет видим |
| Температуры | Публичного надёжного API нет | ❌ показываем «недоступно», без фейковых данных |
| Автозапуск | `HKCU\...\Run` (непакетная сборка) или `StartupTask` (MSIX) | 📘 |
| Горячие клавиши | `RegisterHotKey` (сочетания с Win зарезервированы системой) | 📘 |

---

## 7. Стратегия замены панели задач (ADR-0005)

Полностью заменить панель задач Explorer одним публичным API **невозможно**.
ARC никогда не убивает Explorer, не патчит системные файлы, не внедряет DLL в
`explorer.exe` и не правит реестр Explorer (`StuckRects3` и т. п.).

| Уровень | Что делает | Механизм | Откат | Риск |
|---|---|---|---|---|
| **0. Coexist** (по умолчанию, Safe Mode) | Dock поверх, панель Windows видна | — | не нужен | нет |
| **1. Auto-hide** | Панель Windows уходит в авто-скрытие | `SHAppBarMessage(ABM_SETSTATE, ABS_AUTOHIDE)` — 📘 | вернуть сохранённое исходное состояние | Низкий. Настройка переживает краш ARC, но панель остаётся доступной наведением на край — пользователь не теряет рабочий стол |
| **2. Hidden** | Панель не появляется вовсе | Уровень 1 + `ShowWindow(SW_HIDE)` для `Shell_TrayWnd` / `Shell_SecondaryTrayWnd` — ⚠️ | `SW_SHOW` + вернуть auto-hide; Explorer сам показывает панель после своего рестарта | Средний: Explorer может вернуть панель; при краше ARC панель скрыта до восстановления → нужен ARC Guard |

**ARC Guard (обязателен до включения уровня 2):**
- Флаг «грязного выхода» в `%LOCALAPPDATA%\ARC\session.json`: если прошлый запуск
  изменил панель и не завершился штатно → при старте панель восстанавливается и ARC
  запускается в Safe Mode (уровень 0) с объяснением.
- `arc.exe --restore-taskbar` + ярлык «ARC — Restore Windows taskbar» в меню Пуск.
- Глобальная горячая клавиша экстренного восстановления (предложение:
  `Ctrl+Alt+Shift+F12`).
- Обработчики `WM_ENDSESSION`, `Ctrl+C`, panic hook → восстановление панели.
- Повторное применение уровня при `TaskbarCreated` (рестарт Explorer).
- Отдельный процесс-сторож — **только если** прототип покажет, что внутрипроцессного
  восстановления недостаточно (решение в Фазе 5).

---

## 8. ARC Widgets — движок и безопасность (ADR-0007)

### 8.1 Модули

| Модуль | Где | Ответственность |
|---|---|---|
| Widget SDK | `arc-contracts` + `frontend/src/widgets/sdk` | Манифест, API хоста, версия SDK (semver; хост поддерживает `major` текущий и предыдущий) |
| Registry | `arc-widgets` | Регистрация типов виджетов, валидация манифестов |
| Manager | `arc-widgets` | Экземпляры, порядок, размеры, настройки, персистентность |
| Runtime | `arc-widgets` | Data providers (Rust), их жизненный цикл, рестарт с backoff, лимиты частоты |
| Permissions | `arc-widgets` | Проверка каждого запроса виджета против манифеста |
| Layout Engine | `arc-core::layout` | Размеры, порядок, overflow, размещение панелей |
| Host | `frontend/src/widgets/host` | Монтирование Compact/Expanded-представлений, error boundary |
| Events | `arc-contracts` | Типизированные события `widget://<instance>/…` |

Движок не зависит от визуальной реализации Dock: Dock — лишь один из «слотов» хоста.

### 8.2 Манифест виджета (эскиз)

```jsonc
{
  "id": "arc.weather",               // стабильный уникальный id
  "sdk": "1.0",
  "version": "0.1.0",
  "name": "Weather", "description": "…", "publisher": "ARC",
  "icon": "assets/weather.svg",
  "presentations": ["compact", "expanded"],
  "sizes": ["s", "m"], "defaultSize": "s",
  "configSchema": { /* JSON Schema */ },
  "permissions": ["network:api.open-meteo.com", "location:coarse"],
  "update": { "intervalSec": 900, "whenHidden": "pause" },
  "events": ["system.theme", "system.power"],
  "state": { "persist": ["lastForecast"], "maxBytes": 65536 }
}
```

### 8.3 Уровни доверия

| Уровень | Что | Исполнение | Когда |
|---|---|---|---|
| **Встроенные** | Clock, System Monitor, Media, Weather, Calendar, Notes… | TS-модули в бандле фронтенда + Rust data providers. Проходят через тот же SDK и permission-проверки («dogfooding») | Фаза 6 |
| **Сторонние веб-виджеты** | HTML/JS от сторонних авторов | `<iframe sandbox="allow-scripts">` (opaque origin, без Tauri IPC), строгий CSP, сообщения только через `postMessage`-брокер со схемной валидацией; сеть только через backend-прокси по allowlist из манифеста. Для изоляции зависаний — отдельное окно-хост (свой renderer-процесс) | Фаза 8, после security review |
| **Нативные расширения** | Rust/DLL | Только отдельный процесс + IPC (named pipe). **Динамическая загрузка кода в процесс ARC запрещена** | Не планируется без отдельного решения |

Гарантии: падение/зависание/мусорные сообщения виджета не роняют Dock (error
boundary на фронте, `catch_unwind`/изолированные задачи и рестарт с backoff в Rust,
валидация всех payload'ов, лимиты размера состояния и частоты сообщений).

---

## 9. Layout Engine

Разделён по тому, кто владеет данными:

- **`arc-core::layout` (Rust, чистые функции, юнит-тесты):** геометрия окон в
  физических пикселях — прямоугольник Dock на каждом мониторе (выравнивание, отступ
  от края, `rcWork`, DPI), размещение Expanded-панелей (над якорем, сдвиг внутрь
  экрана, никогда не за краем, детерминированное разрешение коллизий между
  закреплёнными панелями), реакция на отключение монитора (перенос Dock на primary).
- **`frontend/src/layout` (TS):** раскладка элементов внутри Dock при заданной
  доступной ширине: порядок секций (Start → pinned → running → separator → widgets →
  tray → clock), приоритеты, overflow-поверхность. Геометрия компонентов никогда не
  искажается — при нехватке места скрываются элементы низкого приоритета в overflow.

---

## 10. Конфигурация и персистентность (ADR-0004)

- Формат: **JSON** с полем `schemaVersion`, путь `%APPDATA%\ARC\config.json`.
- Миграции: цепочка `vN → vN+1`, каждая покрыта тестом.
- Запись атомарная: `config.json.tmp` → `fsync` → `rename`; хранится `config.json.bak`
  последней валидной версии. Повреждённый файл → загрузка `.bak` → дефолты, исходный
  файл сохраняется как `config.corrupt-<timestamp>.json`, пользователь уведомляется.
- Состояние виджетов: `%APPDATA%\ARC\widgets\<instance-id>.json`, лимит размера.
- Рантайм-состояние (список окон, foreground) **не** персистится.
- Секреты (API-ключи виджетов, если появятся) — через Windows Credential Manager,
  не в JSON.
- Логи: `%LOCALAPPDATA%\ARC\logs\arc.<date>.log`, ротация 7 файлов.

---

## 11. Дизайн-система (ADR-0009)

`DESIGN-apple.md` — источник истины. Он описывает **веб-сайт**, а не десктопный Dock,
поэтому часть правил нужно расширить. Все расширения — в
[`docs/design/arc-design-system.md`](docs/design/arc-design-system.md), со статусом
*Proposed*. Ключевые применяемые правила:

- Один акцент: Action Blue `#0066cc` (на тёмном — `#2997ff`), фокус-кольцо `#0071e3` 2px.
- Чернила `#1d1d1f`, поверхности parchment `#f5f5f7` / tile `#272729`.
- Радиусы только из шкалы: 8 / 11 / 18 / pill. Никаких промежуточных.
- Нажатие: `transform: scale(0.95)` на всём интерактивном.
- Никаких декоративных градиентов и теней на UI.
- Плавающая поверхность = «frosted» материал: parchment/tile 80% + `saturate(180%) blur(20px)`
  — на десктопе реализуется системным backdrop DWM, не CSS (CSS не размывает рабочий стол).
- Веса 300/400/600/700, 500 не используется.
- Все значения только через `frontend/src/styles/tokens.css`.

---

## 12. Производительность — бюджеты (цели, а не обещания)

Будут измерены на прототипе (Фаза 3) и зафиксированы как базовая линия:

| Метрика | Целевой бюджет | Как измеряем |
|---|---|---|
| Idle CPU (всё дерево процессов) | < 0,5 % среднее за 60 с | Performance counters / ETW |
| Память (private working set, все процессы WebView2) | < 150 МБ с одним Dock | Process Explorer / скрипт |
| Холодный старт до видимого Dock | < 1,5 с | лог-маркеры |
| Событие окна → обновление Dock | < 50 мс p95 | timestamps в delta |

---

## 13. Ключевые риски

| # | Риск | Вероятность | Митигация |
|---|---|---|---|
| R1 | Трей: нет публичного API для отображения чужих tray-иконок | Высокая | См. system-tray.md; поэтапно, с честным fallback |
| R2 | Explorer возвращает скрытую панель / меняет поведение после обновлений | Средняя | Уровни 0–2, ARC Guard, повторное применение по `TaskbarCreated` |
| R3 | Системный backdrop DWM прямоугольный, а Dock скруглённый | ✅ Подтвердился (S1) | CSS-материал без размытия; композиционное окно — отдельный будущий спайк (ADR-0008) |
| R4 | `WS_EX_NOACTIVATE` + WebView2: клики/hover/IME | ✅ Снят (S2) | Клики и hover работают, фокус не отбирается; клавиатура — отдельной задачей (L10) |
| R5 | Неточная идентичность приложений (UWP, PWA, лаунчеры, Electron) | Средняя | AUMID-first, таблица исключений, тесты |
| R6 | Память WebView2 выше бюджета при нескольких окнах | Средняя | Ленивые окна, уничтожение Studio/Launcher, измерения. Фаза 4: `--disable-gpu` — Dock 113,5 МБ при бюджете 150 МБ (baseline.md) |
| R7 | Win key и нативное меню Пуск при скрытой панели | Средняя | 🧪 Spike S5 |
| R8 | Изменения Windows 11 в будущих сборках | Постоянная | Детект возможностей в рантайме, CI-чеклист ручных тестов |
