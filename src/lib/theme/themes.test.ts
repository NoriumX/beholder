import { afterEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_CONFIG } from "./config-types";

const mocks = vi.hoisted(() => ({ tauri: false }));

vi.mock("../tauri", () => ({
  get isTauri() {
    return mocks.tauri;
  },
}));

import {
  ACCENT_SWATCHES,
  applyTheme,
  customAccentSeed,
  loadTheme,
  normalizeAccent,
  normalizeThemeMode,
  readableOn,
  resolveThemeName,
  THEMES,
  THEME_MODES,
  THEME_MODE_LABELS,
  THEME_WINDOW_VALUES,
} from "./themes";

function stubStorage(entries: Record<string, string>) {
  const written: Record<string, string> = { ...entries };
  vi.stubGlobal("localStorage", {
    getItem: (k: string) => written[k] ?? null,
    setItem: (k: string, v: string) => {
      written[k] = v;
    },
  });
  return written;
}

function stubDom(prefersDark: boolean) {
  const dataset: Record<string, string> = {};
  vi.stubGlobal("document", { documentElement: { dataset } });
  vi.stubGlobal("window", {
    matchMedia: () => ({ matches: prefersDark }),
  });
  return dataset;
}

afterEach(() => {
  vi.unstubAllGlobals();
  mocks.tauri = false;
});

describe("loadTheme", () => {
  it("defaults to system mode, blue accent and no tint", () => {
    stubStorage({});
    expect(loadTheme()).toEqual({ theme: "system", accent: "blue", tint: "none" });
  });

  it("keeps stored valid values", () => {
    stubStorage({ "beholder.theme": "light", "beholder.accent": "pink", "beholder.tint": "green" });
    expect(loadTheme()).toEqual({ theme: "light", accent: "pink", tint: "green" });
  });

  it("migrates legacy theme and accent names", () => {
    stubStorage({ "beholder.theme": "paper", "beholder.accent": "lime" });
    expect(loadTheme()).toEqual({ theme: "light", accent: "green", tint: "none" });
  });

  it("falls back to defaults on unknown values", () => {
    stubStorage({ "beholder.theme": "nope", "beholder.accent": "nope", "beholder.tint": "nope" });
    expect(loadTheme()).toEqual({ theme: "system", accent: "blue", tint: "none" });
  });
});

describe("catalog", () => {
  it("offers system, dark and light in that order", () => {
    expect([...THEME_MODES]).toEqual(["system", "dark", "light"]);
    expect(Object.keys(THEME_MODE_LABELS)).toEqual([...THEME_MODES]);
  });

  it("carries a translucent window look for every mode", () => {
    expect(Object.keys(THEME_WINDOW_VALUES)).toEqual([...THEMES]);
    for (const theme of THEMES) {
      expect(THEME_WINDOW_VALUES[theme].sidebar_opacity).toBeLessThan(100);
      expect(THEME_WINDOW_VALUES[theme].blur_radius).toBeGreaterThan(0);
    }
  });
});

describe("normalization", () => {
  it("maps legacy themes onto light and dark", () => {
    expect(normalizeThemeMode("paper")).toBe("light");
    for (const legacy of ["contrast", "obsidian", "carbon", "eclipse"]) {
      expect(normalizeThemeMode(legacy)).toBe("dark");
    }
  });

  it("maps legacy accents onto the new palette", () => {
    expect(normalizeAccent("lime")).toBe("green");
    expect(normalizeAccent("cyan")).toBe("blue");
    expect(normalizeAccent("amber")).toBe("orange");
    expect(normalizeAccent("violet")).toBe("purple");
    expect(normalizeAccent("scarlet")).toBe("blue");
  });
});

describe("resolveThemeName", () => {
  it("follows the os preference in system mode and defaults to dark when unknown", () => {
    expect(resolveThemeName("system", true)).toBe("dark");
    expect(resolveThemeName("system", false)).toBe("light");
    expect(resolveThemeName("system", null)).toBe("dark");
  });

  it("passes concrete and legacy modes through regardless of scheme", () => {
    expect(resolveThemeName("light", true)).toBe("light");
    expect(resolveThemeName("obsidian", false)).toBe("dark");
  });
});

describe("applyTheme", () => {
  it("writes resolved mode, accent and tint and persists the choice", () => {
    const dataset = stubDom(true);
    const written = stubStorage({});
    applyTheme("system", "cyan", "purple");
    expect(dataset).toEqual({ theme: "dark", accent: "blue", tint: "purple" });
    expect(written["beholder.theme"]).toBe("system");
    expect(written["beholder.tint"]).toBe("purple");
  });

  it("skips localStorage when running under tauri", () => {
    mocks.tauri = true;
    stubDom(false);
    const written = stubStorage({});
    applyTheme("light", "green", "none");
    expect(written).toEqual({});
  });
});

describe("customAccentSeed", () => {
  it("seeds from a valid colors accent override lowercased", () => {
    const config = { ...DEFAULT_CONFIG, colors: { accent: "#FF00AA" } };
    expect(customAccentSeed(config)).toBe("#ff00aa");
  });

  it("falls back to the named accent swatch, migrating legacy names", () => {
    const config = { ...DEFAULT_CONFIG, accent: "violet", colors: { accent: "nope" } };
    expect(customAccentSeed(config)).toBe(ACCENT_SWATCHES.purple);
  });
});

describe("readableOn", () => {
  it("picks black on light colors and white on dark ones", () => {
    expect(readableOn("#ffffff")).toBe("#000000");
    expect(readableOn("#e4e4e7")).toBe("#000000");
    expect(readableOn("#000000")).toBe("#ffffff");
    expect(readableOn("#7c3aed")).toBe("#ffffff");
  });
});
