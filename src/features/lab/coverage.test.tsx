import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { Lab, LabRun } from "./types";
import { changeImpact, coverage, type Sample } from "./coverage";

vi.mock("../../lib/tauri", () => ({ invoke: vi.fn(), isTauri: false }));
vi.stubGlobal("window", {});

const { CoveragePanel } = await import("./CoveragePanel");
const { CoverageCanvas } = await import("./CoverageCanvas");
const last: LabRun = {
  ok: true, passed: 1, failed: 0, errored: 0, skipped: 0, startedAt: 101, durationMs: 50, revisionMatches: true,
  runContext: { testRevision: "v1", apk: "v1", activeBundle: null, fixture: null, layout: null, driver: { name: "argent", version: "1" } },
};
const path = "cart.yaml";
const lab: Lab = {
  dir: "lab", problems: [], matrices: [], running: null, tests: [{ path, last, steps: 1 }],
  suites: [{ file: "suites/cart.toml", scenarios: [path] }, { file: "suites/smoke.toml", scenarios: [path] }],
};
const sample: Sample = {
  scenario: path, row: path, scope: path, profile: "device", partial: true, revision: "v1", at: 100, ms: 300, ok: true,
};

describe("coverage and performance", () => {
  it("matches affected suites and individual variants without counting shared paths twice", () => {
    const rows = coverage({ ...lab, matrices: [{ file: "matrices/cart.toml", test: path,
      rows: [{ name: "large", last }, { name: "small", last: null }] }] }, []);
    const result = changeImpact(rows, "./src/cart/view.ts\nsrc/cart/view.ts\nsrc/carton.ts\nprices.ts\nunknown\n../src/cart/x", {
      "src/cart/": ["suites/smoke.toml", "suites/cart.toml"],
      "prices.ts": ["matrices/cart.toml#large"],
      unknown: ["suites/deleted.toml"],
    });
    expect(result.paths).toHaveLength(5);
    expect(result.unmapped).toEqual(["src/carton.ts", "unknown", "../src/cart/x"]);
    expect(result.affected.size).toBe(2);
    expect(result.affected.get(rows[0].id)).toEqual(["prices.ts"]);
    expect(result.affected.get(rows[2].id)).toEqual(["src/cart/view.ts"]);
    expect(changeImpact(rows, "matrices\\cart.toml").affected.size).toBe(2);
    expect(changeImpact(rows, path).affected.size).toBe(3);
  });

  it("displays process samples and compares prior passes with verified pins only", () => {
    const run: LabRun = { ...last,
      baseline: { environment: "local", fixture: "demo", serviceRevisions: { cart: "2" }, verifiedAfter: true, versionName: null },
      resources: { cpuPercent: 0, peakRssBytes: 2097152, observedMs: 40, samples: 2 } };
    const verified = { ...sample, verified: true, cpuPercent: 0, peakRssBytes: 2097152 };
    const rows = coverage({ ...lab, tests: [{ path, last: run }] }, [verified, { ...verified, cpuPercent: 2, peakRssBytes: 1048576 },
      { ...verified, cpuPercent: 4, peakRssBytes: null }, { ...verified, cpuPercent: 99, verified: false },
      { ...verified, cpuPercent: 100, profile: "other" }, { ...verified, ok: false, cpuPercent: 100 }]);
    expect(rows[0].timing).toMatchObject({ verified: true, count: 3, priorCpu: 3, priorRss: 1048576 });
    const html = renderToStaticMarkup(<CoverageCanvas rows={rows} paths={changeImpact(rows, path).affected} scope="" onOpen={vi.fn()} />);
    for (const text of ["0.0%", "Prior 3.0%", "2.0 MiB", "Prior 1.0 MiB", "Services and fixture verified",
      "Active bundle unavailable", "1 changed file"]) expect(html).toContain(text);
  });

  it("explains a post-run inventory failure even when all device steps passed", () => {
    const run = { ...last, ok: false, failed: 1,
      baseline: { environment: "local", fixture: "demo", verifiedAfter: false, versionName: null } };
    const rows = coverage({ ...lab, tests: [{ path, last: run, steps: 1 }] }, [{ ...sample, ok: false }]);
    expect(rows[0].state).toBe("failed");
    expect(rows[0].timing).toBeUndefined();
    const html = renderToStaticMarkup(<CoverageCanvas rows={rows} scope="" onOpen={vi.fn()} />);
    expect(html).toContain("Service or fixture verification failed");
  });

  it("counts shared cases once and separates gaps, changed cases and failures", () => {
    const data = { ...lab, tests: [...lab.tests, { path: "empty.yaml", last: null, steps: 0 },
      { path: "new.yaml", last: null }, { path: "old.yaml", last: { ...last, revisionMatches: false } },
      { path: "error.yaml", last: { ...last, guard: ["blocked"] } },
      { path: "setup.yaml", last: { ...last, failureClass: "setup" as const } }] };
    const rows = coverage(data, []);
    expect(rows[0].suites).toHaveLength(2);
    expect(rows.map((r) => r.state)).toEqual(["passed", "blocked", "untested", "stale", "failed", "blocked"]);
    const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
      <CoveragePanel lab={data} onOpen={vi.fn()} />
    </QueryClientProvider>);
    expect(html).toContain("1 / 6");
    expect(html).toContain("17% passing");
    expect(html).toContain("Needs rerun");
  });

  it("uses passing samples in one profile and excludes the latest from its baseline", () => {
    const [row] = coverage(lab, [sample, { ...sample, revision: "old" }, { ...sample, profile: "other" },
      { ...sample, ok: false, ms: 3000 }, { ...sample, ms: 100 }, { ...sample, ms: 200 }]);
    expect(row.state).toBe("mixed");
    expect(row.timing).toMatchObject({ count: 3, partial: true, p50: 200, p95: 300, change: 100 });
    expect(coverage(lab, [{ ...sample, profile: null }])[0].timing).toBeUndefined();
    expect(coverage(lab, [{ ...sample, at: 110 }])[0].timing).toBeUndefined();
    expect(coverage(lab, [{ ...sample, at: 0, ms: 90 }])[0].timing).toBeUndefined();
    expect(coverage(lab, Array(30).fill(sample))[0].timing?.count).toBe(20);
  });

  it("opens the exact matrix variant and hides stale results during a run", () => {
    const file = "matrices/cart.toml";
    const data = { ...lab, suites: [], matrices: [{ file, test: path, rows: [{ name: "small", last }] }],
      runs: [{ matrix: file, row: "small", queue: [], step: 0, startedAt: 1 }] };
    expect(coverage(data, [sample])).toMatchObject([{ state: "running", timing: undefined,
      target: { id: path, matrix: file, variant: "small" } }]);
  });

  it("links a shared scenario once and compares only its measured steps on matching runs", () => {
    const current = { ...sample, scenarioAt: last.startedAt, scenarioMs: 50, requests: 0 };
    const rows = coverage(lab, [current, { ...sample, ms: 900 }, { ...current, blocked: true, ok: false },
      { ...current, at: 1, scenarioAt: 2, scenarioMs: 100 }]);
    expect(rows[0].state).toBe("passed");
    expect(rows[0].timing).toMatchObject({ latest: 50, jobMs: 300, change: -50, p50: 75, p95: 100, count: 2 });
    const html = renderToStaticMarkup(<CoverageCanvas rows={rows} scope="" onOpen={vi.fn()} />);
    expect(html.match(/marker-end=/g)).toHaveLength(2);
    expect(html.match(/aria-label="Inspect cart · cart · smoke"/g)).toHaveLength(1);
    expect(html).toContain("With setup");
    expect(html).toContain("300 ms");
    expect(html).toContain("Partial match");
    expect(rows[0].evidence.requests).toBe(0);
    expect(coverage(lab, [{ ...current, scenarioAt: 100 }])[0].timing).toBeUndefined();
    expect(coverage(lab, [{ ...current, scenarioMs: 51 }])[0].timing).toBeUndefined();
  });

  it("summarizes layers without rendering request data and suppresses outdated evidence", () => {
    const report: LabRun = { ...last, steps: [{ index: 0, kind: "await", status: "pass", requests: ["GET /private 200"] }],
      businessChecks: [{ layer: "UI", label: "Visible", expected: "1", observed: "1", status: "passed" },
        { layer: "SQL", label: "Orders", expected: "0", observed: null, status: "missing" }], ok: false, businessIncomplete: true };
    const data = { ...lab, tests: [{ path, last: report }] };
    const rows = coverage(data, []);
    expect(rows[0].evidence).toMatchObject({ requests: 1, passed: 1, total: 2 });
    const html = renderToStaticMarkup(<CoverageCanvas rows={rows} scope="" onOpen={vi.fn()} />);
    expect(html).toContain("SQL");
    expect(html).toContain("Business checks");
    expect(html).toContain("Missing business evidence");
    expect(html).not.toContain("/private");
    report.trafficTruncated = true;
    expect(coverage(data, [])[0].evidence.requests).toBeNull();
    report.revisionMatches = false;
    expect(coverage(data, [])[0].evidence).toMatchObject({ run: null, requests: null, checks: [] });
  });

  it("keeps equally named scenarios distinguishable and removes previous evidence while running", () => {
    const rows = coverage({ ...lab, tests: [{ path, last, steps: 1 }, { path: "other.yaml", last, steps: 2 }],
      runs: [{ test: path, matrix: null, step: 0, row: path, queue: [], startedAt: 120 }] }, [sample]);
    const html = renderToStaticMarkup(<CoverageCanvas rows={rows.map((r) => ({ ...r, name: "Review" }))} scope="" onOpen={vi.fn()} />);
    expect(html).toContain('aria-label="Inspect Review · cart · smoke"');
    expect(html).toContain('aria-label="Inspect Review · Tests"');
    expect(html).not.toContain("0 / 1 steps passed");
    expect(rows[0].evidence.run).toBeNull();
    expect(rows[0].timing).toBeUndefined();
  });

  it("never combines catalog attempts from different scenario scopes", () => {
    const file = "catalog/send.toml";
    const scenario = { id: "delivery", name: "Send", feature: "Orders", mode: "navigate" as const,
      requires: "", actions: [], values: {}, last: { ...last, folder: "runs/a/attempt" } };
    const data = { ...lab, tests: [], suites: [], catalog: [{ file, name: "Store", revision: "1", app: "app",
      cockpit: null, block: [], inspect_only: [], actions: [], scenarios: [scenario] }] };
    const entry = { ...sample, scenario: file, row: scenario.id, scope: "runs/a" };
    expect(coverage(data, [entry, { ...entry, scope: "runs/ab", ok: false }])).toMatchObject([
      { state: "passed", timing: { count: 1, change: null }, target: { kind: "catalog", id: file, scenario: "delivery" } },
    ]);
    Object.assign(scenario.last, { ok: false, failed: 1, businessIncomplete: true });
    expect(coverage(data, [entry])[0].state).toBe("blocked");
  });
});

