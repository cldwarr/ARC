/**
 * Typed bridge to ARC Core (ADR-0003). The rest of the frontend never calls
 * `invoke` or `listen` directly, and never sees untyped payloads.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import type { AppInfo } from "@contracts/AppInfo";
import type { ArcConfig } from "@contracts/ArcConfig";
import type { DockDisplays } from "@contracts/DockDisplays";
import type { DockLayout } from "@contracts/DockLayout";
import type { DockState } from "@contracts/DockState";
import type { GuardStatus } from "@contracts/GuardStatus";
import type { IpcError } from "@contracts/IpcError";
import type { TaskbarDelta } from "@contracts/TaskbarDelta";
import type { TaskbarSnapshot } from "@contracts/TaskbarSnapshot";
import type { LogLevel } from "@contracts/LogLevel";
import type { PreviewContent } from "@contracts/PreviewContent";
import type { PreviewLayout } from "@contracts/PreviewLayout";
import type { PreviewRequest } from "@contracts/PreviewRequest";
import type { ReplacementLevel } from "@contracts/ReplacementLevel";
import type { SystemStatus } from "@contracts/SystemStatus";
import type { SystemSurface } from "@contracts/SystemSurface";
import type { ThemePreference } from "@contracts/ThemePreference";
import type { WidgetCommand } from "@contracts/WidgetCommand";
import type { WidgetData } from "@contracts/WidgetData";
import type { WidgetInstance } from "@contracts/WidgetInstance";
import type { WidgetSize } from "@contracts/WidgetSize";
import type { WidgetsSnapshot } from "@contracts/WidgetsSnapshot";

/** Mirrors `arc_contracts::events`. */
export const Events = {
  configChanged: "arc://config/changed",
  taskbarDelta: "arc://taskbar/delta",
  guardStatus: "arc://guard/status",
  systemStatus: "arc://system/status",
  dockVisibility: "arc://dock/visibility",
  widgetData: "arc://widgets/data",
  widgetInstances: "arc://widgets/instances",
  previewContent: "arc://preview/content",
  previewHidden: "arc://preview/hidden",
} as const;

export class ArcIpcError extends Error {
  constructor(readonly detail: IpcError) {
    super(detail.message);
    this.name = "ArcIpcError";
  }
}

export function isIpcError(value: unknown): value is IpcError {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as { code?: unknown }).code === "string" &&
    typeof (value as { message?: unknown }).message === "string"
  );
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (raw) {
    throw new ArcIpcError(
      isIpcError(raw) ? raw : { code: "internal", message: String(raw) },
    );
  }
}

