import type { ScreenElement, ScreenMap, ScreenMapStatus } from "./types";

export function element(id: string, taps: number, bounds: ScreenElement["bounds"] = null): ScreenElement {
  return { id, kind: "testId", taps, bounds };
}

export const SESSION_START = 1_000_000;

export const map: ScreenMap = {
  version: 2,
  app: "com.test.app",
  generatedAt: 1,
  screens: [
    {
      name: "HOME",
      navigator: "AppNavigator",
      visits: 2,
      firstSeen: 100,
      lastSeen: 900_000,
      elements: [
        element("btn_next", 3, [0.1, 0.2, 0.5, 0.1]),
        element("btn_help", 1, null),
        element("btn_settings", 0, [0.1, 0.8, 0.3, 0.05]),
      ],
    },
    {
      name: "DETAIL",
      navigator: null,
      visits: 1,
      firstSeen: SESSION_START + 10,
      lastSeen: SESSION_START + 10,
      elements: [],
    },
    { name: "SETTINGS", navigator: null, visits: 0, firstSeen: 0, lastSeen: 0, elements: [] },
  ],
  transitions: [
    { from: "HOME", to: "DETAIL", count: 3, declared: false, via: [{ element: "btn_next", count: 3 }] },
    { from: "HOME", to: "SETTINGS", count: 0, declared: true, via: [] },
  ],
  sessions: [],
};

export const status: ScreenMapStatus = {
  map,
  projectError: null,
  steps: { HOME: ["launch com.test.app"], DETAIL: ["launch com.test.app", "tap btn_next"] },
  arrivals: { DETAIL: { from: "HOME", tap: "btn_next" } },
  live: false,
  sessionStartedAt: null,
  tapError: null,
  signalWarning: null,
};
