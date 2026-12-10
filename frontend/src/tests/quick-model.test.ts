import { describe, expect, it } from "vitest";
import type { WifiNetwork } from "@contracts/WifiNetwork";
import {
  clampPercent,
  connectionLine,
  joinNeed,
  networkDetail,
  signalBars,
  speakerLevel,
  validPassword,
} from "../panels/quick-model";

const net = (over: Partial<WifiNetwork> = {}): WifiNetwork => ({
  ssid: "Home",
  signal: 70,
  secured: true,
  known: false,
  connected: false,
  supported: true,
  ...over,
});

describe("ARC Quick model", () => {
  it("maps signal to bars", () => {
    expect([0, 10, 40, 60, 95].map(signalBars)).toEqual([0, 1, 2, 3, 4]);
  });

  it("knows what joining needs", () => {
    expect(joinNeed(net())).toBe("password");
    expect(joinNeed(net({ known: true }))).toBe("nothing");
    expect(joinNeed(net({ secured: false }))).toBe("nothing");
    expect(joinNeed(net({ supported: false }))).toBe("settings");
  });

  it("describes networks", () => {
    expect(networkDetail(net({ connected: true }), false)).toBe("Подключено, защищённая");
    expect(networkDetail(net({ known: true }), false)).toBe("Сохранена");
    expect(networkDetail(net(), true)).toBe("Подключение…");
  });

  it("validates WPA keys like ARC Core", () => {
    expect(validPassword("short")).toBe(false);
    expect(validPassword("eight888")).toBe(true);
    expect(validPassword("ab".repeat(32))).toBe(true);
    expect(validPassword("z".repeat(64))).toBe(false);
  });

  it("summarises the connection", () => {
    const base = { wifiPresent: true, locationDenied: false, networks: [net({ connected: true })] };
    expect(connectionLine({ ...base, connection: { connectivity: "internet", kind: "wifi" } })).toBe(
      "Home · есть интернет",
    );
    expect(connectionLine({ ...base, connection: { connectivity: "local", kind: "ethernet" } })).toBe(
      "Ethernet · без интернета",
    );
    expect(connectionLine({ ...base, airplane: true, connection: { connectivity: "none" } })).toBe(
      "Режим «в самолёте» включён",
    );
  });

  it("clamps percents and picks speaker levels", () => {
    expect(clampPercent(140)).toBe(100);
    expect(clampPercent(Number.NaN)).toBe(0);
    expect(speakerLevel(50, true)).toBe(0);
    expect(speakerLevel(20, false)).toBe(1);
    expect(speakerLevel(90, false)).toBe(3);
  });
});
