import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ScreenMapStatus } from "./types";
import { AppMap } from "./ScreenMapView";
import { ScreenGraph } from "./ScreenGraph";
import { labChecks } from "./labChecks";
import { ScreenDetails } from "./ScreenDetails";
import { screenmapQueryKey, screenshotQueryKey } from "../../queries/screenmap";
import { defaultFileName, saveScreenMap } from "./save";
import { map, SESSION_START, status } from "./fixtures";

function render(data: ScreenMapStatus, shots: Record<string, string> = {}): string {
  const client = new QueryClient();
  client.setQueryData(screenmapQueryKey(data.map.app), data);
  for (const screen of data.map.screens) {
    if (shots[screen.name]) client.setQueryData(screenshotQueryKey(data.map.app, screen.name, screen.lastSeen), shots[screen.name]);
  }
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <AppMap app={data.map.app} onBack={() => {}} />
    </QueryClientProvider>,
  );
}

function details(screenName: string, steps: string[] | undefined, shot?: string): string {
  const client = new QueryClient();
  const screen = map.screens.find((s) => s.name === screenName)!;
  if (shot) client.setQueryData(screenshotQueryKey(map.app, screen.name, screen.lastSeen), shot);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <ScreenDetails map={map} screen={screen} steps={steps} now={1_000_000} onClose={() => {}} />
    </QueryClientProvider>,
  );
}

