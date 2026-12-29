import type { Lab, LabMatrix, LabRow, LabRun, LabRunning, LabStep, LabTest, LabTestValue, RunContext } from "./types";

export function counted(n: number, noun: string) {
  return n + " " + noun + (n === 1 ? "" : "s");
}

export function startupBundle(context?: RunContext | null) {
  const digest = context?.activeBundle;
  return context?.appStart === "cold" && digest && digest === context.bundleAfterLaunch && /^[a-f0-9]{64}$/.test(digest)
    ? digest : null;
}

export function startupIssue(run?: LabRun | null) {
  if (run?.attempt && !startupBundle(run.runContext)) {
    return run.attempt.error || "Startup could not be verified. Check the emulator and repeat on a clean profile.";
  }
}

export type RowState = "pass" | "fail" | "running" | "queued" | "never";
export type Verdict = "passed" | "failed" | "blocked" | "stale" | "untested";

export function verdict(run?: LabRun | null): Verdict {
  if (!run) return "untested";
  if (run.revisionMatches === false) return "stale";
  if (run.attempt?.status === "stopped" || run.failureClass === "setup" || run.failureClass === "driver" || run.businessIncomplete
    || (run.skipped > 0 && !run.ok && !run.failed && !run.errored)) return "blocked";
  if (!run.ok || run.failed || run.errored || run.guard?.length || run.attempt?.status === "failed"
    || run.baseline?.verifiedAfter === false || run.baseline?.simulation?.verified === false
    || run.delivery?.verified === false || run.androidOutbox?.verified === false) return "failed";
  return run.passed ? "passed" : "blocked";
}

const ROW_STATES: Record<Verdict, RowState> = { passed: "pass", failed: "fail", blocked: "fail", stale: "never", untested: "never" };

export function lastVerdict(run?: LabRun | null): Verdict {
  return verdict(run && !run.ok ? { ...run, revisionMatches: undefined } : run);
}

function lastState(run?: LabRun | null): RowState {
  return ROW_STATES[lastVerdict(run)];
}

