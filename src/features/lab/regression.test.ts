import { beforeEach, expect, it, vi } from "vitest";
import { invoke } from "../../lib/tauri";
import { regress } from "./regression";
import type { BusinessCheck, LabRun } from "./types";

vi.mock("../../lib/tauri", () => ({ invoke: vi.fn() }));

const scope = { regressionDir: "lab", revision: "v1", file: "shop", scenario: "cart", delayMs: 0 };
const layers: BusinessCheck["layer"][] = ["UI", "HTTP", "SQLite", "Events", "SQL", "Queue"];
function report(id: string): LabRun {
  const draft = { runId: id, revision: "v1", orders: 0, outbox: 0, pending: 0, enqueued: 0 };
  const start = Number(id) * 100;
  return {
    ok: true, passed: 5, failed: 0, skipped: 0, errored: 0, startedAt: start + 10, durationMs: 60, revisionMatches: true,
    attempt: { id, status: "passed", profile: "demo", serial: "emulator-5600", startedAt: start, finishedAt: start + 100 },
    baseline: { environment: "demo", fixture: "v1", versionName: "1", verifiedAfter: true, draft: { before: draft, after: draft } },
    runContext: { apk: "apk", activeBundle: null, fixture: "v1", appStart: "cold", layout: null, testRevision: "plan", driver: { name: "demo", version: "1" } },
    businessChecks: layers.map((layer) => ({ layer, label: layer, expected: "0", observed: "0", status: "passed" })),
  };
}

const calls = vi.mocked(invoke);
const starts = () => calls.mock.calls.filter(([name]) => name === "lab_catalog_run");
const progress = vi.fn();
const run = (signal = new AbortController().signal, delayMs = 0) => regress({ ...scope, delayMs }, signal, progress, vi.fn());
const idle = { dir: "lab", runs: [] };
function queue(id: string, last = report(id), revision = scope.revision) {
  calls.mockResolvedValueOnce(id).mockResolvedValueOnce(idle).mockResolvedValueOnce({
    ...idle, catalog: [{ file: scope.file, revision, scenarios: [{ id: scope.scenario, last }] }],
  });
}

beforeEach(() => { calls.mockReset(); progress.mockReset(); });

it("pairs distinct clean installs without inferring a startup bundle", async () => {
  queue("1");
  queue("2");
  await run();
  expect(starts()).toHaveLength(2);
  expect(starts()[1][1]).toEqual({ regressionDir: "lab", revision: "v1", file: "shop", scenarios: ["cart"], address: "", serial: "" });
  expect(progress).toHaveBeenLastCalledWith("2 of 2 drafts passed · Startup bundle unverified");
});

it("waits for the scheduled start and rejects a duplicate read despite passing UI steps", async () => {
  vi.useFakeTimers();
  try {
    queue("1");
    const second = report("2");
    second.businessChecks!.push({ layer: "HTTP", label: "GET #1", expected: "HTTP 200 × 1", observed: "HTTP 200 × 2", status: "failed" });
    queue("2", second);
    const result = expect(run(undefined, 300_000)).rejects.toThrow(/stopped/);
    await vi.advanceTimersByTimeAsync(299_999);
    expect(starts()).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(1);
    await result;
    expect(starts()).toHaveLength(2);
    expect(progress).toHaveBeenLastCalledWith("Clean install 2 of 2");
  } finally {
    vi.useRealTimers();
  }
});

it("does not schedule a second run on stale, incomplete, foreign or failed evidence", async () => {
  for (const patch of [{ ok: false }, { guard: ["blocked"] }, { businessChecks: report("1").businessChecks!.slice(1) },
    { baseline: report("2").baseline }, { revisionMatches: false }, { attempt: report("2").attempt }]) {
    calls.mockReset();
    queue("1", { ...report("1"), ...patch });
    await expect(run()).rejects.toThrow(/stopped/);
    expect(starts()).toHaveLength(1);
  }
});

it("rejects swapped catalogs, repeated attempts and changed builds", async () => {
  queue("1", report("1"), "v2");
  await expect(run()).rejects.toThrow(/changed/);
  queue("1");
  queue("1");
  await expect(run()).rejects.toThrow(/stopped/);
  calls.mockReset();
  queue("1");
  const changed = report("2");
  changed.runContext!.apk = "different";
  queue("2", changed);
  await expect(run()).rejects.toThrow(/comparable/);
});

it("cancels a delayed start and leaves a running install under normal Stop control", async () => {
  const before = new AbortController();
  const pending = run(before.signal, 60_000);
  before.abort();
  await pending;
  expect(calls).not.toHaveBeenCalled();
  const during = new AbortController();
  calls.mockResolvedValueOnce("1");
  const active = run(during.signal);
  during.abort();
  await active;
  expect(calls).toHaveBeenCalledTimes(1);
});

const partner = { file: "other", revision: "v2", scenario: "delivery", profile: "second" };
const paired = { ...scope, profile: "demo", partner };
function pair(first = "1", second = "2") {
  const other = report(second);
  other.attempt!.profile = partner.profile;
  other.attempt!.serial = "emulator-5602";
  return { ...idle, catalog: [paired, partner].map((draft, i) => ({
    ...draft, parallelInstall: true, fresh_install: { avd: draft.profile }, regressions: [draft.scenario],
    scenarios: [{ id: draft.scenario, last: i ? other : report(first) }],
  })) };
}

