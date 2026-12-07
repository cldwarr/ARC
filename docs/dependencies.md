# Зависимости ARC

Каждая зависимость — с причиной (MASTER_PROMPT §3.4). Новая зависимость добавляется
сюда в том же изменении, где появляется в коде.

## Rust

| Крейт | Где | Зачем | Почему не std / уже имеющееся |
|---|---|---|---|
| `tauri` 2.13 (`tray-icon`) | arc-app | Хост WebView2, окна, IPC, иконка ARC в трее | Выбранная платформа (ADR-0001) |
| `tauri-build` 2.8 | arc-app (build) | Генерация контекста, permissions для команд | Обязателен для Tauri |
| `tauri-plugin-single-instance` 2.5 | arc-app | Не допустить второй экземпляр ARC; повторный запуск фокусирует первый | Две панели задач одновременно — некорректное состояние; плагин официальный, мелкий |
| `windows` 0.101 | arc-platform-windows | Win32/COM/WinRT | Официальные проекции Microsoft |
| `serde`, `serde_json` | все | Контракты и конфиг | Уже транзитивно приходят с Tauri |
| `ts-rs` 12 | arc-contracts | Генерация TS-типов из Rust (ADR-0003) | Ручные типы расходятся |
| `thiserror` 2 | библиотечные крейты | Типизированные ошибки | Без макроса — много шаблонного кода |
| `anyhow` 1 | arc-app | Ошибки на уровне приложения | Используется только в бинарнике |
| `tracing`, `tracing-subscriber`, `tracing-appender` | arc-app, arc-core | Структурные логи, ротация файла | Стандарт экосистемы; `tracing` уже есть в Tauri |
| `tempfile` (dev) | arc-core | Временные папки в тестах персистентности | Только тесты |
| `png` 0.18 | arc-platform-windows | Кодирование иконок приложений (BGRA → PNG) для `arc-icon://` | WIC через COM дал бы тот же результат с большим объёмом `unsafe`; `png` — чистый Rust, небольшой, уже в дереве Tauri |
| `windows-core` 0.101 | arc-platform-windows | Макрос `#[implement]` для COM-колбэков Core Audio (`IAudioEndpointVolumeCallback`, `IMMNotificationClient`) | Часть проекций `windows`, тот же релиз; макрос требует крейт в зависимостях напрямую |

## npm

| Пакет | Зачем |
|---|---|
| `@tauri-apps/api` | Typed `invoke`/`listen` (используется только в `services/ipc.ts`) |
| `@fontsource-variable/inter` | Шрифт Inter (OFL) локально, без сети — решение D6 |
| `@tauri-apps/cli` (dev) | Сборка и запуск |
| `vite` (dev) | Сборщик фронтенда |
| `typescript` (dev) | Проверка типов |
| `vitest` (dev) | Тесты фронтенда |