export function matrixName(file: string): string {
  return file.replace(/^matrices\//, "").replace(/\.toml$/, "");
}

export function rowState(matrix: LabMatrix, row: LabRow, running: LabRunning | null): RowState {
  if (running && !running.done && running.matrix === matrix.file) {
    if (running.row === row.name) return "running";
    if (running.queue.includes(row.name)) return "queued";
  }
  return lastState(row.last);
}

export function matrixStats(matrix: LabMatrix, running: LabRunning | null) {
  const states = (matrix.rows ?? []).map((row) => rowState(matrix, row, running));
  const runs = (matrix.rows ?? []).flatMap((row) => (row.last ? [row.last.durationMs] : [])).sort((a, b) => a - b);
  return {
    states,
    rows: states.length,
    passing: states.filter((s) => s === "pass").length,
    failing: states.filter((s) => s === "fail").length,
    never: states.filter((s) => s === "never").length,
    medianMs: runs.length ? runs[Math.floor((runs.length - 1) / 2)] : null,
  };
}

export function directTests(tests: LabTest[], folder: string): LabTest[] {
  const prefix = `${folder}/`;
  return tests.filter((t) => t.path.startsWith(prefix) && !t.path.slice(prefix.length).includes("/"));
}

const STEP_MS = 2000;

function testMs(test: LabTest | undefined): number {
  return test?.last?.durationMs || (test?.steps ?? 1) * STEP_MS;
}

export function scenarioMs(lab: Pick<Lab, "tests" | "matrices">, scenario: string): number {
  const pathMs = (path: string) => {
    const inFolder = directTests(lab.tests, path.replace(/\/$/, ""));
    return inFolder.length ? inFolder.reduce((ms, t) => ms + testMs(t), 0) : testMs(lab.tests.find((t) => t.path === path));
  };
  const matrix = lab.matrices.find((m) => m.file === scenario);
  if (!matrix) return pathMs(scenario);
  return (matrix.rows ?? []).reduce((ms, row) => ms + (row.last?.durationMs || pathMs(matrix.test)), 0);
}

export function suiteName(file: string): string {
  return file.replace(/^suites\//, "").replace(/\.toml$/, "");
}

export function seconds(ms: number): string {
  return `${(ms / 1000).toFixed(1)}s`;
}

export function when(ms: number): string {
  const date = new Date(ms);
  const today = new Date().toDateString() === date.toDateString();
  return today ? `today at ${date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}` : date.toLocaleString();
}

export function testState(test: LabTest, running: LabRunning | null): RowState {
  if (running && !running.done && running.test === test.path) return "running";
  return lastState(test.last);
}

export function overallState(test: LabTest, running: LabRunning | null, matrix?: LabMatrix): RowState {
  if (!matrix?.rows?.length) return testState(test, running);
  const states = matrix.rows.map((row) => rowState(matrix, row, running));
  if (states.includes("running")) return "running";
  if (states.includes("fail")) return "fail";
  if (states.includes("queued")) return "queued";
  return states.includes("never") ? "never" : "pass";
}

export function failingRows(matrix: LabMatrix, running: LabRunning | null) {
  return (matrix.rows ?? []).filter((row) => rowState(matrix, row, running) === "fail").map((row) => row.name);
}

export function matchesTest(test: LabTest, matrix: LabMatrix | undefined, query: string) {
  const term = query.trim().toLowerCase();
  return !term || [testName(test.path), test.app, ...(test.plan ?? []).map((step) => step.id), ...(matrix?.rows ?? []).map((row) => row.name)]
    .some((text) => text?.toLowerCase().includes(term));
}

export function testName(path: string): string {
  return path.replace(/^\.argent\/e2e\//, "").replace(/\.yaml$/, "");
}

export interface TestGroup {
  folder: string;
  tests: LabTest[];
}

export function groupTests(tests: LabTest[]): TestGroup[] {
  const groups = new Map<string, LabTest[]>();
  for (const test of tests) {
    const name = testName(test.path);
    const folder = name.includes("/") ? name.slice(0, name.lastIndexOf("/")) : "";
    groups.set(folder, [...(groups.get(folder) ?? []), test]);
  }
  return [...groups.entries()].sort(([a], [b]) => a.localeCompare(b)).map(([folder, tests]) => ({ folder, tests }));
}

export function isRunActive(running: LabRunning | null): running is LabRunning {
  return Boolean(running && !running.done);
}

export function activeRuns(lab: Pick<Lab, "runs" | "running">): LabRunning[] {
  return (lab.runs ?? (lab.running ? [lab.running] : [])).filter(isRunActive);
}

export function pickRun(lab: Pick<Lab, "runs" | "running">, matrix?: string | null, test?: string | null): LabRunning | null {
  const matches = (r: LabRunning) => Boolean((matrix && r.matrix === matrix) || (test && r.test === test));
  if (!lab.runs) return lab.running;
  return lab.runs.find((r) => isRunActive(r) && matches(r)) ?? lab.runs.find(matches) ?? null;
}

export function isBusyOn(lab: Pick<Lab, "runs" | "running" | "queue">, serial: string | null): boolean {
  return Boolean(lab.queue && !lab.queue.done) || activeRuns(lab).some((r) => !serial || r.exclusive || r.profile || !r.serial || r.serial === serial);
}

export function variantValues(test: LabTest, rows: LabRow[]): LabTestValue[] {
  const values = (test.values ?? []).filter((v) => v.kind === "var");
  const known = new Set((test.values ?? []).filter((v) => v.kind !== "text").map((v) => v.name));
  for (const name of rows.flatMap((row) => Object.keys(row.vars ?? {}))) {
    if (known.has(name)) continue;
    known.add(name);
    values.push({ name, kind: "var", default: "", moving: false, uses: [] });
  }
  return values;
}

export function variantChanges(row: LabRow, values: LabTestValue[]): { name: string; text: string; live: boolean }[] {
  return values.flatMap<{ name: string; text: string; live: boolean }>((v) => {
    const own = row.vars?.[v.name];
    if (!own || own === v.default) return [];
    return typeof own === "object" ? [{ name: v.name, text: `live: ${own.live ?? "from the app"}`, live: true }] : [{ name: v.name, text: own, live: false }];
  });
}

export function resultText(run: LabRun): string {
  if (run.ok) return `Passed in ${seconds(run.durationMs)}`;
  const broken = failedStep(run);
  if (!broken) return "Failed";
  if (broken.kind === "prepare") return "Failed before the first step";
  return `${run.signIn ? "Sign-in failed" : "Failed"} at step ${stepNumber(run.steps, broken.index)} of ${visibleSteps(run.steps ?? []).length}`;
}

export function valueName(text: string, taken: string[]): string {
  const base = text.toLowerCase().replace(/^(txt|btn|lbl|id)_/, "").replace(/[^a-z0-9]+/g, "_").replace(/^_+|_+$/g, "").slice(0, 24) || "value";
  let name = /^[0-9]/.test(base) ? `value_${base}` : base;
  for (let n = 2; taken.includes(name); n += 1) name = `${base}_${n}`;
  return name;
}

export function usedValues(rows: LabRow[], name: string): string[] {
  return [...new Set(rows.map((r) => r.vars?.[name]).filter((v): v is string => typeof v === "string" && v !== ""))].sort();
}

export function nextRowName(rows: LabRow[]): string {
  const taken = new Set(rows.map((r) => r.name));
  let n = rows.length + 1;
  while (taken.has(`variant-${n}`)) n += 1;
  return `variant-${n}`;
}

export function requestFailed(line: string): boolean {
  return /\s[45]\d\d$/.test(line) || (!/\s\d{3}$/.test(line) && !line.endsWith(" pending"));
}

export function visibleSteps(steps: LabStep[]): LabStep[] {
  const shown: LabStep[] = [];
  for (const step of steps) {
    const prev = shown[shown.length - 1];
    if (step.kind !== "idle") shown.push(step);
    else if (prev && (step.requests?.length || step.screens?.length)) {
      shown[shown.length - 1] = {
        ...prev,
        requests: step.requests ? [...(prev.requests ?? []), ...step.requests] : prev.requests,
        mocks: step.mocks ? { ...prev.mocks, ...step.mocks } : prev.mocks,
        screens: step.screens ? [...(prev.screens ?? []), ...step.screens] : prev.screens,
      };
    }
  }
  return shown;
}

export function stepNumber(steps: LabStep[] | undefined, index: number): number {
  return (steps ?? []).filter((s) => s.kind !== "idle" && s.index <= index).length || index + 1;
}

const ROLE_KINDS: Record<string, string[]> = {
  typed: ["type"],
  picked: ["tap", "long-press", "scroll-to", "swipe", "pinch", "rotate"],
  checked: ["await", "assert", "when", "idle"],
};

export function valueSteps(value: LabTestValue, run: LabRun | null): number[] {
  const steps = run?.steps ?? [];
  const own = steps.filter((s) => !s.shutdown && s.e2eTest === steps[0]?.e2eTest);
  const used = value.uses.map((use) => ({ role: use.role, step: own[use.step] }));
  const current = used.every(({ role, step }) => step && (ROLE_KINDS[role]?.includes(step.kind) ?? true));
  return current ? [...new Set(used.map(({ step }) => step.index))] : [];
}

export function valueGroups(values: LabTestValue[], row?: LabRow): { title: string; values: LabTestValue[] }[] {
  const uses = (value: LabTestValue, ...roles: string[]) => value.uses.some((u) => roles.includes(u.role));
  const titles = [
    "What the test types or picks",
    "What it expects on screen",
    "Looked up before each run",
    "Secrets",
    "Filled in during the run",
    "Fixed text, the same in every run",
    "Other values",
  ];
  const place = (value: LabTestValue) => {
    if (value.kind === "secret") return 3;
    if (value.kind === "output") return 4;
    if (value.kind === "text") return 5;
    if (typeof row?.vars?.[value.name] === "object") return 2;
    if (uses(value, "typed", "picked")) return 0;
    return uses(value, "checked") ? 1 : 6;
  };
  return titles.map((title, i) => ({ title, values: values.filter((v) => place(v) === i) })).filter((g) => g.values.length);
}

export function failedStep(run: LabRun | null): LabStep | null {
  return run?.steps?.find((s) => s.status === "fail" || s.status === "error") ?? null;
}

export function lastRunOf(rows: { last: LabRun | null }[]): LabRun | null {
  return rows.reduce<LabRun | null>((latest, row) => (row.last && (!latest || row.last.startedAt > latest.startedAt) ? row.last : latest), null);
}

export function resultsIn(lab: Lab, environment: (test: string) => string): Lab {
  const only = <T extends LabTest | LabRow>(item: T, test: string): T =>
    ({ ...item, last: lastRunOf((item.results ?? []).filter((r) => r.environment === environment(test))) });
  return {
    ...lab, tests: lab.tests.map((t) => only(t, t.path)),
    matrices: lab.matrices.map((m) => ({ ...m, rows: m.rows?.map((row) => only(row, m.test)) })),
  };
}

export function testLabel(test: LabTest, running: LabRunning | null, signIn: string | undefined, matrix?: LabMatrix): { text: string; tone: string } {
  if (test.path === signIn) return { text: "sign-in", tone: "text-muted" };
  if (test.steps === 0) return { text: "no steps", tone: "text-warn" };
  const stats = matrix?.rows?.length ? matrixStats(matrix, running) : null;
  if (stats && stats.rows > 1) return stats.failing ? { text: `${stats.failing} of ${stats.rows} failed`, tone: "text-danger" } : { text: `${stats.rows} variants`, tone: "text-muted" };
  const state = stats ? stats.states[0] : testState(test, running);
  if (state === "running") return { text: "running", tone: "text-accent" };
  if (state === "pass") return { text: "passed", tone: "text-ok" };
  if (state === "fail") return { text: "failed", tone: "text-danger" };
  return { text: "not run", tone: "text-muted" };
}