it("counts each requirement once and keeps untested variants visible", async () => {
  const { requirements } = await import("./coverage");
  const catalog = [{ file: "catalog/sample.toml", name: "Shop", scenarios: [
    { id: "first", feature: "Pricing", name: "Basic", last },
    { id: "other", feature: "Pricing", name: "Discount" },
    { id: "third", feature: "Sync", name: "Retry", last },
  ] }] as Lab["catalog"];
  expect(requirements(coverage({ ...lab, catalog }, []))).toEqual([
    { name: "Shop · Pricing", passed: 1, total: 2 }, { name: "Shop · Sync", passed: 1, total: 1 },
  ]);
});
it("keeps empty requirements visible and excludes fault probes from the regression", async () => {
  const { AndroidPlan } = await import("./AndroidPlanPanel");
  const client = new QueryClient();
  client.setQueryData(["lab", "requirements", lab.dir], { revision: "v1", proposals: {}, requirements: [
    { id: "gap", title: "Uncovered rule", priority: "high", cases: [] },
    { id: "negative", title: "Deliberate failure", priority: "normal", cases: [], probe: true },
  ] });
  const html = renderToStaticMarkup(<QueryClientProvider client={client}>
    <AndroidPlan history={[]} lab={lab} cases={[]} affected={new Map()} onOpen={vi.fn()} />
  </QueryClientProvider>);
  expect(html).toContain("0 of 1 verified");
  expect(html).toContain("Uncovered rule");
  expect(html).not.toContain("Deliberate failure");
});
it("keeps a prior failure, metrics and checks out of the Android run in progress", async () => {
  const { AndroidPlan } = await import("./AndroidPlanPanel");
  const client = new QueryClient();
  const file = "catalog/a.toml";
  const active: Lab = { ...lab, running: { catalog: file, row: "preview", queue: [], matrix: null, startedAt: 200, step: 0 },
    catalog: [{ file, name: "Preview", regressions: ["preview"], fresh_install: { avd: "ProfileA" }, scenarios: [{
      id: "preview", feature: "Draft", name: "Preview", last: { ...last, ok: false, failed: 1,
        resources: { cpuPercent: 55, peakRssBytes: 1048576, observedMs: 50, samples: 2 },
        businessChecks: [{ layer: "Queue", label: "Enqueued", status: "failed", expected: "0", observed: "1" }] }
    }] }] as Lab["catalog"] };
  client.setQueryData(["lab", "requirements", lab.dir], { revision: "v1", proposals: {}, requirements: [
    { id: "review", title: "Preview", priority: "high", cases: [file + "#preview"] },
  ] });
  const html = renderToStaticMarkup(<QueryClientProvider client={client}>
    <AndroidPlan history={[]} lab={active} cases={coverage(active, [])} affected={new Map()} onOpen={vi.fn()} />
  </QueryClientProvider>);
  expect(html).toContain("Running");
  expect(html).not.toMatch(/Enqueued|Business checks|CPU 55|0\/0 checks|1 clean installs/);
  expect(html).toContain("Waiting for this run");
});
it("does not propose new routine scenarios from a generated fault", async () => {
  const { AndroidPlan } = await import("./AndroidPlanPanel");
  const client = new QueryClient();
  const file = "catalog/negative.toml";
  const source: Lab = { ...lab, catalog: [{ file, name: "Fault", revision: "rev", regressions: ["preview"],
    scenarios: [{ id: "preview", name: "Preview", feature: "Draft" }] }] as Lab["catalog"] };
  client.setQueryData(["lab", "requirements", lab.dir], { revision: "v1",
    proposals: { queue: { file, scenario: "preview", revision: "rev" } }, requirements: [
      { id: "queue", title: "Queue", priority: "normal", cases: [], probe: true,
        generate: { from: "catalog/base.toml#preview", fixture: "drift" } },
    ] });
  const html = renderToStaticMarkup(<QueryClientProvider client={client}>
    <AndroidPlan history={[]} lab={source} cases={coverage(source, [])} affected={new Map()} onOpen={vi.fn()} />
  </QueryClientProvider>);
  expect(html).not.toContain("Generate Android scenarios");
});
it("keeps deliberate faults outside the canvas and table totals, including generated proposals", () => {
  const client = new QueryClient();
  const file = "catalog/fault.toml";
  const source: Lab = {...lab, catalog:[{file,name:"Injected fault",scenarios:[{id:"fault",name:"Write twice",last:{...last,ok:false,failed:1}}]}] as Lab["catalog"]};
  client.setQueryData(["lab","requirements",lab.dir], {revision:"1",requirements:[{id:"dup",title:"Duplicate",probe:true,cases:[]}],
    proposals:{dup:{file,scenario:"fault",revision:"one"}}});
  const html=renderToStaticMarkup(<QueryClientProvider client={client}><CoveragePanel lab={source} onOpen={vi.fn()}/></QueryClientProvider>);
  expect(html).toContain("1 / 1");
  expect(html).toContain("1 fault probe excluded");
  expect(html).not.toContain("Write twice");
});

