/**
 * ARC Studio → Widgets (E14): a gallery of widgets with live previews, and
 * the widgets now in ARC Dock.
 *
 * A widget is added by dragging its gallery card onto the Dock: ARC Core
 * follows the cursor and the Dock opens a gap where the widget will land
 * (`widget_drag`). The «Добавить» button does the same without a mouse.
 */
import type { ArcConfig } from "@contracts/ArcConfig";
import type { WidgetData } from "@contracts/WidgetData";
import type { WidgetDragPhase } from "@contracts/WidgetDragPhase";
import type { WidgetInstance } from "@contracts/WidgetInstance";
import type { WidgetInstanceConfig } from "@contracts/WidgetInstanceConfig";
import type { WidgetManifest } from "@contracts/WidgetManifest";
import type { WidgetSettingSpec } from "@contracts/WidgetSettingSpec";
import type { WidgetSize } from "@contracts/WidgetSize";
import { h } from "../components/dom";
import { builtinWidgets } from "../widgets/builtin";
import type { CompactView } from "../widgets/sdk";
import { widgetAnchor } from "./nav";

export interface WidgetActions {
  /** Adds at the end of the Dock's widgets (keyboard alternative to dragging). */
  add: (widget: string, size: WidgetSize) => void;
  remove: (instance: string) => void;
  size: (instance: string, size: WidgetSize) => void;
  setting: (instance: string, key: string, value: string) => void;
  drag: (widget: string, size: WidgetSize, phase: WidgetDragPhase) => void;
}

export const SIZE_OPTIONS: ReadonlyArray<{ value: WidgetSize; label: string; hint: string }> = [
  { value: "s", label: "1×1", hint: "одна ячейка Dock" },
  { value: "m", label: "2×1", hint: "две ячейки Dock" },
  { value: "l", label: "3×1", hint: "три ячейки Dock" },
];

/** What the previews show: a believable moment, not live data. */
const SAMPLE: readonly WidgetData[] = [
  {
    provider: "systemMetrics",
    rev: 0,
    health: { state: "running" },
    payload: {
      kind: "systemMetrics",
      cpuPercent: 23,
      memoryPercent: 58,
      memoryUsedMb: 9500,
      memoryTotalMb: 16384,
      gpuPercent: 12,
    },
  },
  {
    provider: "media",
    rev: 0,
    health: { state: "running" },
    payload: {
      kind: "media",
      session: {
        title: "Название трека",
        artist: "Исполнитель",
        sourceApp: "",
        playback: "paused",
        canPlayPause: true,
        canNext: true,
        canPrevious: true,
      },
    },
  },
];

/** Previews mounted by the last render; destroyed before the next one. */
let previews: CompactView[] = [];
/** The size picked in each gallery card, kept across re-renders. */
const pickedSize = new Map<string, WidgetSize>();

export interface Preview {
  slot: HTMLElement;
  resize(size: WidgetSize): void;
}

/**
 * The widget's real compact view, inert, fed sample data. Views go to
 * `sink` so their owner destroys them (the gallery's by default).
 */
export function mountPreview(manifest: WidgetManifest, size: WidgetSize, sink: CompactView[] = previews): Preview {
  const slot = h("div", {
    class: "widget",
    "data-widget": manifest.id,
    "data-size": size,
    "aria-hidden": "true",
  });
  slot.inert = true;
  const definition = builtinWidgets.get(manifest.id);
  let instance: WidgetInstance = { id: `preview-${manifest.id}`, widget: manifest.id, size, settings: {} };
  for (const spec of manifest.settings) instance.settings[spec.key] = spec.default;
  let view: CompactView | null = null;
  try {
    view =
      definition?.mountCompact(slot, {
        instance,
        manifest,
        command: () => Promise.resolve(),
        layout: (change) => change(),
        tooltip: () => undefined,
        tooltipChanged: () => undefined,
      }) ?? null;
    for (const data of SAMPLE) if (data.provider === manifest.provider) view?.update?.(data);
  } catch {
    slot.replaceChildren(h("span", { class: "widget-failed" }, "!"));
  }
  if (view) sink.push(view);
  return {
    slot,
    resize(next) {
      instance = { ...instance, size: next };
      slot.dataset["size"] = next;
      try {
        view?.configure?.(instance);
      } catch {
        // A preview never breaks the page.
      }
    },
  };
}

