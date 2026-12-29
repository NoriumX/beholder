import { matchingPolicy, type Hold } from "./assurance";
import { invoke } from "../../lib/tauri";
import { activeRuns, startupBundle, startupIssue, verdict } from "./summary";
import { checkedBuild, finishAttempts } from "./regression";
import type { CoverageCase } from "./coverage";
import type { CatalogModule } from "./catalog";
import type { Lab, LabRun } from "./types";

type Exercise = NonNullable<CatalogModule["fresh_install"]>["exercise"];
export interface Requirement {
  id: string;
  title: string;
  priority: "high" | "normal" | "low";
  cases: string[];
  generate?: { from: string; exercise?: Exercise; fixture?: string; retryPath?: string; apk?: string; versionCode?: number; versionName?: string; values?: Record<string,string> };
  probe?: boolean;
  expected?: string;
}
export interface Inventory {
  buildChanges?: string[];
  quarantine?: Hold[];
  variations?: import("./quality").Variation[];
  revision: string;
  requirements: Requirement[];
  proposals: Record<string, { file: string; revision: string; scenario: string; error?: string }>;
}
export type Scope = "all" | "affected" | "failed" | "high" | "unstable" | "probes" | "stability" | "changed" | "quarantine" | "matrix";
export const exercises = {
  resume: "Return from the background", rotate: "Rotate to landscape", restart: "Restore after process restart",
  denied: "Deny notifications", granted: "Allow notifications",
};
export function suggest(module: CatalogModule, id: string, existing: Requirement[]): Requirement[] {
  const source = module.scenarios.find((s) => s.id === id);
  if (!source || !module.regressions?.includes(id) || module.fresh_install?.exercise) return [];
  const from = module.file + "#" + id;
  const taken = new Set(existing.map((r) => r.id.toLowerCase()));
  return (Object.keys(exercises) as (keyof typeof exercises)[]).flatMap((exercise): Requirement[] => {
    if (existing.some((r) => r.generate?.from === from && r.generate.exercise === exercise)) return [];
    const base = exercise + "-" + id.slice(0, 70);
    let key = base;
    for (let n = 2; taken.has(key.toLowerCase()); n++) key = base + "-" + n;
    taken.add(key.toLowerCase());
    return [{ id: key, title: exercises[exercise] + " · " + source.name, priority: "normal", cases: [], generate: { from, exercise } }];
  });
}

function draft(module: CatalogModule, scenario: string) {
  return { file: module.file, scenario, revision: module.revision, profile: module.fresh_install?.avd };
}

function assess(lab: Lab, module: CatalogModule, id: string, run?: LabRun | null) {
  const state = verdict(run);
  if (state === "failed" && startupIssue(run)) return "blocked";
  if (!run || state !== "passed") return state;
  try {
    checkedBuild(lab, draft(module, id), run);
    return "passed";
  } catch { return "blocked"; }
}

function diagnosis(checks: NonNullable<LabRun["businessChecks"]>) {
  const failed = checks.filter((check) => check.status === "failed");
  const focus = failed.find((c) => c.layer === "Queue") ??
    failed.find((c) => c.layer === "HTTP" && /Disconnected|Timeout|No response|HTTP [45]\d\d/.test(c.observed ?? "")) ??
    failed.find((c) => c.layer === "HTTP" && c.label.includes("JSON")) ?? failed[0] ?? checks.find((c) => c.status === "missing");
  if (focus) return focus.layer + " · " + focus.label + " · expected " + focus.expected + " · observed " + (focus.observed ?? "missing");
}

function recommendation(item: CoverageCase, status: string) {
  if (status === "running") return "Waiting for this run to finish.";
  const reason = startupIssue(item.last) ?? diagnosis(item.evidence.checks);
  if (reason) return reason;
  if (status === "mixed") return "Repeat on the same profile to isolate intermittent failures.";
  if (status === "blocked") return "Check capture, startup, fixture and driver evidence.";
  if (status === "failed") return "Open the first failed step and review the device evidence.";
  if (status !== "passed") return "Run the current draft on a clean profile.";
  if ((item.timing?.change ?? 0) >= 20) return "Scenario slowed by " + item.timing!.change + "%. Repeat to confirm.";
  return "All required checks passed.";
}

