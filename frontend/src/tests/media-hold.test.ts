import type { MediaSession } from "@contracts/MediaSession";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mediaHold, trackChanged } from "../widgets/builtin/media-hold";

function track(title: string, playback: MediaSession["playback"] = "playing"): MediaSession {
  return {
    title,
    artist: "Artist",
    sourceApp: "Spotify.exe",
    playback,
    canPlayPause: true,
    canNext: true,
    canPrevious: true,
  };
}

describe("mediaHold", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("shows a playable session at once", () => {
    const seen: (string | undefined)[] = [];
    const hold = mediaHold((s) => seen.push(s?.title), 1000);
    hold.push(track("One"));
    expect(seen).toEqual(["One"]);
    expect(hold.shown()?.title).toBe("One");
  });

  it("keeps the last track through a track switch", () => {
    const seen: (string | undefined)[] = [];
    const hold = mediaHold((s) => seen.push(s?.title), 1000);
    hold.push(track("One"));
    hold.push(track("", "other")); // Windows: "changing", no title yet
    vi.advanceTimersByTime(400);
    hold.push(track("Two"));
    vi.advanceTimersByTime(5000);
    expect(seen).toEqual(["One", "Two"]);
  });

  it("hides once the gap outlasts the hold", () => {
    const seen: (string | undefined)[] = [];
    const hold = mediaHold((s) => seen.push(s?.title), 1000);
    hold.push(track("One"));
    hold.push(track("One", "stopped"));
    hold.push(undefined); // a second gap does not restart the hold
    vi.advanceTimersByTime(999);
    expect(seen).toEqual(["One"]);
    vi.advanceTimersByTime(1);
    expect(seen).toEqual(["One", undefined]);
    expect(hold.shown()).toBeUndefined();
  });

  it("does nothing for a gap while nothing is shown", () => {
    const onChange = vi.fn();
    const hold = mediaHold(onChange, 1000);
    hold.push(undefined);
    vi.advanceTimersByTime(5000);
    expect(onChange).not.toHaveBeenCalled();
  });

  it("stops the timer on destroy", () => {
    const onChange = vi.fn();
    const hold = mediaHold(onChange, 1000);
    hold.push(track("One"));
    hold.push(undefined);
    hold.destroy();
    vi.advanceTimersByTime(5000);
    expect(onChange).toHaveBeenCalledTimes(1);
  });
});

describe("trackChanged", () => {
  it("is true only for a different title or artist", () => {
    expect(trackChanged(track("One"), track("Two"))).toBe(true);
    expect(trackChanged(track("One"), track("One", "paused"))).toBe(false);
    expect(trackChanged(undefined, track("One"))).toBe(false);
  });
});
