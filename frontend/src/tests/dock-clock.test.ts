import { afterEach, describe, expect, it, vi } from "vitest";
import { formatClock, msUntilNextMinute, startClock } from "../dock/clock";

describe("msUntilNextMinute", () => {
  it("waits until just after the next minute boundary", () => {
    expect(msUntilNextMinute(new Date(2026, 11, 7, 10, 30, 0, 0))).toBe(60_050);
    expect(msUntilNextMinute(new Date(2026, 11, 7, 10, 30, 59, 900))).toBe(150);
  });
});

describe("formatClock", () => {
  it("formats time, short date and a full date", () => {
    const text = formatClock(new Date(2026, 11, 7, 9, 5), "ru-RU");
    expect(text.time).toBe("09:05");
    expect(text.date).toMatch(/^7 дек/);
    expect(text.full).toContain("2026");
    expect(text.full).toContain("декабря");
  });
});

describe("startClock", () => {
  afterEach(() => vi.useRealTimers());

  it("renders immediately and then on each minute boundary", () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 11, 7, 10, 30, 30, 0));
    const ticks: number[] = [];
    const stop = startClock((now) => ticks.push(now.getMinutes()));
    expect(ticks).toEqual([30]);
    vi.advanceTimersByTime(30_100);
    expect(ticks).toEqual([30, 31]);
    vi.advanceTimersByTime(60_000);
    expect(ticks).toEqual([30, 31, 32]);
    stop();
    vi.advanceTimersByTime(120_000);
    expect(ticks).toHaveLength(3);
  });
});
