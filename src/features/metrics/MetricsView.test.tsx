import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useTraffic } from "../../store/traffic";
import type { HttpExchange } from "../../store/types";
import { demoReport } from "./demoReport";
import { MetricsView } from "./MetricsView";
import { reportKey, type Report } from "./report";

function render(report: Report | null): string {
  const client = new QueryClient();
  if (report) client.setQueryData(reportKey(null), report);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <MetricsView />
    </QueryClientProvider>,
  );
}

const BROKEN = /NaN|Infinity|>undefined|undefined( ms| s|%| [KM]?B)/;

const titles = (html: string) => [...html.matchAll(/<h2[^>]*>([^<]+)<\/h2>/g)].map((m) => m[1]);

beforeAll(() => vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} }));
afterAll(() => vi.unstubAllGlobals());
afterEach(() => useTraffic.getInitialState().exchanges.clear());

describe("MetricsView", () => {
  it("shows every card with real numbers", () => {
    const html = render(demoReport);
    expect(titles(html)).toEqual([
      "Response time", "Memory", "Late frames", "Every request", "How response times spread", "CPU", "App start", "Stability",
      "Screens, slowest to load first", "Downloaded", "Requests at the same time", "Answers", "Slowest endpoints", "Worth fixing",
      "Down by host", "Down by type", "Where the time goes", "Compare sessions",
    ]);
    expect(html).toContain("1.84 s");
    expect(html).toContain("Pick a screen to read only that visit.");
    expect(html).not.toMatch(BROKEN);
  });

  it("says why the app cannot be read and keeps the network cards", () => {
    const html = render({ ...demoReport, app: null, app_note: "Choose one device to see its app and screens.", visits: [], screens: [] });
    expect(html).toContain("Choose one device to see its app and screens.");
    expect(html).toContain("[screenmap]");
    expect(titles(html)).not.toContain("CPU");
    expect(titles(html)).toContain("Response time");
  });

  it("asks for a capture when there is nothing to measure", () => {
    const { session } = demoReport;
    const html = render({ ...demoReport, app: null, session: { ...session, count: 0 } });
    expect(html).toContain("No traffic captured yet");
    expect(titles(html)).toEqual([]);
  });

  it("shows app readings before the first request", () => {
    const network = { ...demoReport.network, count: 0, latency: null, slowest: [], most_time: [], hosts: [], kinds: [] };
    const html = render({ ...demoReport, network, findings: [], session: { ...demoReport.session, count: 0 } });
    expect(titles(html)).toContain("Memory");
    expect(html).toContain("Nothing found");
    expect(html).not.toMatch(BROKEN);
  });

  it("opens the slowest request only while the list still holds it", () => {
    const { slowest_id: id, path } = demoReport.network.slowest[0];
    const row = (html: string) => html.split("<button").find((part) => part.includes(`${path},`)) ?? "";
    expect(row(render(demoReport))).toContain("has left the request list");
    useTraffic.getInitialState().exchanges.set(id, {} as HttpExchange);
    expect(row(render(demoReport))).toContain("Open the slowest one");
  });
});