function overlappingPair(a: string, b: string) {
  const lab = pair(a, b);
  const [left, right] = lab.catalog.map((m) => m.scenarios[0].last);
  left.attempt!.finishedAt = right.attempt!.finishedAt;
  left.startedAt = right.startedAt - 20;
  return lab;
}

it("stops before the next round when only setup overlaps or the scenario evidence is invalid", async () => {
  for (const change of [
    (run: LabRun) => { run.durationMs = 20; },
    (run: LabRun) => { run.durationMs = 0; },
    (run: LabRun) => { run.durationMs = 150; },
    (run: LabRun) => { run.startedAt = Number.NaN; },
    (run: LabRun) => { run.attempt!.serial = "emulator-5602"; },
    (run: LabRun) => { run.attempt!.serial = null; },
  ]) {
    calls.mockReset();
    const lab = overlappingPair("1", "2");
    change(lab.catalog[0].scenarios[0].last);
    calls.mockResolvedValueOnce(pair()).mockResolvedValueOnce("1").mockResolvedValueOnce("2")
      .mockResolvedValueOnce(idle).mockResolvedValueOnce(lab);
    await expect(regress(paired, new AbortController().signal, progress, vi.fn())).rejects.toThrow(/overlap|devices/);
    expect(starts()).toHaveLength(2);
  }
});

it.each([
  ["a", "Startup bundle matched"],
  ["b", "Startup bundles differ"],
  [null, "Startup bundle unverified"],
])("compares startup evidence across profiles with partner %s", async (partnerBundle, status) => {
  calls.mockResolvedValueOnce(pair());
  for (const [a, b] of [["1", "2"], ["3", "4"]]) {
    const lab = overlappingPair(a, b);
    lab.catalog.forEach((module, i) => {
      const digest = (i ? partnerBundle : "a")?.repeat(64) ?? null;
      Object.assign(module.scenarios[0].last.runContext!, { activeBundle: digest, bundleAfterLaunch: digest });
    });
    calls.mockResolvedValueOnce(a).mockResolvedValueOnce(b).mockResolvedValueOnce(idle).mockResolvedValueOnce(lab);
  }
  await regress(paired, new AbortController().signal, progress, vi.fn());
  expect(progress).toHaveBeenLastCalledWith(`4 of 4 drafts passed · ${status} · Scenario overlap 40 ms / 40 ms`);
});

it("schedules two parallel rounds and waits for both reports before starting the next pair", async () => {
  vi.useFakeTimers();
  try {
    calls.mockResolvedValueOnce(pair());
    for (const [a, b] of [["1", "2"], ["3", "4"]]) {
      const lab = overlappingPair(a, b);
      lab.catalog[0].scenarios[0].last.durationMs = a === "1" ? 60 : 50;
      calls.mockResolvedValueOnce(a).mockResolvedValueOnce(b)
        .mockResolvedValueOnce({ ...idle, runs: [{ catalog: partner.file, row: partner.scenario, regression: { id: b } }] })
        .mockResolvedValueOnce(idle).mockResolvedValueOnce(lab);
    }
    const result = regress({ ...paired, delayMs: 300000 }, new AbortController().signal, progress, vi.fn());
    await vi.advanceTimersByTimeAsync(299999);
    expect(starts()).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(1500);
    expect(starts()).toHaveLength(2);
    await vi.advanceTimersByTimeAsync(1501);
    await result;
    expect(starts().map(([, args]) => args)).toEqual(["1", "3"].flatMap((id) => [
      expect.objectContaining({ file: scope.file, regressionPartner: partner.file }),
      expect.objectContaining({ file: partner.file, revision: "v2", scenarios: ["delivery"], regressionPeer: id }),
    ]));
    expect(progress).toHaveBeenLastCalledWith("4 of 4 drafts passed · Startup bundle unverified · Scenario overlap 40 ms / 30 ms");
  } finally {
    vi.useRealTimers();
  }
});

it("rejects a stale or shared profile before boot and stops on a duplicate in the partner", async () => {
  const start = () => regress(paired, new AbortController().signal, progress, vi.fn());
  for (const change of [{ revision: "changed" }, { fresh_install: { avd: "DEMO" } }, { regressions: [] }]) {
    const lab = pair();
    Object.assign(lab.catalog[1], change);
    calls.mockResolvedValueOnce(lab);
    await expect(start()).rejects.toThrow(/changed/);
    expect(starts()).toHaveLength(0);
  }
  const result = pair();
  result.catalog[1].scenarios[0].last.businessChecks![1].status = "failed";
  calls.mockResolvedValueOnce(pair()).mockResolvedValueOnce("1").mockResolvedValueOnce("2")
    .mockResolvedValueOnce(idle).mockResolvedValueOnce(result);
  await expect(start()).rejects.toThrow(/stopped/);
  expect(starts()).toHaveLength(2);
});

it("does not accept serial attempts as parallel evidence or a foreign active peer", async () => {
  for (const runs of [[], [{ catalog: partner.file, row: partner.scenario, regression: { id: "foreign" } }]]) {
    calls.mockReset();
    calls.mockResolvedValueOnce(pair()).mockResolvedValueOnce("1").mockResolvedValueOnce("2")
      .mockResolvedValueOnce({ ...idle, runs }).mockResolvedValueOnce(pair());
    await expect(regress(paired, new AbortController().signal, progress, vi.fn())).rejects.toThrow(/overlap|another run/);
    expect(starts()).toHaveLength(2);
  }
});
