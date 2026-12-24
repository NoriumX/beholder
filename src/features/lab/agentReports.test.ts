import { expect, it } from "vitest";
import { labReport } from "./agentReports";
import type { Sample } from "./coverage";
import type { Lab, LabRun } from "./types";

const path = "private/cart.yaml";
const run: LabRun = {
  ok: true, passed: 1, failed: 0, errored: 0, skipped: 0, startedAt: 101, durationMs: 50, revisionMatches: true,
  runContext: { testRevision: "v1", apk: "private", activeBundle: null, fixture: null, layout: null, driver: { name: "driver", version: "1" } },
  resources: { cpuPercent: 8, peakRssBytes: 1024, samples: 3, observedMs: 40 },
  steps: [{ index: 0, kind: "await", status: "pass", requests: ["GET /private 200"] }],
  businessChecks: [{ layer: "SQLite", label: "private", expected: "private", observed: "private", status: "passed" }],
};
const lab: Lab = { dir: "private", problems: [], matrices: [], running: null, tests: [{ path, last: run, steps: 1 }] };
const sample: Sample = { scenario: path, row: path, scope: path, profile: "private", partial: false, verified: true,
  revision: "v1", at: 100, ms: 300, scenarioAt: 101, scenarioMs: 50, ok: true };
const history = [sample, { ...sample, at: 1, scenarioAt: 2, scenarioMs: 100, cpuPercent: 12, peakRssBytes: 2048 }];
function handle(data = lab) {
  const { report } = labReport(data, history, { kind: "coverage", args: {} });
  if (!report || !("cases" in report) || !report.cases) throw new Error("Expected coverage");
  expect(JSON.stringify(report)).not.toContain("private");
  return report.cases[0].caseId;
}

it("shares summary evidence using the same history as the canvas", () => {
  const args = { caseId: handle() };
  const audit = labReport(lab, history, { kind: "audit", args });
  const compare = labReport(lab, history, { kind: "compare", args });
  expect(audit.report).toMatchObject({ state: "passed", requests: 1,
    layers: expect.arrayContaining([expect.objectContaining({ layer: "SQLite", passed: 1 })]) });
  expect(compare.report).toMatchObject({ comparison: "verified", changePercent: -50,
    passingSamples: 2, p50Ms: 75, p95Ms: 100, previousCpuMedian: 12, peakRssBytes: 1024 });
  expect(JSON.stringify([audit, compare])).not.toContain("private");
  expect(labReport(lab, [sample, { ...history[1], profile: "other" }], { kind: "compare", args }).report)
    .toMatchObject({ comparison: "insufficient", changePercent: null });
  expect(labReport(lab, history.map((s) => ({ ...s, partial: true })), { kind: "compare", args }).report)
    .toMatchObject({ comparison: "exploratory" });
});

it("keeps a completed draft separate while the order with the same row ID recovers", () => {
  const row = "checkout";
  const catalog = ["pickup", "order"].map((name) => ({
    name, file: `catalog/${name}.toml`, revision: "v1", app: "app", cockpit: null, block: [], inspect_only: [], actions: [],
    scenarios: [{ id: row, name, feature: "Checkout", requires: "", mode: "navigate" as const, actions: [], values: {},
      last: name === "pickup" ? run : { ...run, businessChecks: [
        { layer: "Recovery" as const, label: "Recovery writes", expected: "0", observed: "0", status: "passed" as const },
      ] } }],
  }));
  const runs = catalog.map(({ file }) => ({ catalog: file, matrix: null, row, queue: [], step: 1, startedAt: 200 }));
  const data: Lab = { ...lab, tests: [], catalog, runs };
  const lookup = (file: string) => {
    const { report } = labReport(data, [], { kind: "coverage", args: { file, row } });
    if (!report || !("cases" in report) || !report.cases) throw new Error("Expected coverage");
    expect(report.cases).toMatchObject([{ state: "running", checks: 0 }]);
    return report.cases[0].caseId;
  };
  const [pickup, order] = catalog.map(({ file }) => lookup(file));
  expect(pickup).not.toBe(order);
  const audit = (caseId: string) => labReport(data, [], { kind: "audit", args: { caseId } }).report;
  data.runs = [runs[1]];
  expect(audit(pickup)).toMatchObject({ state: "passed", layers: expect.arrayContaining([
    expect.objectContaining({ layer: "SQLite", passed: 1 }), expect.objectContaining({ layer: "Recovery", total: 0 }),
  ]) });
  expect(audit(order)).toMatchObject({ state: "running", evidence: false, requests: null });
  data.runs = [];
  data.catalog = [...catalog].reverse();
  expect(audit(order)).toMatchObject({ state: "passed", layers: expect.arrayContaining([
    expect.objectContaining({ layer: "Recovery", passed: 1 }), expect.objectContaining({ layer: "SQLite", total: 0 }),
  ]) });
});

