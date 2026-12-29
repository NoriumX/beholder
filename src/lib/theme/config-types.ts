export interface ColorOverrides {
  bg?: string | null;
  surface?: string | null;
  surface_2?: string | null;
  line?: string | null;
  text?: string | null;
  muted?: string | null;
  accent?: string | null;
  ok?: string | null;
  warn?: string | null;
  danger?: string | null;
}

export interface ConsoleConfig {
  ring_lines: number;
  show_tid: boolean;
  default_buffer: string;
}

export interface ApksConfig {
  list_url: string;
  download_dir?: string | null;
}

export interface MetroConfig {
  port: number;
}

export interface MetricsConfig {
  sample_device: boolean;
}

export interface RoutesConfig {
  files: string[];
}

export interface WindowConfig {
  sidebar_opacity?: number | null;
  main_pane_glass?: boolean | null;
  blur_radius?: number | null;
}

export type LabPanel = "scenarios" | "setup" | "agent" | "tools";

export interface UiConfig {
  theme: string;
  accent: string;
  tint?: string;
  ui_font_size: number;
  mono_font_size: number;
  row_height: number;
  mono_font_family?: string | null;
  colors?: ColorOverrides;
  console?: ConsoleConfig;
  apks?: ApksConfig;
  metro?: MetroConfig;
  metrics?: MetricsConfig;
  emulator?: { gpu?: "auto" | "host" | "software" | null };
  lab?: {
    dir?: string | null;
    canvas_taps?: boolean;
    hidden_panels?: LabPanel[];
    preview?: { fleet: string; adb_port: number } | null;
    impact?: Record<string, string[]>;
  };
  routes?: RoutesConfig;
  window?: WindowConfig;
}

export const DEFAULT_CONFIG: UiConfig = {
  theme: "system",
  accent: "blue",
  tint: "none",
  ui_font_size: 13,
  mono_font_size: 12,
  row_height: 34,
  mono_font_family: null,
  colors: {},
  console: { ring_lines: 10000, show_tid: false, default_buffer: "main" },
  apks: {
    list_url: "",
    download_dir: null,
  },
  metro: { port: 8081 },
  metrics: { sample_device: true },
  window: { sidebar_opacity: null, main_pane_glass: null, blur_radius: null },
};
