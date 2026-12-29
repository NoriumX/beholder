import { beforeEach, expect, it, vi } from "vitest";
import { invoke } from "../../lib/tauri";
import { explain } from "./quality";
import { coverage } from "./coverage";
import { compareBuilds, matrix, planCases, runPlan, soak, suggest, type Inventory } from "./androidPlan";
import type { Lab, LabRun, BusinessCheck } from "./types";
import type { CatalogModule } from "./catalog";

vi.mock("../../lib/tauri", () => ({ invoke: vi.fn() }));
const ref = "catalog/a.toml#view";
const spec: Inventory = { revision: "one", requirements: [
  { id: "empty", title: "No case", priority: "high", cases: [] },
  { id: "review", title: "Review", priority: "normal", cases: [ref] },
  { id: "shared", title: "Shared", priority: "high", cases: [ref, "catalog/b.toml#view"] },
], proposals: {} };
function result(id: string): LabRun {
  const state = { runId: id, revision: "zero", orders: 0, pending: 0, outbox: 0, enqueued: 0 };
  const layers: BusinessCheck["layer"][] = ["UI", "HTTP", "SQLite", "Events", "SQL", "Queue"];
  return { ok: true, passed: 7, failed: 0, skipped: 0, errored: 0, startedAt: 12, durationMs: 40, revisionMatches: true, guard: [],
    attempt: { id, status: "passed", profile: "Lab", serial: "emulator-5554", startedAt: 10, finishedAt: 55 },
    baseline: { draft: { before: state, after: state }, verifiedAfter: true, versionName: "1", environment: "local", fixture: "demo", serviceRevisions: { data: "1" } },
    businessChecks: layers.map((layer) => ({ layer, label: "review", expected: "0", observed: "0", status: "passed" })),
    runContext: { apk: "a".repeat(64), activeBundle: "b".repeat(64), bundleAfterLaunch: "b".repeat(64), appStart: "cold",
      fixture: "demo", testRevision: "steps", driver: { name: "local", version: "1" }, layout: { width: 500, height: 800, densityDpi: 180 } } };
}
function catalog(last?: LabRun): CatalogModule {
  return { file: "catalog/a.toml", name: "A", revision: "r1", regressions: ["view"], app: "dev.example.preview",
    block: ["/submit"], inspect_only: ["submit"], actions: [], cockpit: null, version_name: "1",
    local: { environment: "local", services: ["data"], fixture: { id: "demo", service: "data", scoped_draft: true, draft_revision: "zero", service_revisions: { data: "1" } } },
    fresh_install: { avd: "Lab", apk: "a.apk", version_code: 1 },
    scenarios: [{ id: "view", name: "View", feature: "Draft", requires: "Local", mode: "navigate", values: {}, actions: [], expect: { within_ms: 100 }, last }] };
}
const lab = (last?: LabRun): Lab => ({ dir: "lab", problems: [], running: null, tests: [], matrices: [], catalog: [catalog(last)] });
const rows = (l: Lab, inventory = spec) => matrix(l, coverage(l, []), inventory, new Map());
const calls = vi.mocked(invoke);
beforeEach(() => calls.mockReset());
it("keeps gaps in the denominator and never promotes an incomplete or stale pass", () => {
  const cases = rows(lab(result("ok")));
  expect(cases.map((r) => r.id).sort()).toEqual(["empty", "review", "shared"]);
  expect(cases.find((r) => r.id === "empty")?.status).toBe("unmapped");
  expect(cases.find((r) => r.id === "shared")?.status).toBe("missing");
  expect(cases.find((r) => r.id === "review")?.status).toBe("passed");
  for (const patch of [{ trafficTruncated: true }, { guard: ["blocked"] }, { businessChecks: [] }, { revisionMatches: false }]) {
    expect(rows(lab({ ...result("a"), ...patch })).some((r) => r.status === "passed")).toBe(false);
  }
});
it("ranks affected and failed cases, deduplicates and isolates failed reruns", () => {
  const run = result("bad");
  run.ok = false;
  run.failed = 1;
  run.attempt!.status = "failed";
  run.businessChecks![5].status = "failed";
  const l = lab(run);
  const records = matrix(l, coverage(l, []), spec, new Map([[JSON.stringify(["catalog/a.toml","view"]), ["src/cart"]]]));
  expect(records[0].advice).toMatch(/Queue/);
  for (const filter of ["all", "failed", "affected", "high"] as const) expect(planCases(records, filter)).toHaveLength(1);
  expect(planCases(rows(lab()), "failed")).toEqual([]);
  expect(planCases(rows(lab()), "affected")).toEqual([]);
  l.catalog![0].regressions = [];
  expect(planCases(rows(l), "all")).toEqual([]);
});
it("proposes only uncovered variations of a guarded seed and tracks approval", () => {
  const suggestions = suggest(catalog(), "view", spec.requirements);
  expect(suggestions.map((s) => s.generate?.exercise)).toContain("resume");
  expect(suggest(catalog(), "view", suggestions)).toEqual([]);
  expect(suggest({ ...catalog(), regressions: [] }, "view", [])).toEqual([]);
  const first = suggestions[0];
  const pending = { ...spec, requirements: [first], proposals: { [first.id]: { file: "catalog/generated.toml", revision: "v1", scenario: "view" } } };
  expect(rows(lab(), pending)[0].status).toBe("proposed");
  expect(planCases(rows(lab(), pending), "all")).toEqual([]);
});
it("compares different builds only under matching verified conditions", () => {
  const a = catalog(result("a")), b = catalog(result("b"));
  expect(compareBuilds(a, b, "view")).toBeNull();
  const candidate = b.scenarios[0].last!;
  candidate.runContext!.apk = "c".repeat(64);
  candidate.durationMs = 60;
  expect(compareBuilds(a, b, "view")).toMatchObject({ change: 50, outcome: "passed" });
  candidate.ok = false;
  candidate.failed = 1;
  candidate.attempt!.status = "failed";
  candidate.businessChecks![0].status = "failed";
  expect(compareBuilds(a, b, "view")).toMatchObject({ outcome: "regression", change: null });
  candidate.baseline!.draft!.after = { ...candidate.baseline!.draft!.before, runId: "different" };
  expect(compareBuilds(a, b, "view")).toBeNull();
  candidate.baseline!.draft!.after = candidate.baseline!.draft!.before;
  candidate.runContext!.layout!.width++;
  expect(compareBuilds(a, b, "view")).toBeNull();
});
it("reports tail latency, instability and missing timings separately", () => {
  expect(soak([40, 10, 20, 30], 1, 2)).toEqual({ p50: 25, p95: 40, passed: 4, failed: 1, blocked: 2, unstable: true });
  expect(soak([], 0, 1).p95).toBeNull();
});
it("requires an exact attempt and a matching plan before scheduling each clean install", async () => {
  const list = planCases(rows(lab()), "all");
  const start = () => runPlan("lab", spec.revision, list, 2, new AbortController().signal, vi.fn());
  calls.mockResolvedValueOnce("new").mockResolvedValueOnce({ dir: "lab" }).mockResolvedValueOnce(lab(result("old")));
  await expect(start()).rejects.toThrow(/attempt/i);
  expect(calls.mock.calls[0]).toEqual(["lab_catalog_run", expect.objectContaining({ regressionDir: "lab", planRevision: "one", scenarios: ["view"] })]);
  calls.mockReset();
  for (const id of ["new", "next"]) {
    const run = result(id);
    if (id === "next") run.runContext!.apk = "f".repeat(64);
    calls.mockResolvedValueOnce(id).mockResolvedValueOnce({ dir: "lab" }).mockResolvedValueOnce(lab(run));
  }
  await expect(start()).rejects.toThrow(/changed/i);
  await expect(runPlan("lab", "one", list, 21, new AbortController().signal, vi.fn())).rejects.toThrow();
});
it("never folds a deliberate queue fault into ordinary coverage or continues through drift", async () => {
  const r = { id: "probe", title: "Injected failure", priority: "high" as const, cases: [], probe: true, generate: { from: ref, fixture: "other" } };
  const inv = { ...spec, requirements: [r], proposals: { probe: { file: "catalog/a.toml", scenario: "view", revision: "r1" } } };
  const data = rows(lab(), inv);
  expect(planCases(data, "all")).toEqual([]);
  const list = planCases(data, "probes");
  expect(list).toHaveLength(1);
  const failed = result("first");
  failed.baseline!.verifiedAfter = false;
  failed.ok = false;
  failed.businessChecks![5].status = "failed";
  calls.mockResolvedValueOnce("first").mockResolvedValueOnce({ dir: "lab" }).mockResolvedValueOnce(lab(failed));
  const progress = vi.fn();
  await expect(runPlan("lab", "one", list, 2, new AbortController().signal, progress)).rejects.toThrow(/paused/i);
  expect(progress).toHaveBeenLastCalledWith([expect.objectContaining({ state: "failed", layers: ["Queue"] })]);
  expect(calls).toHaveBeenCalledTimes(3);
});
it("points to a broken GET before missing downstream screen events", () => {
  const run = result("bad");
  run.ok = false;
  run.failed = 1;
  run.attempt!.status = "failed";
  const failure = { layer: "HTTP" as const, status: "failed" as const, expected: "HTTP 200 × 1" };
  run.businessChecks!.push({ ...failure, label: "POST #1", observed: "HTTP 200 × 3" });
  for (const reason of ["Disconnected", "Timeout", "HTTP 500"]) {
    run.businessChecks![7] = { ...failure, label: "GET #6", observed: reason + " × 1" };
    expect(rows(lab(run))[0].advice).toContain("GET #6");
  }
});
it("keeps a probe out of normal runs and coverage even if a requirement links it", () => {
  const inv: Inventory = {
    revision: "p",
    proposals: { queue: { file: "catalog/a.toml", scenario: "view", revision: "r1" } },
    requirements: [
      { id: "queue", title: "Injected failure", priority: "high", cases: [], probe: true, generate: { from: "catalog/base.toml#view", fixture: "bad" } },
      { id: "review", title: "Review", priority: "high", cases: [ref] },
      { id: "child", title: "Derived", priority: "high", cases: [], generate: { from: ref, exercise: "resume" } },
    ],
  };
  const data = rows(lab(result("ok")), inv);
  expect(data.find(r => r.id === "review")?.status).toBe("missing");
  expect(data.find(r => r.id === "child")?.status).toBe("missing");
  expect(planCases(data, "all")).toEqual([]);
  expect(planCases(data, "probes")).toHaveLength(1);
});
it("shows the failed queue check instead of announcing a paused batch after its last attempt", async () => {
  const run = result("one");
  run.ok = false;
  run.attempt!.status = "failed";
  run.baseline!.verifiedAfter = false;
  run.businessChecks![5] = { layer: "Queue", label: "Enqueued", status: "failed", expected: "0", observed: "1" };
  calls.mockResolvedValueOnce("one").mockResolvedValueOnce({ dir: "lab" }).mockResolvedValueOnce(lab(run));
  await expect(runPlan("lab", "one", planCases(rows(lab()), "all"), 1, new AbortController().signal, vi.fn()))
    .rejects.toThrow(/Queue.*expected 0.*observed 1/);
});
it("pins a campaign to each round and stops a stress run when its time budget is exceeded", async () => {
  const list = planCases(rows(lab()), "all");
  calls.mockResolvedValueOnce("new").mockResolvedValueOnce({ dir: "lab" }).mockResolvedValueOnce(lab(result("new")));
  await expect(runPlan("lab","one",list,30,new AbortController().signal,vi.fn(),{mode:"stability", maxMs:35})).rejects.toThrow(/budget/);
  expect(calls.mock.calls[0][1]).toMatchObject({campaign:{mode:"stability",slot:1,round:1,total:30}});
  expect(calls).toHaveBeenCalledTimes(3);
});
it("keeps quarantined cases out of automatic plans without granting coverage",()=>{
  const inv={...spec,quarantine:[{ref,revision:"r1",reason:"Repeatable on one profile"}]};
  const source=lab(result("one"));
  const data=matrix(source,coverage(source,[]),inv,new Map());
  expect(data.find(r=>r.id==="review")?.status).toBe("quarantined");
  expect(planCases(data,"all")).toHaveLength(0);
  expect(planCases(data,"quarantine")).toHaveLength(1);
  expect(planCases(rows(lab()),"changed")).toHaveLength(1);
});
it("retries only verified clean failures and keeps both attempts visible",async()=>{
  const first=result("first");
  first.ok=false;
  first.failed=1;
  first.attempt!.status="failed";
  first.businessChecks![0].status="failed";
  for (const run of [first,result("second")]) calls.mockResolvedValueOnce(run.attempt!.id).mockResolvedValueOnce({dir:"lab"}).mockResolvedValueOnce(lab(run));
  const progress=vi.fn();
  await runPlan("lab","one",planCases(rows(lab()),"all"),1,new AbortController().signal,progress,{mode:"all",retries:1});
  expect(progress.mock.calls[progress.mock.calls.length-1][0].map((a:{state:string})=>a.state)).toEqual(["failed","passed"]);
  const campaignId=(index:number)=>(calls.mock.calls[index][1] as {campaign:{id:string}}).campaign.id;
  expect(campaignId(3)).not.toBe(campaignId(0));
  calls.mockReset();
  first.guard=["blocked"];
  calls.mockResolvedValueOnce("first").mockResolvedValueOnce({dir:"lab"}).mockResolvedValueOnce(lab(first));
  await expect(runPlan("lab","one",planCases(rows(lab()),"all"),1,new AbortController().signal,vi.fn(),{mode:"all",retries:1})).rejects.toThrow();
  expect(calls).toHaveBeenCalledTimes(3);
});
it("invalidates a verified result after its APK changes and keeps it in the change scope",()=>{
  const l=lab(result("current"));
  const list=matrix(l,coverage(l,[]),{...spec,buildChanges:[ref]},new Map());
  expect(list.find(r=>r.id==="review")?.status).toBe("stale");
  expect(planCases(list,"changed")).toHaveLength(1);
});
it("keeps an interrupted launch out of the defect count and reports the setup failure",async()=>{
  const interrupted=result("failed");
  interrupted.ok=false;
  interrupted.failed=1;
  interrupted.attempt!.status="failed";
  interrupted.attempt!.error="adb emu avd name: Connection refused";
  interrupted.runContext!.activeBundle=null;
  interrupted.runContext!.bundleAfterLaunch=undefined;
  interrupted.businessChecks![0].status="failed";
  const review=rows(lab(interrupted)).find(r=>r.id==="review")!;
  expect(explain(interrupted)?.layer).toBe("Setup");
  expect(review.status).toBe("blocked");
  expect(review.advice).toContain("Connection refused");
  calls.mockResolvedValueOnce("failed").mockResolvedValueOnce({dir:"lab"}).mockResolvedValueOnce(lab(interrupted));
  await expect(runPlan("lab","one",planCases(rows(lab()),"all"),1,new AbortController().signal,vi.fn(),{mode:"all",retries:1})).rejects.toThrow("Connection refused");
  expect(calls).toHaveBeenCalledTimes(3);
});
