/** Pure helpers of the panel page (ADR-0013). */

const LABEL_PREFIX = "panel-";

/** The widget instance a panel window shows: its label is `panel-<id>`. */
export function panelInstance(label: string): string {
  return label.startsWith(LABEL_PREFIX) ? label.slice(LABEL_PREFIX.length) : label;
}

/** Width class from E12: the Clock is narrower. */
export function panelWidthClass(widget: string): string {
  return widget === "arc.clock" ? "is-narrow" : "is-regular";
}
