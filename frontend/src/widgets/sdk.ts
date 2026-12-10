/**
 * ARC Widgets SDK v1 — frontend side (ARCHITECTURE §8, ADR-0011).
 *
 * A widget is a manifest (Rust, `arc-widgets`) plus presentations here. The
 * host mounts a compact view into an element it owns and feeds it data from
 * the widget's provider. A widget can reach ARC Core only through
 * `ctx.command`, which ARC Core checks against the manifest's permissions.
 */
import type { WidgetCommand } from "@contracts/WidgetCommand";
import type { WidgetData } from "@contracts/WidgetData";
import type { WidgetInstance } from "@contracts/WidgetInstance";
import type { WidgetManifest } from "@contracts/WidgetManifest";
import type { WidgetPayload } from "@contracts/WidgetPayload";
import type { WidgetProviderId } from "@contracts/WidgetProviderId";

export const SDK_VERSION = "1.0";

export interface WidgetContext {
  readonly instance: WidgetInstance;
  readonly manifest: WidgetManifest;
  /** Asks ARC Core to act; rejected without the matching permission. */
  command(command: WidgetCommand): Promise<void>;
  /**
   * Runs `change` (showing, hiding or resizing the view) so that the Dock
   * moves its other items smoothly and updates its window.
   */
  layout(change: () => void): void;
  /** Shows the element's `data-tooltip` text on hover, like Dock items. */
  tooltip(el: HTMLElement): void;
  /** Refreshes the tooltip if it is open on `el` (text changed). */
  tooltipChanged(el: HTMLElement): void;
}

export interface CompactView {
  /** Data or health of the widget's provider. */
  update?(data: WidgetData): void;
  /** The instance's size or settings changed. */
  configure?(instance: WidgetInstance): void;
  destroy?(): void;
}

/**
 * What an Expanded view (ARC Panel, ADR-0013) gets. The panel window owns
 * the chrome (title, pin, close); the view fills the body. It shares the
 * compact view's data and formatting, never its DOM.
 */
export interface ExpandedContext {
  readonly instance: WidgetInstance;
  readonly manifest: WidgetManifest;
  command(command: WidgetCommand): Promise<void>;
}

/** Same life cycle as a compact view. */
export type ExpandedView = CompactView;

export interface WidgetDefinition<E = HTMLElement> {
  /** The manifest id this presentation belongs to. */
  readonly id: string;
  mountCompact(root: E, ctx: WidgetContext): CompactView;
  /** Present when the manifest lists the `expanded` presentation. */
  mountExpanded?(root: HTMLElement, ctx: ExpandedContext): ExpandedView;
}

/** The payload kind each provider publishes. */
const PAYLOAD_KIND: Record<WidgetProviderId, WidgetPayload["kind"]> = {
  systemMetrics: "systemMetrics",
  media: "media",
};

const finite = (v: unknown): boolean => typeof v === "number" && Number.isFinite(v);
const text = (v: unknown): boolean => typeof v === "string";

/**
 * Checks a message from ARC Core before any widget sees it: known provider,
 * matching payload kind, and the fields widgets rely on.
 */
export function isValidData(data: unknown): data is WidgetData {
  if (typeof data !== "object" || data === null) return false;
  const d = data as Partial<WidgetData>;
  if (typeof d.provider !== "string" || !(d.provider in PAYLOAD_KIND)) return false;
  if (!finite(d.rev) || typeof d.health !== "object" || d.health === null) return false;
  if (!["running", "paused", "restarting", "failed"].includes(d.health.state)) return false;
  const p = d.payload;
  if (p === undefined) return true;
  if (typeof p !== "object" || p === null || p.kind !== PAYLOAD_KIND[d.provider]) return false;
  if (p.kind === "systemMetrics") {
    return [p.cpuPercent, p.memoryPercent, p.memoryUsedMb, p.memoryTotalMb].every(finite) &&
      (p.gpuPercent === undefined || finite(p.gpuPercent));
  }
  const s = p.session;
  return (
    s === undefined ||
    (typeof s === "object" &&
      s !== null &&
      text(s.title) &&
      text(s.artist) &&
      text(s.sourceApp) &&
      text(s.playback))
  );
}