export const arc = {
  getAppInfo: () => call<AppInfo>("get_app_info"),
  getConfig: () => call<ArcConfig>("get_config"),
  setTheme: (theme: ThemePreference) => call<ArcConfig>("set_theme", { theme }),
  setDockEnabled: (enabled: boolean) => call<ArcConfig>("set_dock_enabled", { enabled }),
  getDockState: () => call<DockState>("get_dock_state"),
  dockSetLayout: (layout: DockLayout) => call<void>("dock_set_layout", { layout }),
  launchPinned: (id: string) => call<void>("launch_pinned", { id }),
  openStartMenu: () => call<void>("open_start_menu"),
  getTaskbarSnapshot: () => call<TaskbarSnapshot>("get_taskbar_snapshot"),
  taskbarClick: (key: string) => call<void>("taskbar_click", { key }),
  taskbarLaunch: (key: string) => call<void>("taskbar_launch", { key }),
  taskbarClose: (key: string) => call<void>("taskbar_close", { key }),
  taskbarEndTask: (key: string) => call<void>("taskbar_end_task", { key }),
  previewShow: (request: PreviewRequest) => call<void>("preview_show", { request }),
  previewLeave: (now: boolean) => call<void>("preview_leave", { now }),
  previewLayout: (layout: PreviewLayout) => call<void>("preview_layout", { layout }),
  previewHover: (inside: boolean) => call<void>("preview_hover", { inside }),
  previewActivate: (id: number) => call<void>("preview_activate", { id }),
  previewClose: (id: number) => call<void>("preview_close", { id }),
  taskbarPin: (key: string) => call<ArcConfig>("taskbar_pin", { key }),
  dockUnpin: (id: string) => call<ArcConfig>("dock_unpin", { id }),
  dockReorderPins: (ids: string[]) => call<ArcConfig>("dock_reorder_pins", { ids }),
  dockMenuFocus: (open: boolean, restore: boolean) =>
    call<void>("dock_menu_focus", { open, restore }),
  getGuardStatus: () => call<GuardStatus>("get_guard_status"),
  setReplacementLevel: (level: ReplacementLevel, consent: boolean) =>
    call<GuardStatus>("set_replacement_level", { level, consent }),
  setSafeMode: (enabled: boolean) => call<GuardStatus>("set_safe_mode", { enabled }),
  restoreWindowsTaskbar: () => call<GuardStatus>("restore_windows_taskbar"),
  setDockDisplays: (displays: DockDisplays) => call<ArcConfig>("set_dock_displays", { displays }),
  setDockReserveSpace: (enabled: boolean) =>
    call<ArcConfig>("set_dock_reserve_space", { enabled }),
  getAutostart: () => call<boolean>("get_autostart"),
  setAutostart: (enabled: boolean) => call<boolean>("set_autostart", { enabled }),
  getSystemStatus: () => call<SystemStatus>("get_system_status"),
  systemSetVolume: (percent: number) => call<void>("system_set_volume", { percent }),
  systemSetMuted: (muted: boolean) => call<void>("system_set_muted", { muted }),
  openSystemSurface: (surface: SystemSurface) => call<void>("open_system_surface", { surface }),
  getWidgets: () => call<WidgetsSnapshot>("get_widgets"),
  widgetCommand: (instance: string, command: WidgetCommand) =>
    call<void>("widget_command", { instance, command }),
  setWidgetEnabled: (widget: string, enabled: boolean) =>
    call<ArcConfig>("set_widget_enabled", { widget, enabled }),
  setWidgetSize: (instance: string, size: WidgetSize) =>
    call<ArcConfig>("set_widget_size", { instance, size }),
  setWidgetSetting: (instance: string, key: string, value: string) =>
    call<ArcConfig>("set_widget_setting", { instance, key, value }),
  log: (level: LogLevel, message: string) =>
    call<void>("log_from_frontend", { level, message }).catch(() => {
      // Logging must never throw into callers.
    }),
  onConfigChanged: (handler: (config: ArcConfig) => void): Promise<UnlistenFn> =>
    listen<ArcConfig>(Events.configChanged, (event) => handler(event.payload)),
  onTaskbarDelta: (handler: (delta: TaskbarDelta) => void): Promise<UnlistenFn> =>
    listen<TaskbarDelta>(Events.taskbarDelta, (event) => handler(event.payload)),
  onGuardStatus: (handler: (status: GuardStatus) => void): Promise<UnlistenFn> =>
    listen<GuardStatus>(Events.guardStatus, (event) => handler(event.payload)),
  onSystemStatus: (handler: (status: SystemStatus) => void): Promise<UnlistenFn> =>
    listen<SystemStatus>(Events.systemStatus, (event) => handler(event.payload)),
  onWidgetData: (handler: (data: WidgetData) => void): Promise<UnlistenFn> =>
    listen<WidgetData>(Events.widgetData, (event) => handler(event.payload)),
  onWidgetInstances: (handler: (instances: WidgetInstance[]) => void): Promise<UnlistenFn> =>
    listen<WidgetInstance[]>(Events.widgetInstances, (event) => handler(event.payload)),
  /** Only for the preview window and the Docks (`emit_to` their labels). */
  onPreviewContent: (handler: (content: PreviewContent) => void): Promise<UnlistenFn> =>
    getCurrentWebviewWindow().listen<PreviewContent>(Events.previewContent, (event) =>
      handler(event.payload),
    ),
  onPreviewHidden: (handler: () => void): Promise<UnlistenFn> =>
    getCurrentWebviewWindow().listen(Events.previewHidden, () => handler()),
  /** Only for the Dock window itself (`emit_to` its label). */
  onDockVisibility: (handler: (visible: boolean) => void): Promise<UnlistenFn> =>
    getCurrentWebviewWindow().listen<boolean>(Events.dockVisibility, (event) =>
      handler(event.payload),
    ),
};

/** Forwards uncaught frontend errors to the ARC log file. */
export function forwardErrorsToLog(): void {
  window.addEventListener("error", (event) => {
    void arc.log("error", `${event.message} at ${event.filename}:${event.lineno}`);
  });
  window.addEventListener("unhandledrejection", (event) => {
    void arc.log("error", `unhandled rejection: ${String(event.reason)}`);
  });
}
