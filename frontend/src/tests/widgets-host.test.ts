import { describe, expect, it } from "vitest";
import type { WidgetData } from "@contracts/WidgetData";
import type { WidgetInstance } from "@contracts/WidgetInstance";
import type { WidgetManifest } from "@contracts/WidgetManifest";
import { type HostEnv, WidgetHost } from "../widgets/host";
import { type CompactView, type WidgetDefinition, isValidData } from "../widgets/sdk";

interface FakeSlot {
  id: string;
  failed: boolean;
  size?: string;
}

function manifest(id: string, provider?: WidgetManifest["provider"]): WidgetManifest {
  const base: WidgetManifest = {
    id,
    sdk: "1.0",
    version: "0.1.0",
    name: id,
    description: "",
    publisher: "test",
    icon: "x",
    presentations: ["compact"],
    sizes: ["s", "m"],
    defaultSize: "s",
    permissions: [],
    update: { whenHidden: "pause" },
    settings: [],
    stateMaxBytes: 0,
  };
  return provider ? { ...base, provider } : base;
}

const instance = (id: string, widget: string, size: "s" | "m" = "s"): WidgetInstance => ({
  id,
  widget,
  size,
  settings: {},
});

const metrics = (rev: number, cpu: number): WidgetData => ({
  provider: "systemMetrics",
  rev,
  health: { state: "running" },
  payload: {
    kind: "systemMetrics",
    cpuPercent: cpu,
    memoryPercent: 40,
    memoryUsedMb: 1000,
    memoryTotalMb: 4000,
  },
});

function setup(definitions: WidgetDefinition<FakeSlot>[]) {
  const placed: FakeSlot[][] = [];
  const logs: string[] = [];
  const env: HostEnv<FakeSlot> = {
    createSlot: (i) => ({ id: i.id, failed: false }),
    sizeSlot: (slot, i) => {
      slot.size = i.size;
    },
    place: (slots) => placed.push([...slots]),
    markFailed: (slot) => {
      slot.failed = true;
    },
    log: (_level, message) => logs.push(message),
    command: () => Promise.resolve(),
    layout: (change) => change(),
    tooltip: () => undefined,
    tooltipChanged: () => undefined,
  };
  const host = new WidgetHost(new Map(definitions.map((d) => [d.id, d])), env);
  host.setCatalog([manifest("t.monitor", "systemMetrics"), manifest("t.bad", "systemMetrics"), manifest("t.plain")]);
  return { host, placed, logs };
}

/** Records what reaches the view. */
function recorder(id: string, seen: number[], destroyed: string[] = []): WidgetDefinition<FakeSlot> {
  return {
    id,
    mountCompact: (slot): CompactView => ({
      update: (d) => {
        if (d.payload?.kind === "systemMetrics") seen.push(d.payload.cpuPercent);
      },
      destroy: () => destroyed.push(slot.id),
    }),
  };
}

