/**
 * ARC Quick: the sound panel (ADR-0016). Master volume, the playback
 * device and the per-app mixer. Rows update in place (no re-render while a
 * slider is held), so it stays smooth while apps start and stop playing.
 */
import type { AudioApp } from "@contracts/AudioApp";
import type { AudioDevice } from "@contracts/AudioDevice";
import type { SoundState } from "@contracts/SoundState";
import type { VolumeStatus } from "@contracts/VolumeStatus";
import { h } from "../components/dom";
import { arc } from "../services/ipc";
import { quickGlyph } from "./quick-glyphs";
import { speakerLevel } from "./quick-model";
import { type QuickView, failFlash, settingsLink, slider, type Slider } from "./quick-ui";

/** Mixer refresh while open: apps start and stop playing. */
const REFRESH_MS = 1500;

export function soundView(): QuickView {
  const muteButton = h("button", { class: "quick-icon-button", type: "button" });
  const master = slider("Общая громкость", (percent) => {
    void arc.quickSetVolume(percent).catch(() => failFlash(master.el));
    if (volume?.muted) void arc.quickSetMuted(false).catch(() => undefined);
    renderMaster({ percent, muted: false });
  });
  const masterValue = h("span", { class: "quick-value" });
  const masterRow = h("div", { class: "quick-row quick-master" }, muteButton, master.el, masterValue);

  const deviceTitle = h("h2", { class: "quick-section-title" }, "Вывод звука");
  const deviceList = h("div", { class: "quick-list", role: "radiogroup", "aria-label": "Вывод звука" });
  const appsTitle = h("h2", { class: "quick-section-title" }, "Приложения");
  const appList = h("div", { class: "quick-list quick-apps" });
  const appsEmpty = h("p", { class: "panel-note quick-row" }, "Сейчас ни одно приложение не выводит звук.");
  const footer = settingsLink("Параметры звука", "sound");

  const el = h("div", { class: "quick quick-sound" }, masterRow, deviceTitle, deviceList, appsTitle, appList, appsEmpty, footer);

  let volume: VolumeStatus | undefined;
  let devices: AudioDevice[] = [];
  const appRows = new Map<number, { row: HTMLElement; slider: Slider; mute: HTMLButtonElement; value: HTMLElement; name: HTMLElement }>();
  let timer: ReturnType<typeof setInterval> | undefined;
  let open = false;

  function renderMaster(next: VolumeStatus | undefined): void {
    volume = next;
    masterRow.hidden = !next;
    if (!next) return;
    muteButton.replaceChildren(quickGlyph.speaker(speakerLevel(next.percent, next.muted)));
    muteButton.setAttribute("aria-label", next.muted ? "Включить звук" : "Выключить звук");
    muteButton.setAttribute("aria-pressed", String(next.muted));
    master.set(next.percent, next.muted);
    masterValue.textContent = `${next.percent}`;
  }

  muteButton.addEventListener("click", () => {
    if (!volume) return;
    const muted = !volume.muted;
    renderMaster({ ...volume, muted });
    void arc.quickSetMuted(muted).catch(() => failFlash(muteButton));
  });

  function renderDevices(next: AudioDevice[]): void {
    const same =
      next.length === devices.length &&
      next.every((d, i) => d.id === devices[i]?.id && d.isDefault === devices[i]?.isDefault && d.name === devices[i]?.name);
    devices = next;
    deviceTitle.hidden = deviceList.hidden = next.length === 0;
    if (same) return;
    deviceList.replaceChildren(
      ...next.map((device) => {
        const row = h(
          "button",
          {
            class: "quick-choice",
            type: "button",
            role: "radio",
            "aria-checked": String(device.isDefault),
          },
          h("span", { class: "quick-choice-icon" }, quickGlyph.device()),
          h("span", { class: "quick-choice-name" }, device.name),
          h("span", { class: "quick-check" }, quickGlyph.check()),
        );
        row.addEventListener("click", () => {
          if (device.isDefault) return;
          // Optimistic: the check moves at once; the next read confirms it.
          for (const other of deviceList.children) other.setAttribute("aria-checked", String(other === row));
          void arc
            .quickSetOutput(device.id)
            .then(() => refresh())
            .catch(() => {
              failFlash(row);
              void refresh();
            });
        });
        return row;
      }),
    );
  }

  function appRow(app: AudioApp): { row: HTMLElement; slider: Slider; mute: HTMLButtonElement; value: HTMLElement; name: HTMLElement } {
    const icon = app.icon
      ? h("img", { class: "quick-app-icon", src: app.icon, alt: "", draggable: "false" })
      : h("span", { class: "quick-app-icon is-glyph" }, app.pid === 0 ? quickGlyph.speaker(2) : quickGlyph.app());
    if (icon instanceof HTMLImageElement) {
      icon.addEventListener("error", () => icon.replaceWith(h("span", { class: "quick-app-icon is-glyph" }, quickGlyph.app())));
    }
    const name = h("span", { class: "quick-app-name" }, app.name);
    const value = h("span", { class: "quick-value" });
    const mute = h("button", { class: "quick-icon-button is-small", type: "button" });
    const s = slider(`Громкость: ${app.name}`, (percent) => {
      value.textContent = `${percent}`;
      void arc.quickSetAppVolume(app.pid, { percent }).catch(() => failFlash(row));
    });
    const row = h(
      "div",
      { class: "quick-row quick-app" },
      icon,
      h("span", { class: "quick-app-main" }, h("span", { class: "quick-app-head" }, name, value), s.el),
      mute,
    );
    mute.addEventListener("click", () => {
      const muted = mute.getAttribute("aria-pressed") !== "true";
      setAppMuted(entry, muted, Number(s.input.value));
      void arc.quickSetAppVolume(app.pid, { muted }).catch(() => failFlash(row));
    });
    const entry = { row, slider: s, mute, value, name };
    return entry;
  }

  function setAppMuted(entry: { mute: HTMLButtonElement; slider: Slider; row: HTMLElement }, muted: boolean, percent: number): void {
    entry.mute.replaceChildren(quickGlyph.speaker(speakerLevel(percent, muted)));
    entry.mute.setAttribute("aria-pressed", String(muted));
    entry.mute.setAttribute("aria-label", muted ? "Включить звук приложения" : "Выключить звук приложения");
    entry.slider.set(percent, muted);
    entry.row.classList.toggle("is-muted", muted);
  }

  function renderApps(apps: AudioApp[]): void {
    appsTitle.hidden = false;
    appsEmpty.hidden = apps.length > 0;
    const seen = new Set<number>();
    apps.forEach((app, index) => {
      seen.add(app.pid);
      let entry = appRows.get(app.pid);
      if (!entry) {
        entry = appRow(app);
        appRows.set(app.pid, entry);
        if (open) entry.row.classList.add("is-entering");
      }
      entry.name.textContent = app.name;
      entry.row.classList.toggle("is-active", app.active);
      if (!entry.slider.held()) {
        entry.value.textContent = `${app.percent}`;
        setAppMuted(entry, app.muted, app.percent);
      }
      // Keep the order without moving rows that are already in place.
      if (appList.children[index] !== entry.row) appList.insertBefore(entry.row, appList.children[index] ?? null);
    });
    for (const [pid, entry] of appRows) {
      if (seen.has(pid)) continue;
      appRows.delete(pid);
      entry.row.classList.add("is-leaving");
      entry.row.addEventListener("animationend", () => entry.row.remove(), { once: true });
      // Reduced motion: no animation, so remove now.
      if (getComputedStyle(entry.row).animationName === "none") entry.row.remove();
    }
  }

  function render(state: SoundState): void {
    if (!master.held()) renderMaster(state.volume);
    renderDevices(state.devices);
    renderApps(state.apps);
  }

  async function refresh(): Promise<void> {
    try {
      render(await arc.quickSound());
    } catch (error) {
      void arc.log("warn", `quick sound: ${String(error)}`);
    }
  }

  void arc.onSystemStatus((status) => {
    if (!master.held()) renderMaster(status.volume);
  });

  return {
    title: "Звук",
    el,
    ready: refresh(),
    open() {
      open = true;
      void refresh();
      clearInterval(timer);
      timer = setInterval(() => void refresh(), REFRESH_MS);
    },
    close() {
      open = false;
      clearInterval(timer);
      timer = undefined;
    },
  };
}