export function approvedVariants(modules: CatalogModule[], inventory?: Inventory) {
  const variants = new Map<string, { title: string; scenario: string; probe: boolean; group?: string; source?: string }>();
  if (!inventory) return variants;
  const byFile = new Map(modules.map((m) => [m.file, m]));
  for (const requirement of inventory.requirements) {
    const proposal = inventory.proposals[requirement.id];
    if (!requirement.generate || !proposal || proposal.error) continue;
    const module = byFile.get(proposal.file);
    const scenario = module?.scenarios.find((s) => s.id === proposal.scenario);
    if (!module || module.revision !== proposal.revision || !scenario) continue;
    const source = byFile.get(requirement.generate.from.split("#")[0]);
    variants.set(module.file, {
      title: requirement.title, scenario: scenario.id, probe: !!requirement.probe,
      source: source?.file, group: source && source.name + " · " + scenario.feature,
    });
  }
  return variants;
}

export function displayCases(lab: Lab, cases: CoverageCase[], inventory?: Inventory) {
  const variants = approvedVariants(lab.catalog ?? [], inventory);
  return cases.map((item): CoverageCase => {
    if (!inventory || item.target.kind !== "catalog") return item;
    const variant = variants.get(item.scenario);
    const c = variant?.scenario === item.row ? { ...item, name: variant.title, group: variant.group ?? item.group, featureFile: variant.source } : item;
    if (c.state === "running") return c;
    const ref = c.scenario + "#" + c.row;
    if (inventory.buildChanges?.includes(ref))
      return { ...c, state: "stale", evidence: { ...c.evidence, run: undefined, checks: [] } };
    if (inventory.quarantine?.some((h) => h.ref === ref && lab.catalog?.some((m) => m.file === c.scenario && m.revision === h.revision)))
      return { ...c, state: "blocked" };
    return c;
  });
}

export function probeCases(inventory: Inventory) {
  const probes = new Set<string>();
  for (const requirement of inventory.requirements) {
    if (!requirement.probe) continue;
    for (const ref of requirement.cases) probes.add(ref);
    const variant = inventory.proposals[requirement.id];
    if (variant?.file) probes.add(variant.file + "#" + variant.scenario);
  }
  return probes;
}

export function matrix(lab: Lab, cases: CoverageCase[], inventory: Inventory, affected: Map<string, string[]>) {
  const map = new Map(cases.filter((c) => c.target.kind === "catalog").map((c) => [c.scenario + "#" + c.row, c]));
  const probes = probeCases(inventory);
  return inventory.requirements.map((r) => {
    const p = r.generate ? inventory.proposals[r.id] : undefined;
    const variant = p && lab.catalog?.find((m) => m.file === p.file);
    const approved = variant && variant.revision === p?.revision;
    const refs = new Set(r.cases);
    if (approved && p) refs.add(p.file + "#" + p.scenario);
    const source = r.generate && map.get(r.generate.from);
    const inheritedProbe = !r.probe && !!r.generate && probes.has(r.generate.from);
    const linked = [...refs].flatMap((ref) => {
      if (!r.probe && (probes.has(ref) || inheritedProbe)) return [];
      const item = map.get(ref);
      const module = lab.catalog?.find((m) => m.file === item?.scenario);
      if (!item || !module) return [];
      const hold=matchingPolicy(inventory.quarantine??[],module,item.row);
      const changed = inventory.buildChanges?.includes(ref);
      const proof = changed ? "stale" : assess(lab, module, item.row, item.last);
      const status = item.state === "running" ? "running" : hold ? "quarantined" : proof === "passed" && item.state === "mixed" ? "mixed" : proof;
      const eligible = !!module.regressions?.includes(item.row) && !module.scenarios.find((s) => s.id === item.row)?.draft_only;
      return [{ item, status, eligible, hold, draft: draft(module, item.row), advice: hold ? "Quarantined · " + hold.reason : changed ? "APK changed or missing. Verify the current build." : recommendation(item, status),
        affected: !!changed || affected.has(item.id) || !!(source && affected.has(source.id)) }];
    });
    const issue = ["failed", "quarantined", "blocked", "stale", "mixed", "running", "untested"].flatMap((s) => linked.filter((l) => l.status === s))[0];
    const conflict = inheritedProbe || (!r.probe && [...refs].some((ref) => probes.has(ref)));
    const missing = conflict || refs.size !== linked.length || p?.error || (variant && !approved);
    const status = issue?.status === "failed" ? "failed" : missing ? "missing" : r.generate && !approved ? "proposed"
      : !linked.length ? "unmapped" : issue?.status ?? "passed";
    const advice = conflict ? "Choose a clean case. Fault probes are excluded from regression." :
      status === "failed" ? issue!.advice : status === "missing" ? p?.error ?? "Review missing or modified catalog files."
      : status === "proposed" ? "Review the generated variant." : status === "unmapped" ? "Link a catalog case or generate one."
      : (issue ?? linked[0]).advice;
    const impacted = linked.some((l) => l.affected) || !!(source && affected.has(source.id));
    const risk = (impacted ? 8 : 0) + (status === "failed" ? 6 : status === "passed" ? 0 : 2)
      + ({ high: 4, normal: 2, low: 1 })[r.priority];
    return { ...r, status, advice, linked, impacted, risk, proposal: approved ? undefined : p };
  }).sort((a, b) => b.risk - a.risk || a.id.localeCompare(b.id));
}

