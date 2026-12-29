import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useTraffic } from "../../store/traffic";
import type { HttpExchange } from "../../store/types";
import { demoReport } from "./demoReport";
import { LatencyRange } from "./charts";
import { MetricsView, ReportView } from "./MetricsView";
import { reportKey, type Report } from "./report";
import { buildSnapshot } from "./snapshots";
import { SnapshotCompare } from "./SnapshotCompare";

function render(report: Report) {
  const client = new QueryClient();
  client.setQueryData(reportKey(null), report);
  return renderToStaticMarkup(<QueryClientProvider client={client}><MetricsView /></QueryClientProvider>);
}

function page(view: "overview" | "performance" | "network" | "assets" | "issues", report = demoReport) {
  return renderToStaticMarkup(<ReportView page={view} report={report} pick={null} onPick={vi.fn()} onPage={vi.fn()} />);
}

const BROKEN = /NaN|Infinity|>undefined|undefined( ms| s|%| [KM]?B)/;
const empty = { ...demoReport, app: null, session: { ...demoReport.session, count: 0 } };
beforeAll(() => vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} }));
afterAll(() => vi.unstubAllGlobals());
afterEach(() => useTraffic.getInitialState().exchanges.clear());

describe("MetricsView", () => {
  it("starts with a single timeline, key readings and prioritized evidence", () => {
    const html = render(demoReport);
    for (const label of ["Overview", "Performance", "Network", "Assets &amp; Cache", "Issues", "Compare"]) {
      expect(html).toContain(`>${label}</button>`);
    }
    expect(html).not.toMatch(/Everything|Every request<\/h2>|Compare sessions|Where the time goes/);
    expect(html.match(/aria-label="Session timeline"/g)).toHaveLength(1);
    expect(html).toContain("Screens in this session");
    expect(html).toContain("95% within");
    expect(html).toContain("Save session");
    expect(html).not.toContain(">Screens</button>");
    expect(html).toContain("Screen map");
    expect(html).toContain("Needs attention");
    expect(html).toContain("Slowest screens");
    expect(html).toContain('aria-label="Inspector"');
    expect(html).not.toMatch(BROKEN);
  });

  it("scrolls below navigation inside the clipped panel even without traffic", () => {
    for (const report of [demoReport, empty]) {
      const html = render(report);
      const panel = html.match(/<section aria-label="Metrics"[^>]*>/)?.[0];
      expect(panel).toContain("@container/metrics");
      expect(panel).not.toContain("overflow-y-auto");
      const scroll = html.indexOf("overflow-y-auto");
      expect(scroll).toBeGreaterThan(html.indexOf('aria-label="Metrics views"'));
      expect(scroll).toBeLessThan(html.indexOf(report.app ? "Session timeline" : "No traffic captured yet"));
    }
    expect(render(empty)).toContain(">Compare</button>");
    expect(render(empty)).not.toContain("Session timeline");
  });

  it("shows app readings without requests and does not invent success or timing", () => {
    const network = { ...demoReport.network, count: 0, failed: 0, latency: null, slowest: [], most_time: [], hosts: [], kinds: [] };
    const report = { ...demoReport, network, findings: [], session: { ...empty.session, failed: 0 } };
    const html = page("performance", report);
    for (const label of ["Memory", "CPU", "Late frames", "1.84 s", "Stability", "JS errors"]) expect(html).toContain(label);
    expect(html).not.toMatch(BROKEN);
    expect(page("network", report)).not.toContain("100% succeeded");
  });

  it("keeps network evidence with no app and explains missing screen and device readings", () => {
    const report = { ...demoReport, app: null, app_note: "Choose one device to see its app and screens.", visits: [], screens: [] };
    expect(page("performance", report)).toContain(report.app_note);
    expect(page("overview", report)).not.toContain(">Screen map<");
    expect(page("network", report)).toContain("Slowest endpoints");
    expect(page("overview", report)).not.toContain("Peak memory");
  });

  it("shows images by size, evidence, and the limits of proxy cache measurements", () => {
    const asset = { id: 51, path: "/art.png", host: "local.test", mime: "image/png", wire_bytes: 620000, largest: 620000,
      downloads: 1, revalidated: 1, repeated_bytes: 0, policy: "missing", max_age: null };
    const small = { ...asset, id: 52, path: "/small.png", wire_bytes: 2048, largest: 2048 };
    const report = { ...demoReport, network: { ...demoReport.network, assets: [small, asset], answers: { ...demoReport.network.answers, revalidated: 1 } } };
    useTraffic.getInitialState().exchanges.set(51, { response: { body: { mime: "image/png", data_b64: "YWJj" } } } as HttpExchange);
    const html = page("assets", report);
    for (const label of ["Images", "No policy", "Revalidated", "Large image", "PNG", "Open request", "data:image/png;base64,YWJj"]) expect(html).toContain(label);
    expect(html.indexOf("/art.png")).toBeLessThan(html.indexOf("/small.png"));
    expect(html).not.toMatch(/hit rate|NaN|Infinity|undefined/i);
    expect(page("network", report)).toContain("Revalidated · 304");
    expect(page("issues", report)).toContain("Large image");
  });

  it("links the exact failed attempt and recovery even outside the slowest endpoints", () => {
    const failure = { id: 73, status: 503, method: "GET", host: "local.test", path: "/preview", at: 3000, retry_id: 74, retry_status: 200 };
    const report = { ...demoReport, findings: [], app: null, network: { ...demoReport.network, failed: 1, failures: [failure], slowest: [], assets: [] } };
    for (const id of [73,74]) useTraffic.getInitialState().exchanges.set(id, {} as HttpExchange);
    const html = page("issues", report);
    for (const label of ["503 Service Unavailable", "GET /preview", "Recovered", "200", "View request", "View retry"]) expect(html).toContain(label);
    expect(page("overview", report)).toContain("503 at 0:03");
    useTraffic.getInitialState().exchanges.delete(74);
    expect(page("issues", report)).not.toContain("View retry");
    const unresolved = { ...report, network: { ...report.network, failures: [{ ...failure, retry_id: null, retry_status: null }] } };
    expect(page("issues", unresolved)).not.toContain("Recovered");
    expect(page("issues", unresolved)).toContain("503");
  });

  it("only ranks screens with measured loads and points to the session map", () => {
    const html = page("overview", { ...demoReport, screens: demoReport.screens.map(s => ({ ...s, loaded_ms: null })) });
    expect(html).not.toContain("Slowest screens");
    expect(html).toContain("Screen map");
  });

  it("ties endpoint timing to its own row and only opens requests still retained", () => {
    const { slowest_id: id, path } = demoReport.network.slowest[0];
    const html = page("network");
    for (const text of [path, "Slowest endpoints", "Response times", "By host", "By type", "Time spent", "Answers", "Requests over time"]) {
      expect(html).toContain(text);
    }
    expect(html).toContain('aria-label="Inspector"');
    expect(html).toContain('aria-label="p50 ');
    expect(html).toContain("has left the request list");
    useTraffic.getInitialState().exchanges.set(id, {} as HttpExchange);
    expect(page("network")).toContain("Open slowest request");
    expect(html).not.toMatch(BROKEN);
  });

  it("distinguishes fast local endpoints on a shared scale below ten milliseconds", () => {
    const latency = { ...demoReport.network.slowest[0].latency, p50: 1, p95: 4, p99: 8 };
    const range = renderToStaticMarkup(<LatencyRange latency={latency} max={8} />);
    expect(range).toContain("left:12.5%");
    expect(range).toContain("left:50%");
  });

  it("shows evidence, estimated savings, a fix and a link to the retained example", () => {
    const finding = { ...demoReport.findings[0], estimated: true };
    const id = finding.request_ids[1];
    useTraffic.getInitialState().exchanges.set(id, {} as HttpExchange);
    const html = page("issues", { ...demoReport, app: null, network: { ...demoReport.network, failed: 0, latency: null }, findings: [finding] });
    for (const text of [finding.why, finding.fix, "~13.1 MB", "Open request", finding.path]) expect(html).toContain(text);
  });

  it("keeps event times on one line and presents HTTP failures as failures, not byte savings", () => {
    const html = page("issues");
    expect(html).toMatch(/<dt class="[^"]*whitespace-nowrap[^"]*">5:55<\/dt>/);
    const failure = demoReport.findings.find(f => f.kind === "failing")!;
    const line = html.split("</button>").find(button => button.includes(failure.title));
    expect(line).toContain("Failed");
    expect(line).not.toContain("8 B");
  });

  it("keeps the performance timeline and drops the repeated summary", () => {
    const html = page("performance");
    expect(html).toContain("Session timeline");
    expect(html).not.toContain("Peak memory");
    expect(html).toContain("Growth per minute");
  });

  it("distinguishes plotted intervals from the raw peak and keeps the median available", () => {
    const html = page("overview");
    expect(html).toContain("Median response");
    expect(html).toContain("Peak interval");
    expect(html).not.toContain("Session peak");
  });

  it("shows retained coverage and never treats a clean sample as a verified release", () => {
    const html = page("overview", { ...demoReport, kept: 500, app: null, findings: [], network: { ...demoReport.network, failed: 0 } });
    expect(html).toContain("500 of 561");
    expect(html).not.toMatch(/Needs attention|Healthy|All clear|Verified/);
  });

  it("compares saved sessions without live data and only compares like apps", () => {
    const snap = buildSnapshot(demoReport, { id: "a", label: "Earlier", createdAt: 1 });
    const newer = { ...snap, id: "b", label: "Later", totals: { ...snap.totals, failed: snap.totals.failed + 2 } };
    const compare = (current: typeof snap) => renderToStaticMarkup(
      <SnapshotCompare report={null} snapshots={[snap, current]} onDelete={vi.fn()} />,
    );
    const html = compare(newer);
    for (const label of ["Before", "After", "Change", "+2", "Cold start", "Delete session Earlier"]) expect(html).toContain(label);
    expect(compare({ ...newer, app: { ...snap.app!, package: "other" } })).not.toContain("Cold start");
  });
});
