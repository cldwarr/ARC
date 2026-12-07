/** Presentations of the built-in widgets, by manifest id. */
import type { WidgetDefinition } from "../sdk";
import { clockWidget } from "./clock";
import { mediaWidget } from "./media";
import { systemMonitorWidget } from "./system-monitor";

export const builtinWidgets: ReadonlyMap<string, WidgetDefinition> = new Map(
  [clockWidget, systemMonitorWidget, mediaWidget].map((d) => [d.id, d]),
);