export function planCases(rows: ReturnType<typeof matrix>, scope: Scope) {
  const all = rows.filter((r) => !!r.probe === (scope === "probes") && (scope !== "high" || r.priority === "high"))
    .flatMap((r) => r.linked).filter((l) => l.eligible && Boolean(l.hold)===(scope==="quarantine")
      && (scope !== "changed" || l.affected || l.status!=="passed") && (scope !== "affected" || l.affected)
      && (scope !== "failed" || l.status === "failed") && (scope !== "unstable" || l.status === "mixed" || !!l.item.timing?.mixed));
  return [...new Map(all.map((l) => [l.item.id, l.draft])).values()];
}

function profile(run: LabRun) {
  const c = run.runContext;
  return JSON.stringify([run.attempt?.profile, c?.testRevision, c?.fixture, c?.driver, c?.layout, c?.appStart,
    run.baseline?.environment, run.baseline?.serviceRevisions]);
}

export function compareBuilds(a: CatalogModule, b: CatalogModule, id: string) {
  const scenario = (m: CatalogModule) => m.scenarios.find((s) => s.id === id);
  const control = scenario(a)?.last, candidate = scenario(b)?.last;
  const rules = (m: CatalogModule) => JSON.stringify([m.app, m.block, m.inspect_only, m.local, m.fresh_install?.exercise,
    m.fresh_install?.avd, m.fresh_install?.location, m.fresh_install?.grant, m.fresh_install?.required_packages, scenario(m)?.expect]);
  if (!control || !candidate || !a.regressions?.includes(id) || !b.regressions?.includes(id) ||
    !control.runContext?.layout || !control.runContext.driver.version || !control.durationMs || !candidate.durationMs ||
    !candidate.revisionMatches || !candidate.attempt?.id || candidate.attempt.id === control.attempt?.id ||
    candidate.attempt.profile !== b.fresh_install?.avd || candidate.baseline?.versionName !== b.version_name ||
    candidate.baseline?.draft?.before.runId !== candidate.attempt.id || candidate.baseline.draft.after?.runId !== candidate.attempt.id ||
    candidate.runContext?.apk === control.runContext.apk ||
    !/^[a-f0-9]{64}$/.test(candidate.runContext?.apk ?? "") || !startupBundle(candidate.runContext) || candidate.trafficTruncated ||
    !candidate.baseline?.verifiedAfter || candidate.businessIncomplete || !candidate.businessChecks?.length ||
    !Array.isArray(candidate.guard) || candidate.guard.length || profile(control) !== profile(candidate) || rules(a) !== rules(b)) return null;
  const lab: Lab = { dir: "", catalog: [a], tests: [], matrices: [], problems: [], running: null };
  const state = assess({ ...lab, catalog: [b] }, b, id, candidate);
  if (assess(lab, a, id, control) !== "passed" || (state !== "passed" && state !== "failed")) return null;
  if (state === "failed" && (candidate.attempt.status !== "failed" || !candidate.businessChecks.some((c) => c.status === "failed"))) return null;
  return { outcome: state === "failed" ? "regression" : "passed", change: state === "passed" ? Math.round((candidate.durationMs / control.durationMs - 1) * 100) : null,
    from: control.durationMs, to: candidate.durationMs };
}

export function soak(times: number[], failed: number, blocked: number) {
  const sorted = [...times].sort((a, b) => a - b);
  const n = sorted.length;
  return { passed: n, failed, blocked, unstable: n > 0 && failed > 0,
    p50: n ? (sorted[Math.floor((n - 1) / 2)] + sorted[Math.floor(n / 2)]) / 2 : null,
    p95: n ? sorted[Math.ceil(n * 0.95) - 1] : null };
}

export class EvidenceError extends Error {}

export interface Attempt {
  id?: string;
  file: string;
  scenario: string;
  state: "passed" | "failed" | "blocked";
  ms: number;
  layers: string[];
}

