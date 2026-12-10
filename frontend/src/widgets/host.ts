/**
 * Widget Host: mounts compact views for the configured instances and feeds
 * them provider data. It is the error boundary (ARCHITECTURE §8.3): a view
 * that throws is unmounted and marked failed; other widgets and the Dock
 * keep working. Invalid messages never reach a widget.
 *
 * Generic over the element type so the logic runs in tests without a DOM.
 */
import type { WidgetCommand } from "@contracts/WidgetCommand";
import type { WidgetData } from "@contracts/WidgetData";
import type { WidgetInstance } from "@contracts/WidgetInstance";
import type { WidgetManifest } from "@contracts/WidgetManifest";
import type { WidgetProviderId } from "@contracts/WidgetProviderId";
import { type CompactView, type WidgetContext, type WidgetDefinition, isValidData } from "./sdk";

export interface HostEnv<E> {
  /** Creates the element a compact view mounts into (not yet placed). */
  createSlot(instance: WidgetInstance): E;
  /** Sizes the slot for the instance (its width in Dock cells). */
  sizeSlot?(slot: E, instance: WidgetInstance): void;
  /** Puts the slots in this order and removes all others. */
  place(slots: readonly E[]): void;
  /** Shows that the widget failed (the view is gone). */
  markFailed(slot: E, instance: WidgetInstance): void;
  log(level: "warn" | "error", message: string): void;
  command(instance: string, command: WidgetCommand): Promise<void>;
  layout(change: () => void): void;
  tooltip(el: HTMLElement): void;
  tooltipChanged(el: HTMLElement): void;
}

interface Mounted<E> {
  instance: WidgetInstance;
  slot: E;
  view: CompactView | null;
  failed: boolean;
}

const same = (a: WidgetInstance, b: WidgetInstance): boolean =>
  a.widget === b.widget && a.size === b.size && JSON.stringify(a.settings) === JSON.stringify(b.settings);

export class WidgetHost<E> {
  private catalog = new Map<string, WidgetManifest>();
  private mounted = new Map<string, Mounted<E>>();
  private latest = new Map<WidgetProviderId, WidgetData>();

  constructor(
    private readonly definitions: ReadonlyMap<string, WidgetDefinition<E>>,
    private readonly env: HostEnv<E>,
  ) {}

  setCatalog(manifests: readonly WidgetManifest[]): void {
    this.catalog = new Map(manifests.map((m) => [m.id, m]));
  }

  /** Instance ids currently mounted, in no particular order (tests). */
  get instanceIds(): string[] {
    return [...this.mounted.keys()];
  }

  isFailed(instance: string): boolean {
    return this.mounted.get(instance)?.failed ?? false;
  }

  /** Applies the configured instances: mount, unmount, reconfigure, reorder. */
  setInstances(instances: readonly WidgetInstance[]): void {
    const wanted = new Set(instances.map((i) => i.id));
    for (const [id, m] of this.mounted) {
      const next = instances.find((i) => i.id === id);
      if (!wanted.has(id) || (next && next.widget !== m.instance.widget)) {
        this.unmount(m);
        this.mounted.delete(id);
      }
    }
    const order: E[] = [];
    for (const instance of instances) {
      let m = this.mounted.get(instance.id);
      if (!m) {
        m = this.mount(instance) ?? undefined;
        if (!m) continue;
        this.mounted.set(instance.id, m);
      } else if (!same(m.instance, instance)) {
        m.instance = instance;
        if (m.failed) {
          // A changed configuration gets a fresh start.
          this.unmount(m);
          const fresh = this.mount(instance);
          if (!fresh) {
            this.mounted.delete(instance.id);
            continue;
          }
          m = fresh;
          this.mounted.set(instance.id, m);
        } else {
          const current = m;
          // One layout pass: the slot and the view change size together.
          this.env.layout(() => {
            this.env.sizeSlot?.(current.slot, instance);
            this.guard(current, "configure", () => current.view?.configure?.(instance));
          });
        }
      }
      order.push(m.slot);
    }
    this.env.place(order);
  }

  /** A message from ARC Core (`arc://widgets/data`). */
  onData(data: unknown): void {
    if (!isValidData(data)) {
      this.env.log("warn", `widget data rejected: ${safeJson(data)}`);
      return;
    }
    this.latest.set(data.provider, data);
    for (const m of this.mounted.values()) {
      if (this.providerOf(m.instance) === data.provider) {
        this.guard(m, "update", () => m.view?.update?.(data));
      }
    }
  }

  /**
   * Data from a snapshot: older than what events may already have
   * delivered, so it applies only where nothing newer is known.
   */
  onSnapshotData(data: readonly unknown[]): void {
    for (const d of data) {
      if (!isValidData(d)) continue;
      const known = this.latest.get(d.provider);
      if (!known || d.rev > known.rev) this.onData(d);
    }
  }

  private providerOf(instance: WidgetInstance): WidgetProviderId | undefined {
    return this.catalog.get(instance.widget)?.provider;
  }

  private mount(instance: WidgetInstance): Mounted<E> | null {
    const manifest = this.catalog.get(instance.widget);
    const definition = this.definitions.get(instance.widget);
    if (!manifest || !definition) {
      this.env.log("warn", `no presentation for widget ${instance.widget}; skipped`);
      return null;
    }
    const slot = this.env.createSlot(instance);
    this.env.sizeSlot?.(slot, instance);
    const m: Mounted<E> = { instance, slot, view: null, failed: false };
    const ctx: WidgetContext = {
      instance,
      manifest,
      command: (command) => this.env.command(instance.id, command),
      layout: (change) => this.env.layout(change),
      tooltip: (el) => this.env.tooltip(el),
      tooltipChanged: (el) => this.env.tooltipChanged(el),
    };
    this.guard(m, "mount", () => {
      m.view = definition.mountCompact(slot, ctx);
    });
    const provider = manifest.provider;
    const data = provider ? this.latest.get(provider) : undefined;
    if (data) this.guard(m, "update", () => m.view?.update?.(data));
    return m;
  }

  private unmount(m: Mounted<E>): void {
    const view = m.view;
    m.view = null;
    if (view?.destroy) {
      try {
        view.destroy();
      } catch (e) {
        this.env.log("error", `widget ${m.instance.id} failed in destroy: ${String(e)}`);
      }
    }
  }

  /** Runs widget code; a throw unmounts the view and marks the slot failed. */
  private guard(m: Mounted<E>, phase: string, run: () => void): void {
    if (m.failed) return;
    try {
      run();
    } catch (e) {
      m.failed = true;
      this.env.log("error", `widget ${m.instance.id} (${m.instance.widget}) failed in ${phase}: ${String(e)}`);
      this.unmount(m);
      try {
        this.env.markFailed(m.slot, m.instance);
      } catch {
        // The boundary itself must not throw.
      }
    }
  }
}

function safeJson(value: unknown): string {
  try {
    return JSON.stringify(value).slice(0, 200);
  } catch {
    return String(value);
  }
}
