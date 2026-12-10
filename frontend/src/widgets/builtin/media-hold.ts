/**
 * Bridges the gap a player leaves while it switches tracks. For a moment
 * Windows reports the session as "changing" (sometimes with an empty title),
 * which on its own would hide the Music widget and show it again. A playable
 * session shows at once; a gap keeps the last one on screen for `holdMs`, and
 * only a gap that lasts longer hides it.
 */
import type { MediaSession } from "@contracts/MediaSession";
import { mediaVisible } from "./format";

/** How long the last track stays while the player is between tracks. */
export const MEDIA_HOLD_MS = 1500;

export interface MediaHold {
  /** The latest session from the provider (undefined: none or failed). */
  push(session: MediaSession | undefined): void;
  /** The session on screen now, if any. */
  shown(): MediaSession | undefined;
  destroy(): void;
}

export function mediaHold(
  onChange: (shown: MediaSession | undefined) => void,
  holdMs: number = MEDIA_HOLD_MS,
): MediaHold {
  let current: MediaSession | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const cancel = (): void => {
    if (timer !== undefined) clearTimeout(timer);
    timer = undefined;
  };

  return {
    push(session) {
      if (mediaVisible(session)) {
        cancel();
        current = session;
        onChange(current);
        return;
      }
      if (current === undefined || timer !== undefined) return;
      timer = setTimeout(() => {
        timer = undefined;
        current = undefined;
        onChange(undefined);
      }, holdMs);
    },
    shown: () => current,
    destroy: cancel,
  };
}

/** True when the track itself changed (not just play/pause or buttons). */
export function trackChanged(before: MediaSession | undefined, after: MediaSession | undefined): boolean {
  if (!before || !after) return false;
  return before.title !== after.title || before.artist !== after.artist;
}