export async function runPlan(dir: string, planRevision: string, list: ReturnType<typeof planCases>, repeats: number,
  signal: AbortSignal, progress: (attempts: Attempt[]) => void, options: { mode: Scope; maxMs?: number; retries?: number; advanced?: (done:number)=>void } = { mode: "all" }) {
  const stress = options.mode === "stability";
  if (!list.length || !Number.isInteger(repeats) || repeats < (stress ? 2 : 1) || repeats > (stress ? 100 : 20))
    throw new Error(stress ? "Choose cases and 2–100 rounds." : "Choose cases and 1–20 rounds.");
  if (options.maxMs != null && (!stress || !Number.isSafeInteger(options.maxMs) || options.maxMs <= 0)) throw new Error("Use a positive time budget.");
  const retries=options.retries??0;
  if(!Number.isInteger(retries)||retries<0||retries>2|| (retries && ["probes","stability","quarantine","matrix"].includes(options.mode))) throw new Error("Choose 0–2 retries for a clean regression.");
  const campaignId = crypto.randomUUID();
  let baselineBuild:string|undefined;
  const builds = new Map<string, string>();
  const seen = new Set<string>();
  const attempts: Attempt[] = [];
  for (let round = 0; round < repeats; round++) {
    for (const [index,job] of list.entries()) {
     for(let retry=0;retry<=retries;retry++){
      if (signal.aborted) return;
      const { file, scenario, revision } = job;
      const id = await invoke<string>("lab_catalog_run", { regressionDir: dir, planRevision,
        campaign: { mode: options.mode, maxMs: options.maxMs, id: retry ? crypto.randomUUID() : campaignId,
          slot: retry ? 1 : round * list.length + index + 1, total: retry ? 1 : repeats * list.length, round: retry ? 1 : round + 1 },
        file, revision, scenarios: [scenario], serial: "", address: "" });
      if (!id || seen.has(id)) throw new Error("Missing or repeated attempt.");
      seen.add(id);
      progress([...attempts]);
      const lab = await finishAttempts(dir, signal, [job], [id]);
      if (signal.aborted) return;
      const module = lab?.catalog?.find((m) => m.file === file);
      const run = module?.scenarios.find((s) => s.id === scenario)?.last;
      if (lab?.dir !== dir || !module || module.revision !== revision || activeRuns(lab).length ||
        run?.attempt?.id !== id || run.attempt.profile !== job.profile || run.attempt.status === "stopped") {
        throw new Error("Lab or attempt changed. Check the latest evidence.");
      }
      const key = file + "#" + scenario;
      const signature = JSON.stringify([profile(run), run.runContext?.apk, startupBundle(run.runContext)]);
      if (builds.has(key) && signature !== builds.get(key)) throw new Error("Build or profile changed during the plan.");
      builds.set(key, signature);
      if(options.mode==="matrix"){
        const app=JSON.stringify([run.runContext?.apk,startupBundle(run.runContext),run.runContext?.fixture,run.baseline?.serviceRevisions]);
        if(baselineBuild && baselineBuild!==app) throw new Error("Matrix build or service pins changed.");
        baselineBuild=app;
      }
      const status = assess(lab, module, scenario, run);
      const state = status === "passed" || status === "failed" ? status : "blocked";
      attempts.push({ id, file, scenario, state, ms: run.durationMs, layers: [...new Set(run.businessChecks?.filter((c) => c.status !== "passed").map((c) => c.layer))] });
      options.advanced?.(round*list.length+index+1);
      progress([...attempts]);
      if (options.maxMs && run.durationMs > options.maxMs) throw new Error("Stability budget exceeded · " + run.durationMs + " ms. Remaining rounds stopped.");
      if (state === "blocked" || !run.baseline?.verifiedAfter || run.guard?.length || run.trafficTruncated) {
        const reason = startupIssue(run) ?? diagnosis(run.businessChecks ?? []) ?? "Review setup, guard or fixture evidence.";
        if (round * list.length + index + 1 < repeats * list.length) throw new Error("Plan paused. " + reason);
        if (options.mode === "probes" && state === "failed" && !run.guard?.length && !run.trafficTruncated) throw new EvidenceError(reason);
        throw new Error(reason);
      }
      if (state!=="failed" || run.businessIncomplete || !startupBundle(run.runContext) || !Array.isArray(run.guard) ||
          !run.revisionMatches || run.attempt.status!=="failed" || !run.businessChecks?.some(c=>c.status==="failed") ||
          run.baseline.draft?.after?.runId!==id || run.baseline.draft.before?.runId!==id ||
          [run.baseline.draft.before,run.baseline.draft.after].some(d=>d.enqueued!==0||d.pending!==0||d.orders!==0||d.outbox!==0)) break;
     }
    }
  }
}
