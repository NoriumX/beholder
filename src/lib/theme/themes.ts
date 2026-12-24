import { isTauri } from "../tauri";
import type { UiConfig } from "./config-types";

export const THEMES = ["dark", "light"] as const;
export type ThemeName = (typeof THEMES)[number];

export const SYSTEM_THEME_MODE = "system";
export type ThemeMode = ThemeName | "system";

export const THEME_MODES = [SYSTEM_THEME_MODE, ...THEMES] as const;

export const ACCENTS = ["neutral", "blue", "purple", "pink", "orange", "green"] as const;
export type AccentName = (typeof ACCENTS)[number];

export const TINTS = ["none", "blue", "purple", "pink", "green", "orange"] as const;
export type TintName = (typeof TINTS)[number];

export const THEME_MODE_LABELS: Record<ThemeMode, string> = {
  system: "System",
  dark: "Dark",
  light: "Light",
};

export const THEME_SCHEMES: Record<ThemeName, "light" | "dark"> = {
  dark: "dark",
  light: "light",
};

export interface ThemeWindowValues {
  sidebar_opacity: number;
  main_pane_glass: boolean;
  blur_radius: number;
}

export const THEME_WINDOW_VALUES: Record<ThemeName, ThemeWindowValues> = {
  dark: { sidebar_opacity: 78, main_pane_glass: false, blur_radius: 32 },
  light: { sidebar_opacity: 84, main_pane_glass: false, blur_radius: 28 },
};

export const SYSTEM_DARK_THEME: ThemeName = "dark";

export const ACCENT_SWATCHES: Record<AccentName, string> = {
  neutral: "#e4e4e7",
  blue: "#3b82f6",
  purple: "#8b5cf6",
  pink: "#ec4899",
  orange: "#f97316",
  green: "#10b981",
};

export const TINT_SWATCHES: Record<TintName, string> = {
  none: "#71717a",
  blue: "#3b82f6",
  purple: "#8b5cf6",
  pink: "#ec4899",
  green: "#10b981",
  orange: "#f97316",
};

const LEGACY_THEMES: Record<string, ThemeName> = {
  paper: "light",
  contrast: "dark",
  obsidian: "dark",
  carbon: "dark",
  eclipse: "dark",
};

const LEGACY_ACCENTS: Record<string, AccentName> = {
  lime: "green",
  cyan: "blue",
  amber: "orange",
  violet: "purple",
};

export function isThemeName(value: string): value is ThemeName {
  return (THEMES as readonly string[]).includes(value);
}

export function isThemeMode(value: string): value is ThemeMode {
  return value === SYSTEM_THEME_MODE || isThemeName(value);
}

export function isAccentName(value: string): value is AccentName {
  return (ACCENTS as readonly string[]).includes(value);
}

export function isTintName(value: string): value is TintName {
  return (TINTS as readonly string[]).includes(value);
}

export function normalizeThemeMode(mode: string): ThemeMode {
  if (isThemeMode(mode)) return mode;
  return LEGACY_THEMES[mode] ?? SYSTEM_THEME_MODE;
}

export function normalizeAccent(accent: string): AccentName {
  if (isAccentName(accent)) return accent;
  return LEGACY_ACCENTS[accent] ?? "blue";
}

export function normalizeTint(tint: string | undefined | null): TintName {
  return tint && isTintName(tint) ? tint : "none";
}

export function resolveThemeName(mode: string, prefersDark: boolean | null): ThemeName {
  const normalized = normalizeThemeMode(mode);
  if (normalized === SYSTEM_THEME_MODE) return prefersDark === false ? "light" : "dark";
  return normalized;
}

export function prefersDarkScheme(
  win: { matchMedia?: (query: string) => { matches: boolean } },
): boolean | null {
  if (typeof win.matchMedia !== "function") return null;
  return win.matchMedia("(prefers-color-scheme: dark)").matches;
}

export function applyTheme(theme: string, accent: string, tint: string) {
  const root = document.documentElement;
  root.dataset.theme = resolveThemeName(theme, prefersDarkScheme(window));
  root.dataset.accent = normalizeAccent(accent);
  root.dataset.tint = normalizeTint(tint);
  if (isTauri) return;
  persistThemeChoice(theme, accent, tint);
}

export function persistThemeChoice(theme: string, accent: string, tint: string) {
  localStorage.setItem("beholder.theme", theme);
  localStorage.setItem("beholder.accent", accent);
  localStorage.setItem("beholder.tint", tint);
}

export function loadTheme(): { theme: ThemeMode; accent: AccentName; tint: TintName } {
  return {
    theme: normalizeThemeMode(localStorage.getItem("beholder.theme") ?? SYSTEM_THEME_MODE),
    accent: normalizeAccent(localStorage.getItem("beholder.accent") ?? "blue"),
    tint: normalizeTint(localStorage.getItem("beholder.tint")),
  };
}

export function customAccentSeed(config: UiConfig): string {
  const custom = config.colors?.accent?.trim();
  if (custom && /^#[0-9a-fA-F]{6}$/.test(custom)) return custom.toLowerCase();
  return ACCENT_SWATCHES[normalizeAccent(config.accent)];
}

export function readableOn(hex: string): "#000000" | "#ffffff" {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  const luminance = 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
  return luminance > 0.179 ? "#000000" : "#ffffff";
}
