import type { ThemePreference } from "@contracts/ThemePreference";

export type ResolvedTheme = "light" | "dark";

/** A concrete colour set (E16): ARC's light and dark, or a named theme. */
export type Palette = Exclude<ThemePreference, "system">;

/** Light or dark base of each palette (ThemePreference::is_dark in Rust). */
const BASE: Record<Palette, ResolvedTheme> = {
  light: "light",
  dark: "dark",
  beige: "light",
  frost: "light",
  graphite: "dark",
  oled: "dark",
  dusk: "dark",
};

/** Pure: the colour set to render for a preference and the OS state. */
export function resolvePalette(preference: ThemePreference, systemPrefersDark: boolean): Palette {
  if (preference === "system") return systemPrefersDark ? "dark" : "light";
  return preference;
}

/** Pure: light or dark, for a preference and the OS state. */
export function resolveTheme(preference: ThemePreference, systemPrefersDark: boolean): ResolvedTheme {
  return BASE[resolvePalette(preference, systemPrefersDark)];
}

/** Light or dark base of a palette. */
export function baseOf(palette: Palette): ResolvedTheme {
  return BASE[palette];
}

/** Puts a palette on `el` (`data-theme` + `data-palette`, see tokens.css). */
export function paintPalette(el: HTMLElement, palette: Palette): void {
  el.dataset["theme"] = BASE[palette];
  el.dataset["palette"] = palette;
}

function canCrossFade(root: HTMLElement): boolean {
  return (
    typeof document.startViewTransition === "function" &&
    root.dataset["reduceMotion"] !== "true" &&
    !window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

const darkQuery = (): MediaQueryList => window.matchMedia("(prefers-color-scheme: dark)");

/**
 * Applies the theme to <html data-theme data-palette> and keeps following the
 * OS while the preference is "system". Returns a function that stops following.
 */
export function applyTheme(preference: ThemePreference, root: HTMLElement = document.documentElement): () => void {
  const query = darkQuery();
  const render = (): void => {
    const next = resolvePalette(preference, query.matches);
    if (root.dataset["palette"] === next) return;
    const paint = (): void => paintPalette(root, next);
    // A change of theme cross-fades (E16); the first paint and reduced
    // motion switch at once.
    if (root.dataset["palette"] && root === document.documentElement && canCrossFade(root)) {
      document.startViewTransition(paint);
    } else {
      paint();
    }
  };
  render();
  if (preference !== "system") return () => {};
  query.addEventListener("change", render);
  return () => query.removeEventListener("change", render);
}

export function applyReducedMotion(enabled: boolean, root: HTMLElement = document.documentElement): void {
  root.dataset["reduceMotion"] = String(enabled);
}
