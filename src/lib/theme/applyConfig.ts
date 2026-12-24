import type { UiConfig } from "./config-types";
import { createSystemSchemeWatch, type SchemeMediaQuery } from "./systemScheme";
import { GLASS_TOKENS, isWindowTranslucent, surfaceTokens } from "./surfaces";
import { normalizeAccent, normalizeTint, readableOn, resolveThemeName } from "./themes";
import { syncWindowAppearance } from "./windowTheme";

const TOKEN_MAP: Record<string, string> = {
  bg: "--bg",
  surface: "--surface",
  surface_2: "--surface-2",
  line: "--line",
  text: "--txt",
  muted: "--muted",
  accent: "--accent",
  ok: "--ok",
  warn: "--warn",
  danger: "--danger",
};

let activeConfig: UiConfig | null = null;

const schemeWatch = createSystemSchemeWatch(
  (query): SchemeMediaQuery => window.matchMedia(query),
);

export function applyUiConfig(config: UiConfig) {
  activeConfig = config;
  const root = document.documentElement;
  applyThemeVars(config);
  schemeWatch.update(config.theme, () => {
    if (activeConfig) applyUiConfig(activeConfig);
  });
  void syncWindowAppearance(config);

  root.style.setProperty("--ui-size", `${config.ui_font_size}px`);
  root.style.setProperty("--mono-size", `${config.mono_font_size}px`);
  root.style.setProperty("--row-h", `${config.row_height}px`);

  if (config.mono_font_family && config.mono_font_family.trim()) {
    root.style.setProperty(
      "--font-mono",
      `"${config.mono_font_family.trim()}", "JetBrains Mono", "SF Mono", ui-monospace, monospace`,
    );
  } else {
    root.style.removeProperty("--font-mono");
  }

  for (const [key, cssVar] of Object.entries(TOKEN_MAP)) {
    const value = (config.colors as Record<string, string | undefined>)[key];
    if (value && value.trim()) {
      root.style.setProperty(cssVar, value.trim());
    } else {
      root.style.removeProperty(cssVar);
    }
  }

  const customAccent = config.colors?.accent?.trim();
  if (customAccent && /^#[0-9a-fA-F]{6}$/.test(customAccent)) {
    root.style.setProperty("--accent-fg", readableOn(customAccent));
  } else {
    root.style.removeProperty("--accent-fg");
  }

  applySurfaceVars(config);
}

function applySurfaceVars(config: UiConfig) {
  const target = (document.body ?? document.documentElement).style;
  const tokens = surfaceTokens(config);
  for (const token of GLASS_TOKENS) {
    const value = tokens[token];
    if (value === undefined) target.removeProperty(token);
    else target.setProperty(token, value);
  }
  root.dataset.surface = isWindowTranslucent(config) ? "translucent" : "solid";
}

function applyThemeVars(config: UiConfig) {
  root.dataset.theme = resolveThemeName(config.theme, currentSchemePrefersDark());
  root.dataset.accent = normalizeAccent(config.accent);
  root.dataset.tint = normalizeTint(config.tint);
}

function currentSchemePrefersDark(): boolean | null {
  if (typeof window.matchMedia !== "function") return null;
  return window.matchMedia("(prefers-color-scheme: dark)").matches;
}

const root = document.documentElement;