describe("WidgetHost", () => {
  it("sizes the slot on mount and when the size changes, in one layout pass", () => {
    const sizes: string[] = [];
    const sized: WidgetDefinition<FakeSlot> = {
      id: "t.plain",
      mountCompact: (slot) => ({ configure: (i) => sizes.push(`${slot.size ?? "?"}/${i.size}`) }),
    };
    const { host, placed } = setup([sized]);
    host.setInstances([instance("p", "t.plain", "s")]);
    expect(placed.at(-1)?.[0]?.size).toBe("s");
    host.setInstances([instance("p", "t.plain", "m")]);
    // The view is told after its slot already has the new size.
    expect(sizes).toEqual(["m/m"]);
    expect(placed.at(-1)?.[0]?.size).toBe("m");
  });

  it("mounts in order, replays the latest data, and unmounts removed widgets", () => {
    const seen: number[] = [];
    const destroyed: string[] = [];
    const { host, placed } = setup([recorder("t.monitor", seen, destroyed), recorder("t.plain", [])]);
    host.onData(metrics(1, 10));
    host.setInstances([instance("b", "t.plain"), instance("a", "t.monitor")]);
    expect(placed.at(-1)?.map((s) => s.id)).toEqual(["b", "a"]);
    expect(seen).toEqual([10]);
    host.onData(metrics(2, 20));
    expect(seen).toEqual([10, 20]);
    host.setInstances([instance("b", "t.plain")]);
    expect(destroyed).toEqual(["a"]);
    expect(host.instanceIds).toEqual(["b"]);
  });

  it("contains a widget that throws; the others keep receiving data", () => {
    const seen: number[] = [];
    const bad: WidgetDefinition<FakeSlot> = {
      id: "t.bad",
      mountCompact: () => ({
        update: () => {
          throw new Error("bug");
        },
      }),
    };
    const { host, logs } = setup([recorder("t.monitor", seen), bad]);
    host.setInstances([instance("bad", "t.bad"), instance("good", "t.monitor")]);
    expect(() => host.onData(metrics(1, 5))).not.toThrow();
    host.onData(metrics(2, 6));
    expect(host.isFailed("bad")).toBe(true);
    expect(host.isFailed("good")).toBe(false);
    expect(seen).toEqual([5, 6]);
    expect(logs.filter((l) => l.includes("failed in update"))).toHaveLength(1);
  });

  it("contains a throw during mount and retries after a configuration change", () => {
    let attempts = 0;
    const flaky: WidgetDefinition<FakeSlot> = {
      id: "t.bad",
      mountCompact: () => {
        attempts += 1;
        if (attempts === 1) throw new Error("first mount fails");
        return {};
      },
    };
    const { host } = setup([flaky]);
    host.setInstances([instance("x", "t.bad")]);
    expect(host.isFailed("x")).toBe(true);
    host.setInstances([instance("x", "t.bad", "m")]);
    expect(host.isFailed("x")).toBe(false);
    expect(attempts).toBe(2);
  });

  it("rejects invalid messages before widgets see them", () => {
    const seen: number[] = [];
    const { host, logs } = setup([recorder("t.monitor", seen)]);
    host.setInstances([instance("a", "t.monitor")]);
    host.onData({ provider: "systemMetrics", rev: 1, health: { state: "running" }, payload: { kind: "media" } });
    host.onData({ provider: "shell", rev: 1, health: { state: "running" } });
    host.onData({ ...metrics(1, 1), payload: { ...metrics(1, 1).payload, cpuPercent: "high" } });
    host.onData(null);
    expect(seen).toEqual([]);
    expect(logs).toHaveLength(4);
  });

  it("does not let an older snapshot overwrite newer event data", () => {
    const seen: number[] = [];
    const { host } = setup([recorder("t.monitor", seen)]);
    host.onData(metrics(5, 50));
    host.setInstances([instance("a", "t.monitor")]);
    host.onSnapshotData([metrics(4, 40)]);
    expect(seen).toEqual([50]);
    host.onSnapshotData([metrics(6, 60)]);
    expect(seen).toEqual([50, 60]);
  });

  it("skips widgets without a presentation", () => {
    const { host, logs } = setup([]);
    host.setInstances([instance("a", "t.monitor"), instance("z", "acme.unknown")]);
    expect(host.instanceIds).toEqual([]);
    expect(logs).toHaveLength(2);
  });
});

describe("isValidData", () => {
  it("accepts media with and without a session", () => {
    expect(
      isValidData({ provider: "media", rev: 1, health: { state: "paused" }, payload: { kind: "media" } }),
    ).toBe(true);
    expect(
      isValidData({
        provider: "media",
        rev: 2,
        health: { state: "running" },
        payload: {
          kind: "media",
          session: { title: "t", artist: "a", sourceApp: "x", playback: "playing" },
        },
      }),
    ).toBe(true);
    expect(
      isValidData({
        provider: "media",
        rev: 2,
        health: { state: "running" },
        payload: { kind: "media", session: { title: 1 } },
      }),
    ).toBe(false);
    expect(isValidData({ provider: "media", rev: 1, health: { state: "exploded" } })).toBe(false);
  });
});
