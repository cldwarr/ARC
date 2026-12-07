# ADR-0007: Рантайм и безопасность ARC Widgets

- Статус: **Accepted** (2026-12-07, утверждено пользователем)
- Дата: 2026-12-07

## Решение
Три уровня доверия (подробно ARCHITECTURE §8):
1. **Встроенные** — TS-модули в бандле + Rust data providers. Используют тот же SDK и
   permission-проверки, что и сторонние.
2. **Сторонние веб-виджеты** (Фаза 8, после security review) — `iframe sandbox="allow-scripts"`
   без `allow-same-origin`, строгий CSP, без доступа к Tauri IPC, `postMessage`-брокер
   со схемной валидацией и rate limit; сеть только через backend-прокси по allowlist
   из манифеста; отдельное окно-хост для изоляции зависаний.
3. **Нативные расширения** — не в процессе ARC; только отдельный процесс + IPC, после
   отдельного решения.

Разрешения (начальный словарь): `network:<host>`, `location:coarse`, `system.metrics`,
`media.control`, `audio.volume`, `notifications.read`, `storage:<bytes>`,
`clipboard.write`. Всё, что не объявлено в манифесте, отклоняется брокером.

## Открытые вопросы (🧪)
- Получают ли sandboxed iframe с opaque origin отдельный renderer-процесс в WebView2
  (site isolation)? Если нет — сторонние виджеты только в отдельном окне-хосте.
- Подтвердить, что Tauri 2 не инжектит IPC в cross-origin iframe с нашими настройками.