it("isolates handles by folder and omits stale evidence", () => {
  const args = { caseId: handle() };
  const stale = { ...lab, tests: [{ path, last: { ...run, revisionMatches: false } }] };
  expect(labReport(stale, history, { kind: "audit", args }).report).toMatchObject({ state: "stale", evidence: false, requests: null });
  expect(labReport({ ...lab, dir: "other" }, history, { kind: "audit", args })).toMatchObject({ error: expect.stringMatching(/.+/) });
  expect(labReport(lab, history, { kind: "coverage", args: { row: "alone" } })).toMatchObject({ error: expect.stringMatching(/.+/) });
});

it("triages the first failed layer without exposing raw steps or treating old runs as failures", () => {
  const failed: LabRun = { ...run, ok: false, failed: 1, passed: 0,
    steps: [{ index: 3, kind: "assert", status: "fail", reason: "private" }],
    businessChecks: [{ layer: "HTTP", label: "private", expected: "private", observed: "private", status: "failed" }] };
  const diagnosis = (patch: Partial<LabRun>) => {
    const data = { ...lab, tests: [{ path, last: { ...failed, ...patch } }] };
    return labReport(data, [], { kind: "diagnose", args: { caseId: handle(data) } }).report;
  };
  expect(diagnosis({})).toMatchObject({ category: "business", stepIndex: 3, layer: "HTTP" });
  expect(JSON.stringify(diagnosis({}))).not.toContain("private");
  expect(diagnosis({ failureClass: "driver" })).toMatchObject({ category: "driver" });
  expect(diagnosis({ failureClass: "setup" })).toMatchObject({ category: "setup" });
  expect(diagnosis({ guard: ["private"] })).toMatchObject({ category: "guard" });
  expect(diagnosis({ businessIncomplete: true })).toMatchObject({ category: "evidence" });
  expect(diagnosis({ revisionMatches: false })).toMatchObject({ category: "revision", layer: null, stepIndex: null });
});

it("distinguishes observed draft activity from a failed fixture lookup", () => {
  const before = { runId: "private", revision: "v1", orders: 0, outbox: 0, pending: 0, enqueued: 0 };
  const diagnosis = (after: typeof before | null, layer: "Queue" | "SQL" = "Queue", patch: Partial<LabRun> = {}) => {
    const last: LabRun = { ...run, ok: false, failed: 1, failureClass: "unknown",
      attempt: { id: before.runId, profile: "private", serial: null, startedAt: 1, finishedAt: 200, status: "failed" },
      steps: [{ index: 14, kind: "fixture", status: "fail" }],
      baseline: { environment: "local", fixture: "demo", verifiedAfter: false, versionName: null, draft: { before, after } },
      businessChecks: [{ layer, label: "private", expected: "0", observed: after ? "1" : null, status: after ? "failed" : "missing" }],
      ...patch };
    const data = { ...lab, tests: [{ path, last }] };
    return labReport(data, [], { kind: "diagnose", args: { caseId: handle(data) } }).report;
  };
  const drained = { ...before, enqueued: 1 };
  expect(diagnosis(drained)).toMatchObject({ category: "business", layer: "Queue", stepIndex: 14 });
  expect(JSON.stringify(diagnosis(drained))).not.toContain("private");
  expect(diagnosis({ ...before, orders: 1 }, "SQL")).toMatchObject({ category: "business", layer: "SQL" });
  expect(diagnosis(null)).toMatchObject({ category: "setup" });
  expect(diagnosis({ ...drained, revision: "other" })).toMatchObject({ category: "setup" });
  expect(diagnosis({ ...drained, runId: "other" })).toMatchObject({ category: "setup" });
  expect(diagnosis(drained, "Queue", { attempt: undefined })).toMatchObject({ category: "setup" });
  expect(diagnosis(drained, "Queue", { failureClass: "setup" })).toMatchObject({ category: "setup" });
  expect(diagnosis(drained, "Queue", { guard: ["private"] })).toMatchObject({ category: "guard" });
});

