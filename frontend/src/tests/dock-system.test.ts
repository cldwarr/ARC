import { describe, expect, it } from "vitest";
import {
  batteryFill,
  batteryLabel,
  batteryLow,
  networkGlyph,
  networkLabel,
  volumeGlyph,
  volumeLabel,
  wheelVolume,
} from "../dock/system";

describe("volume", () => {
  it("picks a glyph by level and mute", () => {
    expect(volumeGlyph(undefined)).toBe("none");
    expect(volumeGlyph({ percent: 50, muted: true })).toBe("muted");
    expect(volumeGlyph({ percent: 0, muted: false })).toBe("muted");
    expect(volumeGlyph({ percent: 20, muted: false })).toBe("low");
    expect(volumeGlyph({ percent: 50, muted: false })).toBe("mid");
    expect(volumeGlyph({ percent: 90, muted: false })).toBe("high");
  });

  it("labels in Russian", () => {
    expect(volumeLabel({ percent: 40, muted: false })).toBe("Громкость: 40 %");
    expect(volumeLabel({ percent: 40, muted: true })).toContain("выключен");
    expect(volumeLabel(undefined)).toContain("Нет устройства");
  });

  it("moves 2 % per mouse wheel notch, clamped", () => {
    expect(wheelVolume(50, -100, 0)).toBe(52); // wheel up
    expect(wheelVolume(50, 100, 0)).toBe(48);
    expect(wheelVolume(50, -3, 1)).toBe(52); // line mode
    expect(wheelVolume(99, -300, 0)).toBe(100);
    expect(wheelVolume(1, 300, 0)).toBe(0);
    expect(wheelVolume(50, 0, 0)).toBe(50);
  });

  it("moves at least 1 % for small touchpad deltas", () => {
    expect(wheelVolume(50, -4, 0)).toBe(51);
    expect(wheelVolume(50, 4, 0)).toBe(49);
  });
});

describe("network", () => {
  it("picks a glyph", () => {
    expect(networkGlyph({ connectivity: "none" })).toBe("offline");
    expect(networkGlyph({ connectivity: "internet", kind: "wifi" })).toBe("wifi");
    expect(networkGlyph({ connectivity: "local", kind: "ethernet" })).toBe("ethernet");
    expect(networkGlyph({ connectivity: "internet", kind: "other" })).toBe("other");
    expect(networkGlyph({ connectivity: "internet" })).toBe("other");
  });

  it("labels connectivity", () => {
    expect(networkLabel({ connectivity: "none" })).toBe("Нет подключения к сети");
    expect(networkLabel({ connectivity: "internet", kind: "ethernet" })).toBe(
      "Ethernet: доступ к интернету",
    );
    expect(networkLabel({ connectivity: "local", kind: "wifi" })).toContain("нет доступа");
  });
});

describe("battery", () => {
  it("computes fill and low state", () => {
    expect(batteryFill({ percent: 55, charging: false, onAc: false })).toBeCloseTo(0.55);
    expect(batteryFill({ charging: false, onAc: true })).toBe(0);
    expect(batteryLow({ percent: 8, charging: false, onAc: false })).toBe(true);
    expect(batteryLow({ percent: 8, charging: true, onAc: true })).toBe(false);
    expect(batteryLow({ percent: 50, charging: false, onAc: false })).toBe(false);
  });

  it("labels charge state", () => {
    expect(batteryLabel({ percent: 80, charging: true, onAc: true })).toBe(
      "Батарея: 80 %, заряжается",
    );
    expect(batteryLabel({ percent: 100, charging: false, onAc: true })).toContain("от сети");
    expect(batteryLabel({ charging: false, onAc: false })).toContain("неизвестен");
  });
});
