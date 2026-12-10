/** Pure helpers of the ARC Quick panels (ADR-0016). */
import type { NetworkState } from "@contracts/NetworkState";
import type { WifiNetwork } from "@contracts/WifiNetwork";

/** Signal bars (0–4) for a Wi‑Fi signal quality of 0–100. */
export function signalBars(signal: number): number {
  if (signal >= 80) return 4;
  if (signal >= 55) return 3;
  if (signal >= 30) return 2;
  if (signal > 0) return 1;
  return 0;
}

/** The second line of a network row. */
export function networkDetail(network: WifiNetwork, joining: boolean): string {
  if (joining) return "Подключение…";
  if (network.connected) return network.secured ? "Подключено, защищённая" : "Подключено, открытая";
  if (!network.supported) return "Корпоративная сеть — через параметры Windows";
  if (network.known) return "Сохранена";
  return network.secured ? "Защищённая" : "Открытая";
}

/** What clicking "Подключиться" on a network needs first. */
export type JoinNeed = "nothing" | "password" | "settings";

export function joinNeed(network: WifiNetwork): JoinNeed {
  if (!network.supported) return "settings";
  if (network.known || !network.secured) return "nothing";
  return "password";
}

/** A WPA personal key: 8–63 characters, or 64 hex digits (as ARC Core checks). */
export function validPassword(password: string): boolean {
  const length = [...password].length;
  return (length >= 8 && length <= 63) || (length === 64 && /^[0-9a-f]+$/i.test(password));
}

/** The status line under the Wi‑Fi/Bluetooth/airplane tiles. */
export function connectionLine(state: NetworkState): string {
  const c = state.connection;
  if (state.airplane === true) return "Режим «в самолёте» включён";
  if (c.connectivity === "none") return "Нет подключения";
  const connected = state.networks.find((n) => n.connected);
  const kind = c.kind === "wifi" ? (connected?.ssid ?? "Wi‑Fi") : c.kind === "ethernet" ? "Ethernet" : "Сеть";
  return c.connectivity === "internet" ? `${kind} · есть интернет` : `${kind} · без интернета`;
}

/** Percent for a 0–100 slider value from an input element. */
export function clampPercent(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(100, Math.max(0, Math.round(value)));
}

/** Speaker glyph level for a volume. */
export function speakerLevel(percent: number, muted: boolean): 0 | 1 | 2 | 3 {
  if (muted || percent === 0) return 0;
  if (percent < 34) return 1;
  if (percent < 67) return 2;
  return 3;
}
