import type { ThemePreference } from "@contracts/ThemePreference";

export type ResolvedTheme = "light" | "dark";

/** Pure: which theme to render for a preference and the OS state. */
export function resolveTheme(preference: ThemePreference, systemPrefersDark: boolean): ResolvedTheme {
  switch (preference) {
    case "light":
      return "light";
    case "dark":
      return "dark";
    case "system":
      return systemPrefersDark ? "dark" : "light";
  }
}

const darkQuery = (): MediaQueryList => window.matchMedia("(prefers-color-scheme: dark)");

/**
 * Applies the theme to <html data-theme> and keeps following the OS while
 * the preference is "system". Returns a function that stops following.
 */
export function applyTheme(preference: ThemePreference, root: HTMLElement = document.documentElement): () => void {
  const query = darkQuery();
  const render = (): void => {
    root.dataset["theme"] = resolveTheme(preference, query.matches);
  };
  render();
  if (preference !== "system") return () => {};
  query.addEventListener("change", render);
  return () => query.removeEventListener("change", render);
}

export function applyReducedMotion(enabled: boolean, root: HTMLElement = document.documentElement): void {
  root.dataset["reduceMotion"] = String(enabled);
}