it("uses a single workspace toolbar and omits empty coverage filters", () => {
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
    <CoveragePanel lab={lab} onOpen={vi.fn()} embedded />
  </QueryClientProvider>);
  expect(html).toContain("Canvas workspace");
  expect(html).toContain("100% passing");
  expect(html).not.toMatch(/Coverage &amp; performance|Shared cases count|>Refresh<|>Failed |Needs rerun|>Blocked /);
  expect(html).toContain("Scenario details");
});

it("names each approved generated variant by its requirement without mislabeling other revisions", () => {
  const client = new QueryClient();
  const file = "catalog/plan-synthetic.toml";
  const source = { ...lab, tests: [], suites: [], catalog: [{file,name:"Preview",revision:"a",scenarios:[
    {id:"first",name:"Review",feature:"Cart",last}
  ]}] as Lab["catalog"] };
  const render = (revision: string) => {
    client.setQueryData(["lab","requirements",lab.dir], {revision:"1",requirements:[
      {id:"rotate",title:"Rotate to landscape",cases:[],generate:{from:"catalog/base.toml#first"}}
    ],proposals:{rotate:{file,scenario:"first",revision}}});
    return renderToStaticMarkup(<QueryClientProvider client={client}><CoveragePanel lab={source} onOpen={vi.fn()} /></QueryClientProvider>);
  };
  expect(render("a")).toContain('aria-label="Inspect Rotate to landscape · Preview · Cart"');
  expect(render("b")).toContain('aria-label="Inspect Review · Preview · Cart"');
});