describe("AppMap", () => {
  it("keeps checks optional and names the matching evidence in the graph and details", () => {
    expect(render(status)).toContain("Lab checks");
    expect(render(status)).not.toContain("Visibility only");
    const checks = labChecks(map, {
      dir: "lab", problems: [], matrices: [], running: null,
      tests: [{ path: "home.yaml", app: map.app, last: {
        ok: true, passed: 1, failed: 0, errored: 0, skipped: 0, startedAt: 1, durationMs: 1, revisionMatches: true,
        steps: [{ index: 0, kind: "await", status: "pass", target: "visible id=btn_next" }],
      } }],
    });
    const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
      <ScreenGraph map={map} selected="HOME" checks={checks.screens} matches={new Set(["HOME"])}
        path={[]} sessionStartedAt={null} onSelect={vi.fn()} />
      <ScreenDetails map={map} screen={map.screens[0]} steps={[]} evidence={checks.screens.get("HOME")} />
    </QueryClientProvider>);
    expect(html).toContain('aria-label="HOME, 2 visits, Visibility only"');
    expect(html).toContain('aria-label="DETAIL, 1 visit, No checks"');
    expect(html).toContain('aria-label="SETTINGS, not visited"');
    expect(html).toContain('<code class="break-all">btn_next</code>');
    expect(html).toContain(">home<");
  });

  it("distinguishes the two directions and offers a draft only for the unchecked transition", () => {
    const back = { from: "DETAIL", to: "HOME", count: 1, via: [], declared: false };
    const data = { ...map, transitions: [...map.transitions, back] };
    const routes = new Map([[map.transitions[0], new Map([["btn_next", new Set(["journey"])]])], [back, new Map()]]);
    const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
      <ScreenGraph map={data} selected={null} routes={routes} matches={new Set()} path={[]} sessionStartedAt={null} onSelect={vi.fn()} />
      <ScreenDetails map={data} screen={data.screens[0]} steps={[]} routes={routes} onExtend={vi.fn()} />
      <ScreenDetails map={data} screen={data.screens[1]} steps={[]} routes={routes} pathCases={["journey"]} onExtend={vi.fn()} />
    </QueryClientProvider>);
    expect(html).toContain("HOME → DETAIL · Checked");
    expect(html).toContain("DETAIL → HOME · Needs test");
    expect(html).not.toContain("HOME → SETTINGS · Needs test");
    expect(html).toContain("From launch");
    expect(html).toContain("journey");
    expect(html.match(/Draft test for this transition/g)).toHaveLength(1);
  });

  it("keeps the selected screen's outgoing gap visible beyond the launch path", () => {
    const gap = { from: "DETAIL", to: "SETTINGS", count: 1, via: [], declared: false };
    const data = { ...map, transitions: [map.transitions[0], gap] };
    const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
      <ScreenGraph map={data} selected="DETAIL" routes={new Map([[gap, new Map()]])}
        matches={new Set(["DETAIL"])} path={["HOME", "DETAIL"]} sessionStartedAt={null} onSelect={vi.fn()} />
    </QueryClientProvider>);
    expect(html).toMatch(/aria-label="DETAIL → SETTINGS · Needs test[^>]+opacity:1"/);
  });

  it("offers search, zoom and a map of element bounds when the screenshot is missing", () => {
    const html = render(status);
    expect(html).toContain('aria-label="Find screen or element"');
    expect(html).toContain('aria-label="Fit map"');
    expect(html).toContain('data-location="btn_next"');
    expect(html).not.toContain('data-location="btn_help"');
    expect(render(status, { HOME: "data:image/png;base64,AAAA" })).not.toContain("data-location");
  });

  it("shows plain counts without totals or percentages", () => {
    const html = render(status);
    expect(html).toContain("2 screens · 1 transition · 2 elements tapped");
    expect(html.replace(/<[^>]*>/g, " ")).not.toMatch(/ of \d|%|progress/i);
    expect(html).toContain("Screen map");
    expect(html).toContain("Back to apps");
    expect(html).toContain("com.test.app");
  });

  it("offers the three filters", () => {
    const html = render(status);
    expect(html).toContain("All");
    expect(html).toContain("Not visited");
    expect(html).toContain("New this session");
    expect(html).toMatch(/role="radio"[^>]*aria-checked="true"[^>]*>All</);
  });

  it("offers reset and export", () => {
    const html = render(status);
    expect(html).toContain("Reset map");
    expect(html).toContain("Export for agent");
  });

  it("draws the nodes with their meta line and marks the unvisited ones", () => {
    const html = render(status);
    expect(html).toContain('aria-label="HOME, 2 visits"');
    expect(html).toContain('aria-label="SETTINGS, not visited"');
    expect(html).toContain("2 visits · 2 tapped");
    expect(html).toContain("declared in source");
    expect(html).toMatch(/aria-label="SETTINGS, not visited"[^>]*border-dashed/);
    expect(html).not.toMatch(/aria-label="HOME, 2 visits"[^>]*border-dashed/);
  });

  it("shows the screenshot of each screen that has one", () => {
    const html = render(status, { HOME: "data:image/png;base64,AAAA" });
    expect(html).toMatch(/aria-label="HOME, 2 visits"[\s\S]*?<img src="data:image\/png;base64,AAAA"/);
    expect(html.match(/<img /g)).toHaveLength(1);
  });

  it("marks screens new this session only while live", () => {
    const live = render({ ...status, live: true, sessionStartedAt: SESSION_START });
    expect(live).toContain("Recording taps");
    expect(live.match(/>New</g)).toHaveLength(1);
    expect(live).toMatch(/aria-label="DETAIL, 1 visit"[\s\S]*?>New</);
    const idle = render({ ...status, live: false, sessionStartedAt: SESSION_START });
    expect(idle).not.toContain("Recording taps");
    expect(idle).not.toContain(">New<");
  });

  it("draws one label per edge", () => {
    const html = render(status);
    expect(html).toContain(">btn_next<");
    expect(html).toContain(">not seen<");
  });

  it("animates seen edges and keeps unseen ones still", () => {
    const html = render(status);
    expect(html.match(/class="screen-flow"/g)).toHaveLength(1);
    expect(html).toContain('stroke-dasharray="2 7"');
    expect(html).toContain('stroke-dasharray="2 12"');
  });

  it("opens the detail panel only when a screen is selected", () => {
    expect(render(status)).not.toContain('aria-label="Screen details"');
  });

  it("explains how to fill an empty map and disables exporting", () => {
    const html = render({ ...status, map: { ...map, screens: [], transitions: [] } });
    expect(html).toContain("No screens yet");
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*>(?:(?!<\/button>).)*Export for agent/);
  });

  it("shows why the project folder could not be read and the tap recorder error", () => {
    const html = render({ ...status, projectError: "project must be an absolute folder path: x", tapError: "adb: device offline" });
    expect(html).toContain("project must be an absolute folder path: x");
    expect(html).toContain("adb: device offline");
    const clean = render(status);
    expect(clean).not.toContain("adb: device offline");
  });

  it("says when no screen view arrived", () => {
    const warning = "No screen views arrived since the capture started";
    expect(render({ ...status, signalWarning: warning })).toContain(warning);
    expect(render(status)).not.toContain(warning);
  });
});

