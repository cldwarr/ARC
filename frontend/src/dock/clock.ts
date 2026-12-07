/** Clock helpers. The Dock clock redraws once per minute, aligned to the minute. */

export function msUntilNextMinute(now: Date): number {
  const elapsed = now.getSeconds() * 1000 + now.getMilliseconds();
  // +50 ms so the tick lands safely after the boundary.
  return 60_000 - elapsed + 50;
}

export interface ClockText {
  time: string;
  date: string;
  full: string;
}

export function formatClock(now: Date, locale?: string): ClockText {
  return {
    time: new Intl.DateTimeFormat(locale, { hour: "2-digit", minute: "2-digit" }).format(now),
    date: new Intl.DateTimeFormat(locale, { day: "numeric", month: "short" }).format(now),
    full: new Intl.DateTimeFormat(locale, {
      weekday: "long",
      day: "numeric",
      month: "long",
      year: "numeric",
    }).format(now),
  };
}

/**
 * Calls `render` now and at every minute boundary. A fresh timeout is
 * scheduled each tick, so sleep/resume or clock changes self-correct.
 * Returns a function that stops the clock.
 */
export function startClock(render: (now: Date) => void): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const tick = (): void => {
    const now = new Date();
    render(now);
    timer = setTimeout(tick, msUntilNextMinute(now));
  };
  tick();
  return () => clearTimeout(timer);
}