it("recommends a scoped repair by handle only for an eligible catalog failure", () => {
  const before = { runId: "private", revision: "v1", orders: 0, outbox: 0, pending: 0, enqueued: 0 };
  const last: LabRun = { ...run, ok: false, failed: 1, canIsolateDraft: true,
    attempt: { id: "private", profile: "private", serial: null, startedAt: 1, finishedAt: 200, status: "failed" },
    baseline: { environment: "private", fixture: "private", verifiedAfter: false, versionName: null,
      draft: { before, after: { ...before, enqueued: 2 } } },
    businessChecks: [{ layer: "Queue", label: "private", expected: "0", observed: "2", status: "failed" }] };
  const data: Lab = { ...lab, tests: [], catalog: [{ file: "cart.toml", name: "Cart", app: "app", revision: "v1", cockpit: null,
    actions: [], block: [], inspect_only: [], scenarios: [{ id: "cart", name: "Cart", mode: "navigate",
      feature: "Draft", requires: "private", values: {}, actions: [], last }] }] };
  const args = { caseId: handle(data) };
  const diagnosis = () => labReport(data, [], { kind: "diagnose", args }).report;
  const resolve = () => labReport(data, [], { kind: "repair", args });
  expect(diagnosis()).toMatchObject({ repair: { tool: "beholder_lab_propose_repair", enqueued: 2, pending: 0 } });
  expect(JSON.stringify(diagnosis())).not.toContain("private");
  expect(resolve().report).toMatchObject({ file: "cart.toml", row: "cart", revision: "v1", attempt: "private" });
  last.guard = ["private"];
  expect(resolve()).toHaveProperty("error");
  last.guard = [];
  last.canIsolateDraft = false;
  expect(diagnosis()).not.toHaveProperty("repair");
  expect(resolve()).toHaveProperty("error");
});

it("maps changed paths to session handles and keeps unmapped input positions visible", () => {
  const request = { kind: "impact" as const, args: { paths: ["./src/cart.ts", "unknown", "src/cart.ts"] } };
  const report = labReport(lab, history, request, { "src/": [path] }).report;
  expect(report).toMatchObject({ total: 1, cases: [{ caseId: handle(), indexes: [0, 2] }], unmapped: [1] });
  expect(JSON.stringify(report)).not.toContain("private");
  for (const invalid of ["../outside", "/absolute", "C:/test", "two\nfiles", "dir/../file"]) {
    expect(labReport(lab, [], { kind: "impact", args: { paths: [invalid] } })).toMatchObject({ error: expect.stringMatching(/.+/) });
  }
});

it("models only explicitly selected source sites and distinguishes assumptions from evidence", () => {
  const client = { file: "private/client.ts", lines: [2], changed: true, revision: "a".repeat(40), status: "review" };
  const review = { version: 1, parser: "5.7.1", client, service: { ...client, file: "private/service.ts" } };
  const args = { review, clientLine: 2, serviceLine: 2, strategy: "per-request" as const, retryLimit: 2 };
  const result = labReport(lab, [], { kind: "repository", args });
  expect(result.report).toMatchObject({ hypothetical: true,
    reproduction: { version: 1, kind: "retry-fixture", lost: 1, expectedRows: 1 }, outcomes: [
    { duplicate: false }, { duplicate: true }, { committedRows: 3, duplicate: true },
  ] });
  expect(JSON.stringify(result)).not.toContain("private");
  expect(labReport(lab, [], { kind: "repository", args: { ...args, strategy: "per-id" } }).report)
    .toMatchObject({ reproduction: null, outcomes: [{ duplicate: false }, { duplicate: false }, { duplicate: false }] });
  for (const patch of [{ clientLine: 7 }, { retryLimit: 4 }, { review: { ...review, source: "private" } }]) {
    expect(labReport(lab, [], { kind: "repository", args: { ...args, ...patch } })).toMatchObject({ error: expect.stringMatching(/.+/) });
  }
});
