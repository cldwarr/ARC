/**
 * Typed bridge to ARC Core (ADR-0003). The rest of the frontend never calls
 * `invoke` or `listen` directly, and never sees untyped payloads.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview, type DragDropEvent } from "@tauri-apps/api/webview";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import type { AppInfo } from "@contracts/AppInfo";
import type { ArcConfig } from "@contracts/ArcConfig";
import type { DockDisplays } from "@contracts/DockDisplays";
import type { DockLayout } from "@contracts/DockLayout";
import type { DockMagnify } from "@contracts/DockMagnify";
import type { DockState } from "@contracts/DockState";
import type { GuardStatus } from "@contracts/GuardStatus";
import type { IpcError } from "@contracts/IpcError";
import type { TaskbarDelta } from "@contracts/TaskbarDelta";
import type { TaskbarSnapshot } from "@contracts/TaskbarSnapshot";
import type { LogLevel } from "@contracts/LogLevel";
import type { PanelRequest } from "@contracts/PanelRequest";
import type { PanelSize } from "@contracts/PanelSize";
import type { PanelState } from "@contracts/PanelState";
import type { NetworkState } from "@contracts/NetworkState";
import type { RadioSwitch } from "@contracts/RadioSwitch";
import type { SettingsPage } from "@contracts/SettingsPage";
import type { SoundState } from "@contracts/SoundState";
import type { WifiJoin } from "@contracts/WifiJoin";
import type { PreviewContent } from "@contracts/PreviewContent";
import type { PreviewLayout } from "@contracts/PreviewLayout";
import type { PreviewRequest } from "@contracts/PreviewRequest";
import type { ReplacementLevel } from "@contracts/ReplacementLevel";
import type { SystemStatus } from "@contracts/SystemStatus";
import type { SystemSurface } from "@contracts/SystemSurface";
import type { ThemePreference } from "@contracts/ThemePreference";
import type { TrayClickKind } from "@contracts/TrayClickKind";
import type { TrayConfig } from "@contracts/TrayConfig";
import type { TrayState } from "@contracts/TrayState";
import type { WidgetCommand } from "@contracts/WidgetCommand";
import type { WidgetData } from "@contracts/WidgetData";
import type { WidgetDrag } from "@contracts/WidgetDrag";
import type { WidgetDragPhase } from "@contracts/WidgetDragPhase";
import type { WidgetInstance } from "@contracts/WidgetInstance";
import type { WidgetSize } from "@contracts/WidgetSize";
import type { WidgetsSnapshot } from "@contracts/WidgetsSnapshot";

/** Mirrors `arc_contracts::events`. */
export const Events = {
  configChanged: "arc://config/changed",
  taskbarDelta: "arc://taskbar/delta",
  guardStatus: "arc://guard/status",
  systemStatus: "arc://system/status",
  trayState: "arc://tray/state",
  dockVisibility: "arc://dock/visibility",
  widgetData: "arc://widgets/data",
  widgetInstances: "arc://widgets/instances",
  previewContent: "arc://preview/content",
  previewHidden: "arc://preview/hidden",
  panelState: "arc://panel/state",
  panelsOpen: "arc://panels/open",
  widgetDrag: "arc://widgets/drag",
  studioNavigate: "arc://studio/navigate",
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
  panelToggle: (request: PanelRequest) => call<void>("panel_toggle", { request }),
  panelSetSize: (size: PanelSize) => call<void>("panel_set_size", { size }),
  panelSetPinned: (pinned: boolean) => call<void>("panel_set_pinned", { pinned }),
  panelClose: () => call<void>("panel_close"),
  /** Dock: a click outside the parts that open panels closes unpinned panels. */
  panelsDismiss: () => call<void>("panels_dismiss"),
  panelHidden: () => call<void>("panel_hidden"),
  // ARC Quick (ADR-0016): only the quick panel windows.
  quickSound: () => call<SoundState>("quick_sound"),
  quickSetVolume: (percent: number) => call<void>("quick_set_volume", { percent }),
  quickSetMuted: (muted: boolean) => call<void>("quick_set_muted", { muted }),
  quickSetOutput: (id: string) => call<void>("quick_set_output", { id }),
  quickSetAppVolume: (pid: number, change: { percent?: number; muted?: boolean }) =>
    call<void>("quick_set_app_volume", { pid, percent: change.percent ?? null, muted: change.muted ?? null }),
  quickNetwork: (scan: boolean) => call<NetworkState>("quick_network", { scan }),
  quickWifiJoin: (ssid: string, password: string | null) => call<WifiJoin>("quick_wifi_join", { ssid, password }),
  quickWifiDisconnect: () => call<void>("quick_wifi_disconnect"),
  quickWifiForget: (ssid: string) => call<void>("quick_wifi_forget", { ssid }),
  quickSetRadio: (radio: RadioSwitch, on: boolean) => call<void>("quick_set_radio", { radio, on }),
  quickOpenSettings: (page: SettingsPage) => call<void>("quick_open_settings", { page }),
  // ARC Tray, variant B (ADR-0017).
  trayState: () => call<TrayState>("tray_state"),
  trayClick: (id: string, kind: TrayClickKind) => call<void>("tray_click", { id, kind }),
  setTrayConfig: (tray: TrayConfig) => call<ArcConfig>("set_tray_config", { tray }),
  /** Studio: the first-run guide was finished or skipped (E19). */
  setOnboarded: (done: boolean) => call<ArcConfig>("set_onboarded", { done }),
  taskbarPin: (key: string) => call<ArcConfig>("taskbar_pin", { key }),
  dockUnpin: (id: string) => call<ArcConfig>("dock_unpin", { id }),
  dockReorderPins: (ids: string[]) => call<ArcConfig>("dock_reorder_pins", { ids }),
  /** Pins dropped files (.exe, .lnk, .url) at `index` among the pins. */
  dockPinPaths: (paths: string[], index: number | null) =>
    call<ArcConfig>("dock_pin_paths", { paths, index }),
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
  setDockMagnify: (magnify: DockMagnify) => call<ArcConfig>("set_dock_magnify", { magnify }),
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
  widgetAdd: (widget: string, index: number | null, size: WidgetSize | null) =>
    call<ArcConfig>("widget_add", { widget, index, size }),
  widgetMove: (instance: string, index: number) =>
    call<ArcConfig>("widget_move", { instance, index }),
  widgetRemove: (instance: string) => call<ArcConfig>("widget_remove", { instance }),
  /** Only ARC Studio: a gallery drag; ARC Core reads the cursor for the Docks. */
  widgetDrag: (widget: string, size: WidgetSize, phase: WidgetDragPhase) =>
    call<void>("widget_drag", { widget, size, phase }),
  /** Only ARC Dock: opens ARC Studio, on `page` if given. */
  openStudio: (page: string | null) => call<void>("open_studio", { page }),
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
  onTrayState: (handler: (state: TrayState) => void): Promise<UnlistenFn> =>
    listen<TrayState>(Events.trayState, (event) => handler(event.payload)),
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
  /** Only for a panel window (`emit_to` its label). */
  onPanelState: (handler: (state: PanelState) => void): Promise<UnlistenFn> =>
    getCurrentWebviewWindow().listen<PanelState>(Events.panelState, (event) =>
      handler(event.payload),
    ),
  /** Only for the Docks: instance ids whose panel is open. */
  onPanelsOpen: (handler: (instances: string[]) => void): Promise<UnlistenFn> =>
    getCurrentWebviewWindow().listen<string[]>(Events.panelsOpen, (event) =>
      handler(event.payload),
    ),
  /**
   * Files dragged over this window from Explorer. Positions are physical
   * pixels relative to the window's client area.
   */
  onFileDrop: (handler: (event: DragDropEvent) => void): Promise<UnlistenFn> =>
    getCurrentWebview().onDragDropEvent((event) => handler(event.payload)),
  /** Only for ARC Studio: show this page. */
  onStudioNavigate: (handler: (page: string) => void): Promise<UnlistenFn> =>
    getCurrentWebviewWindow().listen<string>(Events.studioNavigate, (event) => handler(event.payload)),
  /** Only for the Docks: a widget dragged from ARC Studio. */
  onWidgetDrag: (handler: (drag: WidgetDrag) => void): Promise<UnlistenFn> =>
    getCurrentWebviewWindow().listen<WidgetDrag>(Events.widgetDrag, (event) =>
      handler(event.payload),
    ),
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