describe("ScreenDetails", () => {
  it("lists what was tapped, where it led and how often", () => {
    const html = details("HOME", ["launch com.test.app"]);
    expect(html).toContain("Tapped here");
    expect(html).toContain("btn_next");
    expect(html).toContain("→ DETAIL");
    expect(html).toContain("×3");
    expect(html).toContain("btn_help");
    expect(html).toContain("×1");
  });

  it("lists elements not tapped yet", () => {
    const html = details("HOME", undefined);
    expect(html).toMatch(/Not tapped yet[\s\S]*btn_settings/);
    expect(html.match(/text-warn/g)).toHaveLength(1);
    expect(details("DETAIL", undefined)).toContain("Every known element was tapped");
  });

  it("shows the steps to reach the screen in order", () => {
    const html = details("DETAIL", ["launch com.test.app", "tap btn_next"]);
    expect(html).toMatch(/launch com\.test\.app[\s\S]*tap btn_next/);
    expect(html).toContain("Copy");
    expect(html).not.toContain("No recorded path to this screen");
  });

  it("says when there is no recorded path", () => {
    const html = details("SETTINGS", undefined);
    expect(html).toContain("No recorded path to this screen");
    expect(html).not.toContain("Copy");
    expect(details("SETTINGS", [])).toContain("No recorded path to this screen");
  });

  it("outlines tapped elements on the uncropped screenshot", () => {
    const html = details("HOME", undefined, "data:image/png;base64,AAAA");
    expect(html).toContain('src="data:image/png;base64,AAAA"');
    expect(html).toContain('class="block h-auto w-full"');
    expect(html.match(/data-tapped=/g)).toHaveLength(1);
    expect(html).toContain('data-tapped="btn_next"');
    expect(html).toContain("left:10%");
    expect(html).toContain("width:50%");
  });

  it("has a close button and the visit stats", () => {
    const html = details("HOME", undefined);
    expect(html).toContain('aria-label="Close details"');
    expect(html).toContain("Elements tapped");
    expect(html).toContain("Visits");
    expect(html).toContain("Last seen");
  });

  it("does not offer a requests button", () => {
    expect(details("HOME", undefined)).not.toMatch(/Open \d+ requests/);
  });
});

describe("saveScreenMap", () => {
  function deps(destination: string | null, result: Promise<string>) {
    return {
      pick: vi.fn(async () => destination),
      write: vi.fn(() => result),
      notify: vi.fn(),
    };
  }

  it("names the file after the app", () => {
    expect(defaultFileName("com.test.app")).toBe("com.test.app.screenmap.json");
    expect(defaultFileName("")).toBe("app.screenmap.json");
  });

  it("writes the chosen destination for the app and reports the saved path", async () => {
    const d = deps("/tmp/a.json", Promise.resolve("/tmp/a.screenmap.json"));
    await saveScreenMap("com.test.app", d);
    expect(d.pick).toHaveBeenCalledWith("com.test.app.screenmap.json");
    expect(d.write).toHaveBeenCalledWith("/tmp/a.json", "com.test.app");
    expect(d.notify).toHaveBeenCalledWith("Saved /tmp/a.screenmap.json");
  });

  it("does nothing when the dialog is cancelled", async () => {
    const d = deps(null, Promise.resolve(""));
    await saveScreenMap("", d);
    expect(d.write).not.toHaveBeenCalled();
    expect(d.notify).not.toHaveBeenCalled();
  });

  it("reports a failed save", async () => {
    const d = deps("/tmp/a.json", Promise.reject(new Error("read only")));
    await saveScreenMap("", d);
    expect(d.notify).toHaveBeenCalledWith("Could not save the map: read only", "danger");
  });
});
