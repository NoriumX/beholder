import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { AppsDashboard } from "./AppsDashboard";
import { screenmapAppsQueryKey, screenshotQueryKey } from "../../queries/screenmap";
import type { AppSummary, ScreenMapApps, SessionRow } from "./types";

const NOW = new Date(2026, 11, 8, 15, 0, 0).getTime();

function app(overrides: Partial<AppSummary> = {}): AppSummary {
  return {
    app: "com.example.shop",
    screens: 12,
    transitions: 20,
    elements: 31,
    sessions: 5,
    lastSeen: NOW - 5 * 60_000,
    live: false,
    shots: ["HOME", "CART"],
    ...overrides,
  };
}

function session(overrides: Partial<SessionRow> = {}): SessionRow {
  const startedAt = new Date(2026, 11, 8, 14, 32).getTime();
  return {
    app: "com.example.shop",
    id: startedAt,
    startedAt,
    endedAt: startedAt + 12 * 60_000,
    device: "emulator-5554",
    newScreens: 3,
    newTaps: 0,
    ...overrides,
  };
}

function render(data: ScreenMapApps, shots: [string, string, string][] = []): string {
  const client = new QueryClient();
  client.setQueryData(screenmapAppsQueryKey, data);
  for (const [a, name, url] of shots) {
    const found = data.apps.find((x) => x.app === a)!;
    client.setQueryData(screenshotQueryKey(a, name, Math.max(found.lastSeen, 1)), url);
  }
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <AppsDashboard onOpen={() => {}} now={NOW} />
    </QueryClientProvider>,
  );
}

describe("AppsDashboard", () => {
  it("summarises the mapped apps in the header", () => {
    const html = render({
      apps: [app(), app({ app: "com.example.fleet", screens: 9, sessions: 4 }), app({ app: "c", screens: 0, sessions: 0 })],
      sessions: [],
    });
    expect(html).toContain("Screen map");
    expect(html).toContain("3 apps mapped · 21 screens · 9 sessions");
  });

  it("draws one card button per app with its stats and last mapped time", () => {
    const html = render({ apps: [app()], sessions: [] });
    expect(html).toMatch(/<button[^>]*aria-label="Open map of com\.example\.shop"/);
    expect(html).toContain("com.example.shop");
    for (const text of ["Screens", "Transitions", "Elements", "Sessions", "12", "20", "31", "5"]) {
      expect(html).toContain(text);
    }
    expect(html).toContain("Last mapped 5 min ago");
    expect(html).toContain("minmax(300px, 1fr)");
  });

  it("shows up to five screenshot thumbnails", () => {
    const shots = ["A", "B", "C", "D", "E", "F"];
    const html = render(
      { apps: [app({ shots })], sessions: [] },
      shots.map((n) => ["com.example.shop", n, `data:image/png;base64,${n}`] as [string, string, string]),
    );
    expect(html.match(/<img /g)).toHaveLength(5);
    expect(html).toContain("base64,E");
    expect(html).not.toContain("base64,F");
  });

  it("shows a placeholder when the app has no screenshots", () => {
    const html = render({ apps: [app({ shots: [] })], sessions: [] });
    expect(html).not.toContain("<img ");
    expect(html).toContain("<svg");
  });

  it("marks the live app with a recording indicator and an accent ring", () => {
    const html = render({ apps: [app({ live: true }), app({ app: "com.example.fleet" })], sessions: [] });
    expect(html.match(/Recording now/g)).toHaveLength(1);
    expect(html).toContain("live-pulse");
    expect(html.match(/ring-accent/g)).toHaveLength(1);
  });

  it("names an app without id", () => {
    const html = render({ apps: [app({ app: "" })], sessions: [session({ app: "" })] });
    expect(html).toContain("Unnamed app");
    expect(html).toContain('aria-label="Open map of Unnamed app"');
  });

  it("lists recent sessions with +N counts in accent and zero muted", () => {
    const html = render({ apps: [app()], sessions: [session()] });
    expect(html).toContain("Recent sessions");
    for (const header of ["When", "App", "Device", "New screens", "New taps", "Duration"]) {
      expect(html).toContain(header);
    }
    expect(html).toContain("Today 14:32");
    expect(html).toContain("emulator-5554");
    expect(html).toContain("12 min");
    expect(html).toMatch(/text-accent[^>]*>\+3</);
    expect(html).toMatch(/text-muted[^>]*>0</);
    expect(html).toContain("overflow-x-auto");
  });

  it("explains how to start when no app is mapped", () => {
    const html = render({ apps: [], sessions: [] });
    expect(html).toContain("No apps mapped yet");
    expect(html).toContain("Screen views are read as set in [screenmap] in config.toml.");
    expect(html).not.toContain("Recent sessions");
    expect(html).not.toContain("mapped ·");
  });
});
