import { describe, expect, it } from "vitest";
import type { MediaSession } from "@contracts/MediaSession";
import type { WidgetManifest } from "@contracts/WidgetManifest";
import {
  zoneDate,
  offsetSentence,
  clockLabel,
  mediaLabel,
  mediaTitle,
  mediaVisible,
  memoryAmount,
  metricsLabel,
  percent,
  zoneOffsetMinutes,
  zoneTime,
} from "../widgets/builtin/format";

const NBSP = " ";

describe("system monitor text", () => {
  it("formats percent with a no-break space and clamps", () => {
    expect(percent(12.4)).toBe(`12${NBSP}%`);
    expect(percent(140)).toBe(`100${NBSP}%`);
    expect(percent(-3)).toBe(`0${NBSP}%`);
  });

  it("formats memory in GB with a decimal comma", () => {
    expect(memoryAmount(13926, 32373)).toBe(`13,6 из 31,6${NBSP}ГБ`);
  });

  it("mentions the GPU only when known", () => {
    const base = { cpuPercent: 5, memoryPercent: 40, memoryUsedMb: 1024, memoryTotalMb: 2048 };
    expect(metricsLabel(base)).not.toContain("Видеокарта");
    expect(metricsLabel({ ...base, gpuPercent: 7 })).toContain(`Видеокарта 7${NBSP}%`);
  });
});

describe("clock", () => {
  const at = new Date(Date.UTC(2026, 11, 8, 10, 30));

  it("computes zone offsets, including half hours and DST-free zones", () => {
    expect(zoneOffsetMinutes(at, "UTC")).toBe(0);
    expect(zoneOffsetMinutes(at, "Europe/Moscow")).toBe(180);
    expect(zoneOffsetMinutes(at, "Asia/Kolkata")).toBe(330);
    expect(zoneOffsetMinutes(at, "America/New_York")).toBe(-300);
  });

  it("shows the time in the zone", () => {
    expect(zoneTime(at, "Asia/Tokyo")).toBe("19:30");
  });

  it("labels with the user's text, else the option name", () => {
    const m = {
      settings: [
        {
          key: "timeZone",
          label: "Часовой пояс",
          kind: { kind: "choice", options: [{ value: "Asia/Tokyo", label: "Токио" }] },
          default: "UTC",
        },
      ],
    } as unknown as WidgetManifest;
    expect(clockLabel(m, { timeZone: "Asia/Tokyo" })).toBe("Токио");
    expect(clockLabel(m, { timeZone: "Asia/Tokyo", label: " Офис " })).toBe("Офис");
    expect(clockLabel(m, { timeZone: "Europe/Paris" })).toBe("Europe/Paris");
  });
});

describe("media text", () => {
  const session: MediaSession = {
    title: "blue trash bag",
    artist: "onda andar",
    sourceApp: "ru.yandex.desktop.music",
    sourceName: "Яндекс Музыка",
    playback: "playing",
    canPlayPause: true,
    canNext: true,
    canPrevious: true,
  };

  it("is visible only while playing or paused with something to show", () => {
    expect(mediaVisible(session)).toBe(true);
    expect(mediaVisible({ ...session, playback: "paused" })).toBe(true);
    expect(mediaVisible({ ...session, playback: "stopped" })).toBe(false);
    expect(mediaVisible({ ...session, title: " ", artist: "" })).toBe(false);
    expect(mediaVisible(undefined)).toBe(false);
  });

  it("builds titles and labels", () => {
    expect(mediaLabel(session)).toBe("blue trash bag — onda andar · Яндекс Музыка");
    expect(mediaTitle({ ...session, title: "" })).toBe("onda andar");
    const { sourceName: _, ...bare } = session;
    expect(mediaLabel({ ...bare, artist: "" })).toBe("blue trash bag");
  });
});

describe("clock panel text", () => {
  const moment = new Date(Date.UTC(2026, 11, 8, 12, 0));

  it("names the zone's date", () => {
    expect(zoneDate(moment, "UTC")).toBe("вторник, 8 декабря");
    expect(zoneDate(moment, "Pacific/Kiritimati")).toBe("среда, 9 декабря");
  });

  it("says how the zone differs from local time", () => {
    const local = Intl.DateTimeFormat().resolvedOptions().timeZone;
    expect(offsetSentence(moment, local)).toBe("Как у вас");
    expect(offsetSentence(moment, "Etc/GMT-14")).toMatch(/^На .+ впереди вас$/);
    expect(offsetSentence(moment, "Etc/GMT+12")).toMatch(/^На .+ позади вас$/);
  });
});
