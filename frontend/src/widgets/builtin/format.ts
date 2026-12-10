/** Text for the built-in widgets (Russian UI). Pure, so it is unit-tested. */
import type { MediaSession } from "@contracts/MediaSession";
import type { SystemMetrics } from "@contracts/SystemMetrics";
import type { WidgetManifest } from "@contracts/WidgetManifest";

const NBSP = " ";
const MINUS = "−";

/** `12 %` with a no-break space, as Russian typography wants. */
export function percent(value: number): string {
  return `${Math.round(Math.min(100, Math.max(0, value)))}${NBSP}%`;
}

/** `13,6 из 31,6 ГБ`. */
export function memoryAmount(usedMb: number, totalMb: number): string {
  const gb = (mb: number): string =>
    (mb / 1024).toLocaleString("ru-RU", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
  return `${gb(usedMb)} из ${gb(totalMb)}${NBSP}ГБ`;
}

export function metricsLabel(m: SystemMetrics): string {
  const parts = [
    `Процессор ${percent(m.cpuPercent)}`,
    `Память ${percent(m.memoryPercent)} (${memoryAmount(m.memoryUsedMb, m.memoryTotalMb)})`,
  ];
  if (m.gpuPercent !== undefined) parts.push(`Видеокарта ${percent(m.gpuPercent)}`);
  return parts.join(" · ");
}

/** Offset of `timeZone` from UTC at `date`, in minutes (east positive). */
export function zoneOffsetMinutes(date: Date, timeZone: string): number {
  const parts = new Intl.DateTimeFormat("en-US", {
    timeZone,
    hourCycle: "h23",
    year: "numeric",
    month: "numeric",
    day: "numeric",
    hour: "numeric",
    minute: "numeric",
  }).formatToParts(date);
  const get = (type: Intl.DateTimeFormatPartTypes): number =>
    Number(parts.find((p) => p.type === type)?.value ?? 0);
  const asUtc = Date.UTC(get("year"), get("month") - 1, get("day"), get("hour"), get("minute"));
  const whole = Math.floor(date.getTime() / 60_000) * 60_000;
  return Math.round((asUtc - whole) / 60_000);
}

/** `+3 ч`, `−5:30`, or `здесь` when the zone matches local time. */
export function offsetFromLocal(date: Date, timeZone: string): string {
  const diff = zoneOffsetMinutes(date, timeZone) + date.getTimezoneOffset();
  if (diff === 0) return "как здесь";
  const sign = diff > 0 ? "+" : MINUS;
  const abs = Math.abs(diff);
  const hours = Math.floor(abs / 60);
  const minutes = abs % 60;
  return minutes === 0 ? `${sign}${hours}${NBSP}ч` : `${sign}${hours}:${String(minutes).padStart(2, "0")}`;
}

export function zoneTime(date: Date, timeZone: string): string {
  return new Intl.DateTimeFormat("ru-RU", { timeZone, hour: "2-digit", minute: "2-digit" }).format(date);
}

export function zoneFull(date: Date, timeZone: string): string {
  return new Intl.DateTimeFormat("ru-RU", {
    timeZone,
    weekday: "long",
    day: "numeric",
    month: "long",
    hour: "2-digit",
    minute: "2-digit",
  }).format(date);
}

/** The user's label, else the zone's name from the manifest options. */
export function clockLabel(manifest: WidgetManifest, settings: Partial<Record<string, string>>): string {
  const label = settings["label"]?.trim();
  if (label) return label;
  const zone = settings["timeZone"] ?? "UTC";
  for (const spec of manifest.settings) {
    if (spec.key === "timeZone" && spec.kind.kind === "choice") {
      const option = spec.kind.options.find((o) => o.value === zone);
      if (option) return option.label;
    }
  }
  return zone;
}

/** Media is shown only while there is something to show. */
export function mediaVisible(session: MediaSession | undefined): session is MediaSession {
  return (
    session !== undefined &&
    (session.playback === "playing" || session.playback === "paused") &&
    (session.title.trim() !== "" || session.artist.trim() !== "")
  );
}

export function mediaTitle(s: MediaSession): string {
  return s.title.trim() || s.artist.trim();
}

export function mediaLabel(s: MediaSession): string {
  const title = s.title.trim();
  const artist = s.artist.trim();
  const what = title && artist ? `${title} — ${artist}` : title || artist;
  return s.sourceName ? `${what} · ${s.sourceName}` : what;
}

/** `понедельник, 8 декабря` in the zone. */
export function zoneDate(date: Date, timeZone: string): string {
  return new Intl.DateTimeFormat("ru-RU", { timeZone, weekday: "long", day: "numeric", month: "long" }).format(date);
}

/** `На 6 ч впереди вас`, `На 5:30 позади вас`, `Как у вас`. */
export function offsetSentence(date: Date, timeZone: string): string {
  const diff = zoneOffsetMinutes(date, timeZone) + date.getTimezoneOffset();
  if (diff === 0) return "Как у вас";
  const abs = Math.abs(diff);
  const hours = Math.floor(abs / 60);
  const minutes = abs % 60;
  const amount = minutes === 0 ? `${hours}${NBSP}ч` : `${hours}:${String(minutes).padStart(2, "0")}`;
  return `На ${amount} ${diff > 0 ? "впереди" : "позади"} вас`;
}

/** Dock cells a widget size takes: 1×1, 2×1, 3×1. */
export function cellsOf(size: "s" | "m" | "l"): number {
  return size === "l" ? 3 : size === "m" ? 2 : 1;
}

/**
 * Clock hand angles in degrees (0 = 12 o'clock, clockwise) for `date` in
 * `timeZone`. The hour hand moves with the minutes.
 */
export function handAngles(date: Date, timeZone: string): { hour: number; minute: number } {
  const utcMinutes = Math.floor(date.getTime() / 60_000);
  const local = (((utcMinutes + zoneOffsetMinutes(date, timeZone)) % 1440) + 1440) % 1440;
  const minute = local % 60;
  const hour = Math.floor(local / 60) % 12;
  return { hour: hour * 30 + minute * 0.5, minute: minute * 6 };
}

/** Stroke dash offset that fills `value` % of a ring of `circumference`. */
export function ringOffset(value: number, circumference: number): number {
  const clamped = Math.min(100, Math.max(0, value));
  return Math.round(circumference * (1 - clamped / 100) * 100) / 100;
}

/** A load value as a bare number for a small gauge: `42`, `—` without data. */
export function gaugeText(value: number | undefined): string {
  return value === undefined ? "—" : String(Math.round(Math.min(100, Math.max(0, value))));
}