/** Radio chips that update themselves (the gallery's size picker). */
function sizeChips(
  labelledBy: string,
  sizes: readonly WidgetSize[],
  selected: WidgetSize,
  onPick: (size: WidgetSize) => void,
): HTMLElement {
  const group = h("div", { class: "chips", role: "radiogroup", "aria-labelledby": labelledBy });
  const options = SIZE_OPTIONS.filter((o) => sizes.includes(o.value));
  for (const option of options) {
    const chip = h(
      "button",
      {
        class: "chip",
        type: "button",
        role: "radio",
        "aria-checked": String(option.value === selected),
        "aria-label": `${option.label}, ${option.hint}`,
        title: option.hint,
      },
      option.label,
    );
    chip.addEventListener("click", () => {
      for (const other of group.children) other.setAttribute("aria-checked", String(other === chip));
      onPick(option.value);
    });
    group.append(chip);
  }
  return group;
}

/** Colour of a widget's dot: by catalogue order, four hues (E13). */
export function dotIndex(catalog: readonly WidgetManifest[] | null, widget: string): number {
  const i = (catalog ?? []).findIndex((m) => m.id === widget);
  return (i < 0 ? 0 : i % 4) + 1;
}

const DRAG_THRESHOLD_PX = 6;

/**
 * Lets the card be dragged out of Studio onto the Dock. While dragging, a
 * copy of the preview follows the pointer inside Studio, and ARC Core tells
 * the Docks where the cursor is (at most once a frame).
 */
function bindCardDrag(
  card: HTMLElement,
  preview: HTMLElement,
  widget: string,
  size: () => WidgetSize,
  act: WidgetActions,
): void {
  card.addEventListener("pointerdown", (down) => {
    if (down.button !== 0) return;
    if (down.target instanceof Element && down.target.closest("button, input, select, label")) return;
    const startX = down.clientX;
    const startY = down.clientY;
    let ghost: HTMLElement | null = null;
    let frame = 0;
    let sentSize: WidgetSize = size();

    const send = (phase: WidgetDragPhase): void => act.drag(widget, sentSize, phase);
    const follow = (x: number, y: number): void => {
      if (!ghost) return;
      ghost.style.translate = `${x - ghost.offsetWidth / 2}px ${y - ghost.offsetHeight / 2}px`;
    };
    const move = (event: PointerEvent): void => {
      if (event.pointerId !== down.pointerId) return;
      if (!ghost) {
        if (Math.hypot(event.clientX - startX, event.clientY - startY) < DRAG_THRESHOLD_PX) return;
        card.setPointerCapture(event.pointerId);
        card.classList.add("is-lifted");
        document.documentElement.classList.add("is-dragging-widget");
        sentSize = size();
        ghost = h("div", { class: "drag-ghost", "aria-hidden": "true" }, preview.cloneNode(true));
        document.body.append(ghost);
      }
      follow(event.clientX, event.clientY);
      if (!frame) {
        frame = requestAnimationFrame(() => {
          frame = 0;
          send("move");
        });
      }
    };
    const end = (phase: WidgetDragPhase) => (event: PointerEvent | KeyboardEvent): void => {
      if (event instanceof PointerEvent && event.pointerId !== down.pointerId) return;
      if (event instanceof KeyboardEvent && event.key !== "Escape") return;
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("keydown", escape);
      cancelAnimationFrame(frame);
      if (!ghost) return;
      ghost.remove();
      ghost = null;
      card.classList.remove("is-lifted");
      document.documentElement.classList.remove("is-dragging-widget");
      send(phase);
    };
    const up = end("drop");
    const cancel = end("cancel");
    const escape = end("cancel");
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("keydown", escape);
  });
}

function galleryCard(
  manifest: WidgetManifest,
  catalog: readonly WidgetManifest[],
  count: number,
  act: WidgetActions,
): HTMLElement {
  const titleId = widgetAnchor(manifest.id);
  const sizes = SIZE_OPTIONS.map((o) => o.value).filter((s) => manifest.sizes.includes(s));
  const initial = pickedSize.get(manifest.id) ?? manifest.defaultSize;
  let size: WidgetSize = sizes.includes(initial) ? initial : manifest.defaultSize;
  const preview = mountPreview(manifest, size);
  const stage = h("div", { class: "gallery-stage" }, preview.slot);
  const card = h(
    "section",
    { class: "card gallery-card", "data-widget": manifest.id, "aria-labelledby": titleId },
    stage,
    h(
      "div",
      { class: "widget-head" },
      h("span", { class: `dot dot-${dotIndex(catalog, manifest.id)}`, "aria-hidden": "true" }),
      h("h2", { class: "card-title", id: titleId }, manifest.name),
      count > 0 ? h("span", { class: "tag" }, count > 1 ? `В Dock · ${count}` : "В Dock") : null,
    ),
    h("p", { class: "card-note" }, manifest.description),
    h(
      "div",
      { class: "gallery-foot" },
      sizes.length > 1
        ? sizeChips(titleId, sizes, size, (next) => {
            size = next;
            pickedSize.set(manifest.id, next);
            preview.resize(next);
          })
        : null,
      (() => {
        const add = h("button", { class: "button button-secondary", type: "button" }, "Добавить");
        add.setAttribute("aria-label", `Добавить «${manifest.name}» в ARC Dock`);
        add.addEventListener("click", () => act.add(manifest.id, size));
        return add;
      })(),
    ),
    h("p", { class: "drag-hint" }, "Перетащите карточку на Dock — он покажет, куда встанет виджет"),
  );
  bindCardDrag(card, preview.slot, manifest.id, () => size, act);
  return card;
}

