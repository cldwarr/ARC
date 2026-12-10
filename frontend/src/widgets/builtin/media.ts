/**
 * ARC Music widget: what plays now, with play/pause and next.
 * Data: the `media` provider (Windows media sessions, events).
 *
 * Sizes (E14): 1×1 play/pause, 2×1 adds next, 3×1 adds the title and
 * artist. While nothing plays it shows a quiet note, or hides (setting).
 */
import type { MediaSession } from "@contracts/MediaSession";
import type { WidgetData } from "@contracts/WidgetData";
import type { WidgetInstance } from "@contracts/WidgetInstance";
import { h } from "../../components/dom";
import type { CompactView, WidgetContext, WidgetDefinition } from "../sdk";
import { mountMediaExpanded } from "./expanded";
import { mediaLabel, mediaTitle, mediaVisible } from "./format";
import { glyph } from "./glyphs";
import { mediaHold, trackChanged } from "./media-hold";

function iconButton(label: string): HTMLButtonElement {
  return h("button", { class: "widget-button", type: "button", "aria-label": label, "data-tooltip": label });
}

const IDLE_TEXT = "Ничего не играет";

export const mediaWidget: WidgetDefinition = {
  id: "arc.media",
  mountExpanded: mountMediaExpanded,
  mountCompact(root: HTMLElement, ctx: WidgetContext): CompactView {
    const title = h("span", { class: "widget-value media-title" });
    const artist = h("span", { class: "widget-label media-artist" });
    const text = h("div", { class: "widget-lines media-text" }, title, artist);
    const idle = h("span", { class: "media-idle", "aria-hidden": "true" }, glyph.note());
    const playPause = iconButton("Воспроизвести");
    const next = iconButton("Следующий трек");
    next.append(glyph.next());
    const box = h("div", { class: "widget-tile widget-media" }, idle, text, playPause, next);
    root.append(box);
    root.hidden = true;
    for (const el of [text, playPause, next]) ctx.tooltip(el);
    ctx.tooltip(idle);

    let session: MediaSession | undefined;
    let instance = ctx.instance;
    let previous: MediaSession | undefined;
    const hold = mediaHold((shown) => {
      session = shown;
      render();
    });

    /** The new track's name rises in (E5 spring); off with reduced motion. */
    const swap = (): void => {
      text.classList.remove("is-swapping");
      void text.offsetWidth;
      text.classList.add("is-swapping");
    };
    text.addEventListener("animationend", () => text.classList.remove("is-swapping"));

    const send = (button: HTMLButtonElement, kind: "mediaPlayPause" | "mediaNext"): void => {
      ctx.command({ kind }).catch(() => {
        button.classList.remove("is-failed");
        void button.offsetWidth;
        button.classList.add("is-failed");
      });
    };

    const renderPlayPause = (playing: boolean): void => {
      const label = playing ? "Пауза" : "Воспроизвести";
      playPause.replaceChildren(playing ? glyph.pause() : glyph.play());
      playPause.setAttribute("aria-label", label);
      playPause.dataset["tooltip"] = label;
      ctx.tooltipChanged(playPause);
    };

    const render = (): void => {
      const playing = mediaVisible(session);
      const size = instance.size;
      const showIdle = !playing && instance.settings["whenIdle"] !== "hide";
      const nextTitle = session && playing ? mediaTitle(session) : IDLE_TEXT;
      const nextArtist =
        session && playing ? (session.title.trim() ? session.artist : (session.sourceName ?? "")) : "";
      const change = (): void => {
        root.hidden = !playing && !showIdle;
        box.dataset["size"] = size;
        box.dataset["idle"] = String(!playing);
        idle.hidden = playing;
        text.hidden = size !== "l";
        playPause.hidden = !playing;
        next.hidden = !playing || size === "s";
        title.textContent = nextTitle;
        artist.textContent = nextArtist;
      };
      const textChanged = title.textContent !== nextTitle || artist.textContent !== nextArtist;
      const hiddenChanged = root.hidden !== (!playing && !showIdle);
      // Through layout, so the Dock glides when the widget shows or hides.
      if (hiddenChanged || box.dataset["size"] !== size || textChanged) ctx.layout(change);
      else change();
      if (!session || !playing) {
        previous = undefined;
        idle.dataset["tooltip"] = `Музыка: ${IDLE_TEXT.toLowerCase()}`;
        idle.setAttribute("aria-label", idle.dataset["tooltip"]);
        ctx.tooltipChanged(idle);
        return;
      }
      if (trackChanged(previous, session) && !text.hidden) swap();
      previous = session;
      const label = mediaLabel(session);
      text.dataset["tooltip"] = label;
      text.setAttribute("aria-label", label);
      ctx.tooltipChanged(text);
      renderPlayPause(session.playback === "playing");
      // 1×1 and 2×1 show no title: the button says what plays.
      if (size !== "l") {
        const what = `${session.playback === "playing" ? "Пауза" : "Воспроизвести"} · ${label}`;
        playPause.dataset["tooltip"] = what;
        ctx.tooltipChanged(playPause);
      }
      playPause.disabled = !session.canPlayPause;
      next.disabled = !session.canNext;
    };

    playPause.addEventListener("click", () => {
      if (!session) return;
      // Optimistic: the provider confirms (or corrects) a moment later.
      renderPlayPause(session.playback !== "playing");
      send(playPause, "mediaPlayPause");
    });
    next.addEventListener("click", () => send(next, "mediaNext"));

    render();

    return {
      update(data: WidgetData) {
        if (data.health.state === "failed") hold.push(undefined);
        else if (data.payload?.kind === "media") hold.push(data.payload.session);
      },
      configure(next: WidgetInstance) {
        instance = next;
        render();
      },
      destroy() {
        hold.destroy();
      },
    };
  },
};
