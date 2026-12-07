/**
 * ARC Music widget: what plays now, with play/pause and next. Hidden while
 * nothing plays. Data: the `media` provider (Windows media sessions, events).
 */
import type { MediaSession } from "@contracts/MediaSession";
import type { WidgetData } from "@contracts/WidgetData";
import type { WidgetInstance } from "@contracts/WidgetInstance";
import { h } from "../../components/dom";
import type { CompactView, WidgetContext, WidgetDefinition } from "../sdk";
import { mediaLabel, mediaTitle, mediaVisible } from "./format";
import { glyph } from "./glyphs";

function iconButton(label: string): HTMLButtonElement {
  return h("button", { class: "widget-button", type: "button", "aria-label": label, "data-tooltip": label });
}

export const mediaWidget: WidgetDefinition = {
  id: "arc.media",
  mountCompact(root: HTMLElement, ctx: WidgetContext): CompactView {
    const title = h("span", { class: "widget-value media-title" });
    const artist = h("span", { class: "widget-label media-artist" });
    const text = h("div", { class: "widget-lines media-text" }, title, artist);
    const playPause = iconButton("Воспроизвести");
    const next = iconButton("Следующий трек");
    next.append(glyph.next());
    const box = h("div", { class: "widget-media" }, text, playPause, next);
    root.append(box);
    root.hidden = true;
    for (const el of [text, playPause, next]) ctx.tooltip(el);

    let session: MediaSession | undefined;
    let size = ctx.instance.size;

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
      const visible = mediaVisible(session);
      const change = (): void => {
        root.hidden = !visible;
        text.hidden = size === "s";
        next.hidden = size === "s";
      };
      if (root.hidden === visible || text.hidden !== (size === "s")) ctx.layout(change);
      else change();
      if (!session || !visible) return;
      title.textContent = mediaTitle(session);
      artist.textContent = session.title.trim() ? session.artist : (session.sourceName ?? "");
      const label = mediaLabel(session);
      text.dataset["tooltip"] = label;
      text.setAttribute("aria-label", label);
      ctx.tooltipChanged(text);
      renderPlayPause(session.playback === "playing");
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

    return {
      update(data: WidgetData) {
        if (data.payload?.kind === "media") session = data.payload.session;
        if (data.health.state === "failed") session = undefined;
        render();
      },
      configure(instance: WidgetInstance) {
        size = instance.size;
        render();
      },
    };
  },
};