/** A select or text field for one widget setting; commits on change. */
function settingField(instance: WidgetInstanceConfig, spec: WidgetSettingSpec, act: WidgetActions): HTMLElement {
  const id = `widget-${instance.id}-${spec.key}`;
  const value = instance.settings?.[spec.key] ?? spec.default;
  let control: HTMLInputElement | HTMLSelectElement;
  if (spec.kind.kind === "choice") {
    const select = h("select", { class: "field", id });
    for (const option of spec.kind.options) {
      select.append(h("option", { value: option.value, selected: option.value === value }, option.label));
    }
    control = select;
  } else {
    control = h("input", {
      class: "field",
      id,
      type: "text",
      value,
      maxlength: String(spec.kind.maxLen),
      placeholder: "По названию пояса",
    });
  }
  control.addEventListener("change", () => act.setting(instance.id, spec.key, control.value));
  return h("label", { class: "field-row", for: id }, h("span", { class: "field-label" }, spec.label), control);
}

function instanceRow(
  instance: WidgetInstanceConfig,
  manifest: WidgetManifest,
  catalog: readonly WidgetManifest[],
  act: WidgetActions,
): HTMLElement {
  const titleId = `placed-${instance.id.replace(/[^a-zA-Z0-9_-]/g, "-")}`;
  const sizes = SIZE_OPTIONS.map((o) => o.value).filter((s) => manifest.sizes.includes(s));
  const remove = h("button", { class: "button button-secondary", type: "button" }, "Убрать");
  remove.setAttribute("aria-label", `Убрать «${manifest.name}» из ARC Dock`);
  remove.addEventListener("click", () => act.remove(instance.id));
  return h(
    "li",
    { class: "placed-row", "aria-labelledby": titleId },
    h(
      "div",
      { class: "widget-head" },
      h("span", { class: `dot dot-${dotIndex(catalog, manifest.id)}`, "aria-hidden": "true" }),
      h("h3", { class: "setting-title", id: titleId }, manifest.name),
      remove,
    ),
    sizes.length > 1
      ? sizeChips(titleId, sizes, instance.size ?? manifest.defaultSize, (size) => act.size(instance.id, size))
      : null,
    ...manifest.settings.map((spec) => settingField(instance, spec, act)),
  );
}

export function widgetsPage(
  config: ArcConfig,
  catalog: readonly WidgetManifest[] | null,
  act: WidgetActions,
): HTMLElement[] {
  for (const view of previews) {
    try {
      view.destroy?.();
    } catch {
      // Ignore: the preview is going away.
    }
  }
  previews = [];
  if (catalog === null) {
    return [h("p", { class: "notice notice-warn" }, "Не удалось загрузить список виджетов.")];
  }
  const byId = new Map(catalog.map((m) => [m.id, m]));
  const placed = config.widgets.filter((w) => byId.has(w.widget));
  const gallery = catalog.map((m) =>
    galleryCard(m, catalog, config.widgets.filter((w) => w.widget === m.id).length, act),
  );
  const list =
    placed.length > 0
      ? h(
          "ol",
          { class: "placed-list" },
          ...placed.map((w) => instanceRow(w, byId.get(w.widget) as WidgetManifest, catalog, act)),
        )
      : h("p", { class: "card-note" }, "Пока ни одного: перетащите виджет из галереи на Dock.");
  return [
    h(
      "p",
      { class: "page-note" },
      "Перетащите виджет на ARC Dock — там откроется место, куда он встанет. В Dock виджеты двигаются перетаскиванием, а правая кнопка мыши открывает их размер и настройки.",
    ),
    h("div", { class: "card-grid gallery-grid" }, ...gallery),
    h(
      "section",
      { class: "card placed-card", "aria-labelledby": "placed-title" },
      h("h2", { class: "card-title", id: "placed-title" }, `В Dock сейчас${placed.length ? ` · ${placed.length}` : ""}`),
      list,
    ),
  ];
}
