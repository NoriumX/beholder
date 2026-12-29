import { activeRuns, directTests, matrixName, suiteName, testName, verdict } from "./summary";
import type { Lab, LabRun } from "./types";

export interface Sample {
  campaign?: { id: string; slot: number; total: number; round: number; mode: string; maxMs?: number } | null;
  conditions?: string | null;
  build?: string | null;
  failureLayer?: string | null;
  scenario: string;
  row: string;
  scope: string;
  revision: string | null;
  profile: string | null;
  partial: boolean;
  at: number;
  ms: number;
  ok: boolean;
  scenarioAt?: number | null;
  scenarioMs?: number | null;
  requests?: number | null;
  cleanInstall?: boolean | null;
  blocked?: boolean;
  verified?: boolean;
  cpuPercent?: number | null;
  peakRssBytes?: number | null;
}

export type Destination =
  | { kind: "test"; id: string; matrix?: string; variant?: string }
  | { kind: "catalog"; id: string; scenario?: string }
  | { kind: "suite"; id: string };

export const statuses = {
  passed: "Passed", failed: "Failed", mixed: "Mixed results", blocked: "Blocked",
  stale: "Needs rerun", untested: "Not run", running: "Running",
};

interface Case {
  featureFile?: string;
  name: string;
  group: string;
  scenario: string;
  row: string;
  last?: LabRun | null;
  target: Destination;
  blocked?: boolean;
  steps?: number;
  suites: string[];
}

function timings(samples: Sample[], item: Case) {
  const run = item.last;
  const revision = run?.runContext?.testRevision;
  if (!run || !revision || run.revisionMatches === false || run.attempt?.status === "stopped" || run.baseline?.verifiedAfter === false) return;
  const history = samples.filter((s) => s.revision === revision &&
    (item.target.kind === "catalog" ? run.folder === s.scope || run.folder?.startsWith(s.scope + "/") : s.scope === item.target.id));
  const latest = history[0];
  if (!latest?.profile || latest.blocked || latest.ok !== run.ok || run.startedAt < latest.at || run.startedAt > latest.at + latest.ms) return;
  const scenario = latest.scenarioMs != null;
  if (scenario && (latest.scenarioAt !== run.startedAt || latest.scenarioMs !== run.durationMs)) return;
  const matching = history.filter((s) => s.profile === latest.profile && s.verified === latest.verified && !s.blocked && (s.scenarioMs != null) === scenario)
    .slice(0, 20).map((s) => ({ ...s, ms: s.scenarioMs ?? s.ms }));
  const passing = matching.filter((s) => s.ok && s.ms > 0);
  const sorted = passing.map((s) => s.ms).sort((a, b) => a - b);
  const median = (xs: number[]) => (xs[Math.floor((xs.length - 1) / 2)] + xs[Math.floor(xs.length / 2)]) / 2;
  const previous = passing.slice(1).map((s) => s.ms).sort((a, b) => a - b);
  const priorMedian = (key: "cpuPercent" | "peakRssBytes") => {
    const values = passing.filter((s) => s !== matching[0]).flatMap((s) => s[key] ?? []).sort((a, b) => a - b);
    return values.length ? median(values) : null;
  };
  return {
    mixed: matching.some((s) => !s.ok) && passing.length > 0,
    partial: latest.partial, latest: matching[0].ms, count: passing.length,
    verified: latest.verified, priorCpu: priorMedian("cpuPercent"), priorRss: priorMedian("peakRssBytes"),
    scenario, jobMs: latest.ms, cleanInstall: latest.cleanInstall, requests: latest.requests,
    lastPass: passing[0]?.scenarioAt ?? passing[0]?.at,
    p50: sorted.length ? median(sorted) : null,
    p95: sorted.length ? sorted[Math.ceil(sorted.length * 0.95) - 1] : null,
    change: latest.ok && matching[0].ms > 0 && previous.length ? Math.round((matching[0].ms / median(previous) - 1) * 100) : null,
    recent: matching.slice(0, 12).reverse(),
  };
}

function outcome(item: Case, running: boolean, mixed: boolean): keyof typeof statuses {
  if (running) return "running";
  if (item.blocked) return "blocked";
  const state = verdict(item.last);
  if (state !== "passed") return state;
  if (item.target.kind !== "catalog" && item.last?.revisionMatches !== true) return "stale";
  return mixed ? "mixed" : "passed";
}

