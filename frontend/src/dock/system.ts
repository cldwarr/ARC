/**
 * ARC Tray (variant A): pure helpers for the Dock's system indicators.
 * Glyph choice, labels and wheel steps live here so they can be tested
 * without a DOM.
 */
import type { BatteryStatus } from "@contracts/BatteryStatus";
import type { NetworkStatus } from "@contracts/NetworkStatus";
import type { VolumeStatus } from "@contracts/VolumeStatus";

export type VolumeGlyph = "none" | "muted" | "low" | "mid" | "high";
export type NetworkGlyph = "offline" | "wifi" | "ethernet" | "other";

/** One wheel notch changes the volume by this much, like the Windows tray. */
export const VOLUME_WHEEL_STEP = 2;

export function volumeGlyph(volume: VolumeStatus | undefined): VolumeGlyph {
  if (!volume) return "none";
  if (volume.muted || volume.percent === 0) return "muted";
  if (volume.percent < 34) return "low";
  if (volume.percent < 67) return "mid";
  return "high";
}

export function volumeLabel(volume: VolumeStatus | undefined): string {
  if (!volume) return "Нет устройства воспроизведения";
  if (volume.muted) return `Звук выключен (${volume.percent} %)`;
  return `Громкость: ${volume.percent} %`;
}

/**
 * The volume after a wheel event. One notch is ±2 %; touchpads send many
 * small deltas, which still move by at least 1 %.
 */
export function wheelVolume(percent: number, deltaY: number, deltaMode: number): number {
  if (deltaY === 0) return percent;
  // deltaMode 0 = pixels (≈100 px per notch), 1 = lines (≈3 per notch).
  const notches = deltaMode === 0 ? deltaY / 100 : deltaMode === 1 ? deltaY / 3 : deltaY;
  let change = -notches * VOLUME_WHEEL_STEP;
  if (Math.abs(change) < 1) change = Math.sign(change);
  return Math.min(100, Math.max(0, Math.round(percent + change)));
}

export function networkGlyph(network: NetworkStatus): NetworkGlyph {
  if (network.connectivity === "none") return "offline";
  if (network.kind === "wifi") return "wifi";
  if (network.kind === "ethernet") return "ethernet";
  return "other";
}

export function networkLabel(network: NetworkStatus): string {
  if (network.connectivity === "none") return "Нет подключения к сети";
  const kind =
    network.kind === "wifi" ? "Wi‑Fi" : network.kind === "ethernet" ? "Ethernet" : "Сеть";
  return network.connectivity === "internet"
    ? `${kind}: доступ к интернету`
    : `${kind}: нет доступа к интернету`;
}

/** Battery fill, 0–1, for the glyph; unknown charge draws as empty. */
export function batteryFill(battery: BatteryStatus): number {
  return battery.percent === undefined ? 0 : Math.min(100, Math.max(0, battery.percent)) / 100;
}

export function batteryLow(battery: BatteryStatus): boolean {
  return !battery.onAc && battery.percent !== undefined && battery.percent <= 10;
}

export function batteryLabel(battery: BatteryStatus): string {
  const charge = battery.percent === undefined ? "заряд неизвестен" : `${battery.percent} %`;
  if (battery.charging) return `Батарея: ${charge}, заряжается`;
  if (battery.onAc) return `Батарея: ${charge}, от сети`;
  return `Батарея: ${charge}`;
}
