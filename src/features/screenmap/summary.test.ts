import { describe, expect, it } from "vitest";
import type { AppSummary, Screen, ScreenMap, Transition } from "./types";
import {
  appLabel,
  appsLabel,
  countsLabel,
  formatSpan,
  formatWhen,
  isNewThisSession,
  leadsTo,
  mapCounts,
  matchesFilter,
  relativeTime,
  stepsText,
} from "./summary";

function screen(name: string, visits: number, firstSeen: number, taps: number[] = []): Screen {
  return {
    name,
    navigator: null,
    visits,
    firstSeen,
    lastSeen: firstSeen,
    elements: taps.map((t, i) => ({ id: `el_${i}`, kind: "testId", taps: t, bounds: null })),
  };
}

function link(from: string, to: string, count: number, via: Transition["via"] = []): Transition {
  return { from, to, count, declared: false, via };
}

const map: ScreenMap = {
  version: 2,
  app: "com.test",
  generatedAt: 1,
  screens: [screen("A", 2, 100, [3, 0]), screen("B", 1, 500, [1]), screen("C", 0, 0, [0])],
  transitions: [
    link("A", "B", 2, [
      { element: "go", count: 1 },
      { element: "other", count: 4 },
    ]),
    link("A", "C", 0),
    link("B", "A", 1),
  ],
  sessions: [],
};

describe("counts", () => {
  it("counts visited screens, seen transitions and tapped elements", () => {
    expect(mapCounts(map)).toEqual({ screens: 2, transitions: 2, elements: 2 });
  });

  it("renders plain counts with no totals or percentages", () => {
    const text = countsLabel(mapCounts(map));
    expect(text).toBe("2 screens · 2 transitions · 2 elements tapped");
    expect(text).not.toMatch(/ of |%/);
    expect(countsLabel({ screens: 1, transitions: 1, elements: 1 })).toBe("1 screen · 1 transition · 1 element tapped");
  });

  it("summarises the mapped apps", () => {
    const app = (screens: number, sessions: number): AppSummary => ({
      app: "x",
      screens,
      transitions: 0,
      elements: 0,
      sessions,
      lastSeen: 0,
      live: false,
      shots: [],
    });
    expect(appsLabel([app(10, 4), app(8, 3), app(3, 2)])).toBe("3 apps mapped · 21 screens · 9 sessions");
    expect(appsLabel([app(1, 1)])).toBe("1 app mapped · 1 screen · 1 session");
  });

  it("names an empty app id", () => {
    expect(appLabel("")).toBe("Unnamed app");
    expect(appLabel("com.test")).toBe("com.test");
  });
});

describe("session filters", () => {
  it("marks screens first seen at or after the session start as new", () => {
    expect(isNewThisSession(map.screens[1], 400)).toBe(true);
    expect(isNewThisSession(map.screens[1], 500)).toBe(true);
    expect(isNewThisSession(map.screens[0], 400)).toBe(false);
    expect(isNewThisSession(map.screens[1], null)).toBe(false);
    expect(isNewThisSession(map.screens[2], 0)).toBe(false);
  });

  it("matches the three filters", () => {
    const [a, b, c] = map.screens;
    expect([a, b, c].map((s) => matchesFilter(s, "all", 400))).toEqual([true, true, true]);
    expect([a, b, c].map((s) => matchesFilter(s, "unvisited", 400))).toEqual([false, false, true]);
    expect([a, b, c].map((s) => matchesFilter(s, "new", 400))).toEqual([false, true, false]);
    expect(matchesFilter(b, "new", null)).toBe(false);
  });
});

describe("leadsTo", () => {
  it("finds where a tapped element led", () => {
    expect(leadsTo(map, "A", "other")).toBe("B");
    expect(leadsTo(map, "A", "go")).toBe("B");
    expect(leadsTo(map, "A", "missing")).toBeNull();
    expect(leadsTo(map, "B", "go")).toBeNull();
  });

  it("prefers the transition with the highest count for the element", () => {
    const m = {
      ...map,
      transitions: [
        link("A", "B", 1, [{ element: "x", count: 1 }]),
        link("A", "C", 5, [{ element: "x", count: 5 }]),
      ],
    };
    expect(leadsTo(m, "A", "x")).toBe("C");
  });
});

describe("time formatting", () => {
  const now = new Date(2026, 11, 8, 15, 0, 0).getTime();

  it("formats relative times", () => {
    expect(relativeTime(0, now)).toBe("never");
    expect(relativeTime(now - 10_000, now)).toBe("just now");
    expect(relativeTime(now + 5_000, now)).toBe("just now");
    expect(relativeTime(now - 5 * 60_000, now)).toBe("5 min ago");
    expect(relativeTime(now - 3 * 3_600_000, now)).toBe("3 h ago");
    expect(relativeTime(now - 2 * 86_400_000, now)).toBe("2 d ago");
  });

  it("formats durations", () => {
    expect(formatSpan(42_000)).toBe("42s");
    expect(formatSpan(12 * 60_000)).toBe("12 min");
    expect(formatSpan(65 * 60_000)).toBe("1 h 05 min");
    expect(formatSpan(-5)).toBe("0s");
  });

  it("formats session start times", () => {
    expect(formatWhen(new Date(2026, 11, 8, 9, 5).getTime(), now)).toBe("Today 09:05");
    expect(formatWhen(new Date(2026, 11, 7, 23, 40).getTime(), now)).toBe("Yesterday 23:40");
    expect(formatWhen(new Date(2026, 11, 3, 14, 32).getTime(), now)).toBe("Dec 3 14:32");
  });
});

describe("stepsText", () => {
  it("joins steps with newlines", () => {
    expect(stepsText(["launch app", "tap go"])).toBe("launch app\ntap go");
  });
});
