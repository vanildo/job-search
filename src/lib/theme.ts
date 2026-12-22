export type ThemeMode = "system" | "light" | "dark";

export const THEME_KEY = "theme";
export const MODES: ThemeMode[] = ["system", "light", "dark"];

export function readMode(): ThemeMode {
  const v = typeof localStorage !== "undefined" ? localStorage.getItem(THEME_KEY) : null;
  return v === "light" || v === "dark" ? v : "system";
}

/** The theme actually shown, resolving "system" through the OS preference. */
export function resolve(mode: ThemeMode): "light" | "dark" {
  if (mode !== "system") return mode;
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

export function apply(mode: ThemeMode) {
  document.documentElement.dataset.theme = resolve(mode);
  if (mode === "system") localStorage.removeItem(THEME_KEY);
  else localStorage.setItem(THEME_KEY, mode);
}

export function nextMode(mode: ThemeMode): ThemeMode {
  return MODES[(MODES.indexOf(mode) + 1) % MODES.length];
}
