import { textMismatch } from "../canvas/canvas";
import { protects, titleOf, type Named } from "./environment";
import { activeRuns, directTests, failedStep, lastVerdict, matrixName, requestFailed, suiteName, testName, visibleSteps, type Verdict } from "./summary";
import type { Lab, LabColumn, LabColumnResult, LabEnvironment, LabMatrix, LabPlan, LabProfile, LabRun, LabRunning, LabStep } from "./types";

export const OTHER = "other";

export interface Picked {
  tests: string[];
  environments: string[];
  profiles: string[];
}

export interface Item {
  id: string;
  title: string;
  matrix?: LabMatrix;
  holders: { name?: string; last: LabRun | null; results?: LabColumnResult[] }[];
}

export type CellState = Verdict | "running" | "waiting";

export interface Result {
  variant?: string;
  state: Verdict;
  run: LabRun | null;
}

export interface Cell {
  column: LabColumn;
  state: CellState;
  run: LabRun | null;
  variant?: string;
  results: Result[];
}

export interface Row extends Item {
  cells: Cell[];
  state: CellState;
}

export function readable(text: string): string {
  const words = text.replace(/[-_]+/g, " ").trim();
  return words ? words[0].toUpperCase() + words.slice(1) : text;
}

export function joined(names: string[]): string {
  return names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

export function fileName(name: string): string {
  return name.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
}

export function suiteTitle(file: string): string {
  return file === OTHER ? "Other tests" : readable(suiteName(file));
}

export function planTitle(file: string): string {
  return readable(file.replace(/^plans\/|\.toml$/g, ""));
}

export function columnTitle(lab: Named, { environment, profile }: LabColumn): string {
  return [environment ? titleOf(lab, environment) : "No environment", profile && titleOf(lab, profile)].filter(Boolean).join(", ");
}

export function environmentHint(env: LabEnvironment): string {
  const server = joined([...(env.mocks ? [`mocks “${env.mocks}”`] : []), ...(env.routes?.length ? ["local service"] : [])]) || "real server";
  const build = env.apk ? (env.apk.split("/").pop() ?? env.apk).replace(/\.apk$/, "") : env.app;
  const open = protects(env) ? "" : ", real orders allowed";
  return `${build}, ${server}, ${env.clear_data ? "clean app" : "keeps the session"}${open}`;
}

export function profileHint(profile: LabProfile): string {
  return [profile.role, profile.vars?.country, profile.avd?.replace(/_/g, " ")].filter(Boolean).join(", ") || "Any emulator";
}

function itemsIn(lab: Lab, scenario: string): Item[] {
  const matrix = lab.matrices.find((m) => m.file === scenario);
  if (matrix) return [{ id: matrix.file, title: readable(matrixName(matrix.file)), matrix, holders: matrix.rows ?? [] }];
  const test = lab.tests.find((t) => t.path === scenario);
  const tests = test ? [test] : directTests(lab.tests, scenario.replace(/\/$/, ""));
  if (!tests.length) return [{ id: scenario, title: readable(testName(scenario).split("/").pop() ?? scenario), holders: [] }];
  return tests.map((t) => ({ id: t.path, title: readable(testName(t.path).split("/").pop() ?? t.path), holders: [t] }));
}

export function suiteItems(lab: Lab, file: string): Item[] {
  const scenarios = file === OTHER ? otherTests(lab) : (lab.suites?.find((s) => s.file === file)?.scenarios ?? []);
  const items = scenarios.flatMap((scenario) => itemsIn(lab, scenario));
  return items.filter((item, i) => items.findIndex((x) => x.id === item.id) === i);
}

function otherTests(lab: Lab): string[] {
  const taken = new Set((lab.suites ?? []).flatMap((s) => s.scenarios).flatMap((s) => itemsIn(lab, s).map((item) => item.id)));
  for (const holder of [...(lab.environments ?? []), ...(lab.profiles ?? [])]) if (holder.sign_in) taken.add(holder.sign_in);
  const matrices = lab.matrices.filter((m) => !taken.has(m.file) && m.rows?.length);
  for (const matrix of matrices) for (const item of itemsIn(lab, matrix.test)) taken.add(item.id);
  return [...matrices.map((m) => m.file), ...lab.tests.filter((t) => !taken.has(t.path) && t.steps !== 0).map((t) => t.path)];
}

export function suiteChoices(lab: Lab): string[] {
  return [...(lab.suites ?? []).map((s) => s.file), ...(otherTests(lab).length ? [OTHER] : [])];
}

export function validPick(lab: Lab, pick: Picked): Picked {
  const known = (files: { file: string }[] = []) => (file: string) => files.some((x) => x.file === file);
  const suites = suiteChoices(lab);
  return {
    tests: pick.tests.filter((file) => suites.includes(file)),
    environments: pick.environments.filter(known(lab.environments)),
    profiles: pick.profiles.filter(known(lab.profiles)),
  };
}

export function savedPick(lab: Lab, plan: LabPlan): { pick: Picked; gone: string[] } {
  const all = { tests: plan.tests, environments: plan.environments ?? [], profiles: plan.profiles ?? [] };
  const pick = validPick(lab, all);
  const lost = (key: keyof Picked) => all[key].filter((file) => !pick[key].includes(file));
  return { pick, gone: [...lost("tests").map(suiteTitle), ...[...lost("environments"), ...lost("profiles")].map((file) => titleOf(lab, file))] };
}

const sameFiles = (a: string[], b: string[]) => a.length === b.length && a.every((x) => b.includes(x));

export function samePick(a: Picked, b: Picked): boolean {
  return (["tests", "environments", "profiles"] as const).every((key) => sameFiles(a[key], b[key]));
}

export function withTests(lab: Lab, pick: Picked, tests: string[]): Picked {
  const madeFor = (files: string[]) => [...new Set(files.flatMap((file) => {
    const environment = lab.suites?.find((s) => s.file === file)?.environment;
    return environment && lab.environments?.some((e) => e.file === environment) ? [environment] : [];
  }))];
  const next = madeFor(tests);
  const follows = !pick.environments.length || sameFiles(pick.environments, madeFor(pick.tests));
  return { ...pick, tests, environments: follows && next.length === 1 ? next : pick.environments };
}

export function runTests(lab: Lab, tests: string[]): string[] {
  return tests.flatMap((file) => (file === OTHER ? otherTests(lab) : [file]));
}

export function columnsOf({ environments, profiles }: Picked): LabColumn[] {
  return environments.flatMap((environment) => (profiles.length ? profiles : [""]).map((profile) => ({ environment, profile })));
}

export function sameColumn(a: LabColumn | null | undefined, b: LabColumn): boolean {
  return Boolean(a) && a?.environment === b.environment && a.profile === b.profile;
}

function queued(lab: Lab): Set<string> {
  const tests = lab.queue?.tests ?? [];
  return new Set(tests.flatMap((t) => (t.startsWith("suites/") ? suiteItems(lab, t) : itemsIn(lab, t))).map((item) => item.id));
}

const ORDER: CellState[] = ["running", "waiting", "failed", "blocked", "stale", "untested", "passed"];
const worst = (states: CellState[]) => ORDER.find((s) => states.includes(s)) ?? "untested";

export function runsItem(run: LabRunning, item: Item): boolean {
  return item.matrix ? run.matrix === item.id : !run.matrix && run.test === item.id;
}

const madeOn = (run: LabRun) => run.runContext ?? run.runContexts?.[0]?.runContext;

function neverRan(lab: Lab, column: LabColumn): LabRun | null {
  const turn = lab.queue?.columns.find((c) => sameColumn(c, column));
  const reason = turn && (turn.error || (turn.state !== "done" && lab.queue?.error));
  if (!reason) return null;
  return {
    ok: false, passed: 0, failed: 0, errored: 1, skipped: 0, failureClass: "setup", startedAt: lab.queue!.startedAt, durationMs: 0,
    steps: [{ index: 0, kind: "prepare", target: "before the test", status: "error", reason }],
  };
}

function cellOf(lab: Lab, item: Item, column: LabColumn, asked: Set<string>): Cell {
  const missed = asked.has(item.id) ? neverRan(lab, column) : null;
  const fromLibrary = (run: LabRun | null | undefined) => (run && !column.profile && !madeOn(run)?.profile && madeOn(run)?.environment === column.environment ? run : null);
  const found: Result[] = item.holders.map(({ name, last, results }) => {
    const known = results?.find((r) => sameColumn(r, column))?.last ?? fromLibrary(last);
    const run = missed && (!known || known.startedAt < missed.startedAt) ? missed : known;
    return { variant: item.matrix && item.holders.length > 1 ? name : undefined, run, state: lastVerdict(run) };
  });
  const state = worst(found.map((f) => f.state));
  const shown = found.find((f) => f.state === state);
  const cell = { column, run: shown?.run ?? null, variant: shown?.variant, results: found };
  if (activeRuns(lab).some((r) => (r.column ? sameColumn(r.column, column) : !column.profile && r.environment === column.environment) && runsItem(r, item))) return { ...cell, state: "running" };
  const turn = lab.queue?.columns.find((c) => sameColumn(c, column));
  const since = lab.queue?.startedAt ?? 0;
  if (turn && !lab.queue?.done && turn.state !== "done" && asked.has(item.id) && !found.every((f) => f.run && f.run.startedAt >= since)) return { ...cell, state: "waiting" };
  return { ...cell, state };
}

export function rowsOf(lab: Lab, items: Item[], columns: LabColumn[]): Row[] {
  const asked = queued(lab);
  return items.map((item) => {
    const cells = columns.map((column) => cellOf(lab, item, column, asked));
    return { ...item, cells, state: worst(cells.map((c) => c.state)) };
  });
}

export const isProblem = (state: CellState) => state === "failed" || state === "blocked";

export function mainCell(row: Pick<Row, "cells">): Cell | undefined {
  return row.cells.find((c) => isProblem(c.state)) ?? row.cells.find((c) => c.run);
}

export function progress(lab: Lab): { done: number; total: number } | null {
  const runs = activeRuns(lab);
  const finished = (run?: LabRunning) => run?.results?.length ?? 0;
  if (lab.queue && !lab.queue.done) {
    const { columns } = lab.queue;
    return {
      total: columns.reduce((sum, c) => sum + c.total, 0),
      done: columns.reduce((sum, c) => sum + (c.state === "done" ? c.total : c.state === "running" ? finished(runs.find((r) => sameColumn(r.column, c))) : 0), 0),
    };
  }
  return runs.length ? { total: runs.reduce((sum, r) => sum + (r.total ?? r.queue.length + 1), 0), done: runs.reduce((sum, r) => sum + finished(r), 0) } : null;
}

export function subject(target?: string): string {
  const text = (target ?? "").replace(/^(visible|hidden|exists|text)\s+/, "").replace(/^(id|text|label)=/, "").replace(/\s+equals\s+.*$/, "").replace(/^"(.*)"$/, "$1");
  return text ? `“${text}”` : "The screen";
}

export interface Problem {
  line: string;
  step: LabStep | null;
  request: { line: string; mock?: string } | null;
}

function reasonLine(step: LabStep): string {
  const reason = (step.reason ?? step.message ?? "").trim();
  const mismatch = textMismatch(reason);
  if (step.kind === "prepare") return `Could not start: ${reason || "the test never began"}`;
  if (mismatch) return `Showed “${mismatch.actual}” instead of “${mismatch.expected}”`;
  if (/^no element matched/.test(reason)) return `${subject(step.target)} never appeared`;
  if (/was still visible$/.test(reason)) return `${subject(step.target)} stayed on the screen`;
  if (/could not read the UI tree|tree source never answered/.test(reason)) return "The device stopped answering";
  return reason.split("\n")[0] || `Could not ${step.kind} ${subject(step.target)}`;
}

export function explain(run: LabRun): Problem {
  const step = failedStep(run);
  const steps = (run.steps ?? []).filter((s) => !step || s.index <= step.index);
  const source = [...steps].reverse().find((s) => s.requests?.some(requestFailed));
  const bad = source?.requests?.filter(requestFailed).pop();
  const request = bad ? { line: bad, mock: source?.mocks?.[bad] } : null;
  const line = run.guard?.length ? `Blocked ${run.guard[0]}`
    : run.evidence?.crashes?.length ? "The app crashed"
    : run.attempt?.status === "stopped" || run.steps?.some((s) => s.kind === "interrupted") ? "Stopped before it finished"
    : step ? reasonLine(step)
    : run.attempt?.error ?? (run.skipped ? "Skipped because an earlier test failed" : "Failed");
  return { line: run.signIn ? `Could not sign in: ${line}` : line, step, request };
}

export function happened(row: Row): string {
  if (row.state === "stale") return "Changed since its last run";
  const cell = isProblem(row.state) ? mainCell(row) : undefined;
  if (!cell?.run) return "";
  const { line } = explain(cell.run);
  return cell.variant ? `${readable(cell.variant)}: ${line}` : line;
}

export const picture = (step: LabStep) => step.artifacts?.screen ?? step.shot;

export function pictures(run: LabRun): LabStep[] {
  return (run.steps ?? []).filter((s) => !s.shutdown && picture(s));
}

export interface Picture {
  path: string;
  taken: number;
}

export function expected(row: Row, bad: LabRun, step: LabStep | null): Picture | undefined {
  if (!step || bad.signIn) return undefined;
  const good = row.holders.flatMap((h) => [h.last, ...(h.results ?? []).map((r) => r.last)])
    .filter((run): run is LabRun => Boolean(run) && run !== bad && lastVerdict(run) === "passed");
  return good.flatMap((run) => pictures(run).filter((s) => s.index >= step.index).slice(0, 1).map((s) => ({ path: picture(s)!, taken: run.startedAt })))[0];
}

const ACTIONS: Record<string, string> = { tap: "Tap", "long-press": "Hold", type: "Type in", "scroll-to": "Scroll to", swipe: "Swipe", launch: "Open the app", await: "Wait for", assert: "Check", wait: "Wait", echo: "" };

export function stepLine(step: LabStep): string {
  if (step.kind === "echo") return step.message ?? "";
  if (step.kind === "tool") return readable(step.tool ?? "Tool");
  const action = ACTIONS[step.kind] ?? readable(step.kind);
  const target = step.target ? subject(step.target) : "";
  const gone = /^hidden\s/.test(step.target ?? "") ? (step.kind === "assert" ? " is gone" : " to go away") : "";
  return `${action} ${target}${target && gone}`.trim();
}

export function mainSteps(run: LabRun): LabStep[] {
  return visibleSteps(run.steps ?? []).filter((s) => !s.shutdown && stepLine(s));
}
