import type { ConsoleConfig, UiConfig, WindowConfig } from "../../lib/theme/config-types";

export function withTheme(config: UiConfig, theme: string): UiConfig {
  return { ...config, theme };
}

export function withNamedAccent(config: UiConfig, accent: string): UiConfig {
  return { ...config, accent, colors: { ...config.colors, accent: null } };
}

export function withCustomAccent(config: UiConfig, hex: string): UiConfig {
  return { ...config, colors: { ...config.colors, accent: hex } };
}

export function withTint(config: UiConfig, tint: string): UiConfig {
  return { ...config, tint };
}

export const WINDOW_LOOKS = ["solid", "frosted", "glass"] as const;
export type WindowLook = (typeof WINDOW_LOOKS)[number];

const WINDOW_LOOK_VALUES: Record<WindowLook, Required<WindowConfig>> = {
  solid: { sidebar_opacity: 100, main_pane_glass: false, blur_radius: 0 },
  frosted: { sidebar_opacity: null, main_pane_glass: null, blur_radius: null },
  glass: { sidebar_opacity: 62, main_pane_glass: true, blur_radius: 40 },
};

export function withWindowLook(config: UiConfig, look: WindowLook): UiConfig {
  return { ...config, window: { ...WINDOW_LOOK_VALUES[look] } };
}

export function windowLookOf(config: UiConfig): WindowLook | null {
  const current = config.window ?? {};
  const matches = (look: WindowLook) =>
    (Object.keys(WINDOW_LOOK_VALUES[look]) as (keyof WindowConfig)[]).every(
      (key) => (current[key] ?? null) === WINDOW_LOOK_VALUES[look][key],
    );
  return WINDOW_LOOKS.find(matches) ?? null;
}

export const DEFAULT_CONSOLE_CONFIG: ConsoleConfig = {
  ring_lines: 10000,
  show_tid: false,
  default_buffer: "main",
};

export function withConsolePatch(config: UiConfig, patch: Partial<ConsoleConfig>): UiConfig {
  const current: ConsoleConfig = config.console ?? DEFAULT_CONSOLE_CONFIG;
  return { ...config, console: { ...current, ...patch } };
}

export async function resolveConfigPath(): Promise<string | null> {
  const hasTauri =
    typeof window !== "undefined" && "__TAURI_INTERNALS__" in (window as object);
  if (!hasTauri) return null;
  const { appLocalDataDir, join } = await import("@tauri-apps/api/path");
  try {
    return await join(await appLocalDataDir(), "config.toml");
  } catch {
    return null;
  }
}