export function coverage(lab: Lab, samples: Sample[]) {
  const suites = lab.suites ?? [];
  const membership = new Map<string, string[]>();
  const cases: Case[] = [];
  const key = (scenario: string, row: string) => JSON.stringify([scenario, row]);
  for (const suite of suites) {
    for (const path of new Set(suite.scenarios)) {
      const folder = directTests(lab.tests, path.replace(/\/$/, ""));
      const names = folder.length ? folder.map((t) => t.path) : [path];
      if (!folder.length && !lab.tests.some((t) => t.path === path) && !lab.matrices.some((m) => m.file === path)) {
        cases.push({ name: testName(path), group: suiteName(suite.file), scenario: suite.file, row: path,
          suites: [suite.file], target: { kind: "suite", id: suite.file }, blocked: true });
      }
      for (const name of names) membership.set(name, [...new Set([...(membership.get(name) ?? []), suite.file])]);
    }
  }
  const setup = new Set(lab.environments?.map((e) => e.sign_in));
  const variants = new Set<string>();
  for (const matrix of lab.matrices) {
    const tests = directTests(lab.tests, matrix.test.replace(/\/$/, ""));
    const paths = tests.length ? tests.map((t) => t.path) : [matrix.test];
    for (const path of paths) variants.add(path);
    const test = lab.tests.find((t) => paths.includes(t.path));
    for (const row of matrix.rows?.length ? matrix.rows : [{ name: "", last: null }]) {
      cases.push({ name: row.name || "No variants", group: matrixName(matrix.file), scenario: matrix.file,
        row: row.name, last: row.last, steps: paths.length === 1 ? test?.steps : undefined, suites: membership.get(matrix.file) ?? [],
        blocked: !row.name || !test || test.steps === 0, target: { kind: "test", id: test?.path ?? matrix.test, matrix: matrix.file, variant: row.name } });
    }
  }
  for (const test of lab.tests) {
    const files = membership.get(test.path) ?? [];
    if (!files.length && (variants.has(test.path) || setup.has(test.path))) continue;
    cases.push({ name: testName(test.path), group: files.map(suiteName).join(" · ") || "Tests", suites: files,
      scenario: test.path, row: test.path, last: test.last, steps: test.steps, target: { kind: "test", id: test.path }, blocked: test.steps === 0 });
  }
  for (const module of lab.catalog ?? []) {
    for (const scenario of module.scenarios) {
      cases.push({ name: scenario.name, group: module.name + " · " + scenario.feature, scenario: module.file,
        row: scenario.id, last: scenario.last, target: { kind: "catalog", id: module.file, scenario: scenario.id }, suites: [] });
    }
  }
  const byCase = new Map<string, Sample[]>();
  for (const sample of samples) {
    const id = key(sample.scenario, sample.row);
    if (!byCase.has(id)) byCase.set(id, []);
    byCase.get(id)!.push(sample);
  }
  const active = activeRuns(lab);
  return cases.map((item) => {
    const id = key(item.scenario, item.row);
    const running = active.some((r) => r.catalog || r.matrix
      ? (r.catalog ?? r.matrix) === item.scenario && r.row === item.row
      : r.test === item.scenario);
    const state = outcome(item, running, false);
    const current = state === "passed" || state === "failed" || (state === "blocked" && item.last?.businessIncomplete);
    const run = current ? item.last : null;
    const timing = current ? timings(byCase.get(id) ?? [], item) : undefined;
    const checks = run?.businessChecks ?? [];
    const passed = checks.length ? checks.filter((c) => c.status === "passed").length : run?.passed ?? 0;
    const total = checks.length || item.steps || (run ? run.passed + run.failed + run.skipped + run.errored : 0);
    const requests = run?.steps?.reduce((sum, step) => sum + (step.requests?.length ?? 0), 0);
    return { ...item, id, timing, state: outcome(item, running, timing?.mixed ?? false),
      evidence: { passed, total, checks, run, requests: run?.trafficTruncated ? null : timing?.requests ?? (requests || null) } };
  });
}

export type CoverageCase = ReturnType<typeof coverage>[number];

export function requirements(cases: CoverageCase[]) {
  const groups = new Map<string, { name: string; passed: number; total: number }>();
  for (const item of cases) {
    if (item.target.kind !== "catalog") continue;
    const key = JSON.stringify([item.featureFile ?? item.scenario, item.group]);
    const group = groups.get(key) ?? { name: item.group, passed: 0, total: 0 };
    group.total++;
    if (item.state === "passed") group.passed++;
    groups.set(key, group);
  }
  return [...groups.values()];
}

export function changeImpact(cases: CoverageCase[], input: string, rules: Record<string, string[]> = {}) {
  const paths = [...new Set(input.split(/\r?\n/).map((p) => p.trim().replace(/\\/g, "/").replace(/^\.\//, "")).filter(Boolean))];
  const affected = new Map<string, string[]>();
  const unmapped: string[] = [];
  const entries = Object.entries(rules);
  for (const path of paths) {
    const targets = new Set([path]);
    if (!path.split("/").includes("..") && !path.startsWith("/")) {
      for (const [pattern, names] of entries) {
        if (pattern === path || (pattern.endsWith("/") && path.startsWith(pattern))) {
          for (const name of names) targets.add(name);
        }
      }
    }
    let found = false;
    for (const item of cases) {
      if (targets.has(item.scenario) || targets.has(item.scenario + "#" + item.row)
        || targets.has(item.target.id) || item.suites.some((s) => targets.has(s))) {
        found = true;
        if (!affected.has(item.id)) affected.set(item.id, []);
        affected.get(item.id)!.push(path);
      }
    }
    if (!found) unmapped.push(path);
  }
  return { paths, affected, unmapped };
}
