import { probeCases, soak, type Inventory, type Requirement } from "./androidPlan";
import type { CatalogModule } from "./catalog";
import type { Sample } from "./coverage";
import { startupIssue } from "./summary";
import type { LabRun } from "./types";

export type CaseSample = Sample & { campaign: NonNullable<Sample["campaign"]> };

function blocked(s: Sample) {
  return s.blocked || !s.verified || s.partial || !s.profile || !s.conditions || !s.build || !s.revision;
}

export function campaigns(history: Sample[]) {
  const groups = new Map<string, Map<number, CaseSample>>();
  for (const s of history) {
    const c = s.campaign;
    if (!c) continue;
    const slots = groups.get(c.id) ?? new Map<number, CaseSample>();
    if (!slots.has(c.slot)) slots.set(c.slot, s as CaseSample);
    groups.set(c.id, slots);
  }
  const previous = new Map<string, CaseSample>();
  const defects = new Set<string>();
  const builds = new Map<string, number>();
  const sorted = [...groups.values()].map((slots) => [...slots.values()].sort((a,b) => a.campaign.slot - b.campaign.slot))
    .sort((a,b) => a[0].at - b[0].at);
  return sorted.map((samples) => {
    const { id, total, mode } = samples[0].campaign;
    const entries = samples.map((s) => {
      const key = JSON.stringify([mode === "probes", s.scenario, s.row, s.revision, s.conditions]);
      const prior = !blocked(s) && previous.get(key);
      const defect = key + "/" + s.failureLayer;
      const change = !prior ? "first" : s.ok ? prior.ok ? "stable" : "fixed" :
        prior.ok ? defects.has(defect) ? "reopened" : "regression" : prior.failureLayer === s.failureLayer ? "recurring" : "changed";
      if (!blocked(s)) {
        previous.set(key, s);
        if (!s.ok && s.failureLayer) defects.add(defect);
      }
      if (s.build && !builds.has(s.build)) builds.set(s.build, builds.size + 1);
      return { ...s, change, blocked: !!blocked(s), buildNumber: s.build && builds.get(s.build),
        overBudget: !!s.campaign.maxMs && (s.scenarioMs ?? s.ms) > s.campaign.maxMs };
    });
    const passed = entries.filter(s => !s.blocked && s.ok).length;
    const failed = entries.filter(s => !s.blocked && !s.ok).length;
    const complete = samples.length === total && !entries.some(s => s.campaign.mode !== mode || s.campaign.total !== total);
    return { id, mode, at: samples[0].at, total, complete, passed, failed, blocked: samples.length - passed - failed, entries };
  }).reverse();
}

export function stability(samples: Sample[]) {
  const valid = samples.filter(s => !blocked(s));
  const passing = valid.filter(s => s.ok).sort((a,b) => a.at - b.at);
  const same = new Set(passing.map(s => s.profile)).size === 1;
  const duration = (s: Sample) => s.scenarioMs ?? s.ms;
  function change(values: number[]) {
    if (!same || values.length < 4 || values.length !== passing.length) return null;
    const n = Math.floor(values.length / 2);
    const early = soak(values.slice(0,n),0,0).p50!;
    const late = soak(values.slice(-n),0,0).p50!;
    return early > 0 ? Math.round((late / early - 1) * 100) : null;
  }
  return { ...soak(passing.map(duration),valid.length - passing.length,samples.length - valid.length),
    timeChange: change(passing.map(duration)), memoryChange: change(passing.flatMap(s => s.peakRssBytes ?? [])),
    cpuChange: change(passing.flatMap(s => s.cpuPercent ?? [])) };
}

export function coverageGaps(catalog: CatalogModule[], requirements: Requirement[], proposals: Inventory["proposals"]) {
  const probes = probeCases({ requirements, proposals, revision: "" });
  const mapped = new Set(requirements.filter(r => !r.probe).flatMap(r => {
    const p = proposals[r.id];
    return p?.file ? [...r.cases, p.file + "#" + p.scenario] : r.cases;
  }));
  const unlinked: string[] = [];
  const missing: { file: string; name: string; kind: string }[] = [];
  let total = 0, unused = 0, unreachable = 0, transitions = 0;
  for (const m of catalog) {
    const cases = m.scenarios.filter(s => !probes.has(m.file + "#" + s.id) && !s.draft_only);
    if (!cases.length) continue;
    for (const s of cases) {
      const key = m.file + "#" + s.id;
      total++;
      if (!mapped.has(key)) unlinked.push(key);
    }
    if (!m.actions?.length) continue;
    const used = new Set(cases.flatMap(s => s.actions));
    const pairs = new Set(cases.flatMap(s => s.actions.slice(1).map((id,i) => s.actions[i] + "/" + id)));
    const reachable = new Set(cases.map(s => m.actions.find(a => a.id === s.actions[0])?.from).filter(Boolean));
    for (const state of reachable) for (const a of m.actions) if (a.from === state) reachable.add(a.to);
    for (const a of m.actions) {
      if (!used.has(a.id)) {
        const connected = reachable.has(a.from);
        if (connected) unused++;
        else unreachable++;
        missing.push({ file: m.file, name: a.name ?? a.id, kind: connected ? "Unused" : "Unreachable" });
      }
      if (!used.has(a.id)) continue;
      for (const b of m.actions) if (a.to === b.from && used.has(b.id) && !pairs.has(a.id + "/" + b.id)) {
        transitions++;
        missing.push({file:m.file, name:(a.name ?? a.id) + " → " + (b.name ?? b.id), kind:"Missing transition"});
      }
    }
  }
  return { total, linked:total - unlinked.length, unlinked, unused, unreachable, transitions, missing };
}

export function readiness(r: { high:number; verified:number; total:number; unlinked:number; overBudget?:boolean; incomplete?:boolean }) {
  if (r.high || r.overBudget) return "At risk";
  return r.incomplete || !r.total || r.verified < r.total || r.unlinked ? "Incomplete" : "Verified";
}

export function explain(run: LabRun) {
  if (run.ok) return null;
  const step = run.steps?.find(s => /^(fail|failed|error|errored)$/.test(s.status));
  const failed = run.businessChecks?.filter(c => c.status === "failed") ?? [];
  const transport = failed.find(c => c.layer === "HTTP" && /Disconnected|Timeout|No response|HTTP [45]\d\d/i.test(c.observed ?? ""));
  const focus = (step && /network|http/i.test(step.kind + " " + step.reason) && transport) ||
    failed.find(c => c.layer === "Queue") || transport || failed.find(c => c.layer === "HTTP" && c.label.includes("JSON")) || failed[0];
  const issue = startupIssue(run);
  const layer = issue ? "Setup" : focus?.layer ?? (step ? "Step" : "Setup");
  const causes = { Queue:"Check write scheduling and duplicate dispatch.", HTTP:"Check the first response and session contract.",
    SQLite:"Check the local transaction and stored values.", UI:"Check rendering, navigation and control availability.",
    SQL:"Check the server transaction.", Events:"Check event delivery and order.", Recovery:"Check retry order and restoration.",
    Step:"Inspect the first failing action.", Setup:"Verify capture and startup before attributing a defect." };
  return { layer, step:step && step.index + 1, confidence:issue ? "low" : focus && focus.observed != null ? "high" : step ? "medium" : "low",
    evidence:issue ?? (focus && focus.label + " · expected " + focus.expected + " · observed " + (focus.observed ?? "missing")),
    cause:causes[layer], missing:run.businessChecks?.filter(c => c.status === "missing").length ?? 0 };
}

export type Variation = { from:string; title:string; fixture:string; probe:boolean; layer?:string };
export function faultSuggestions(from:string, variations:Variation[], existing:Requirement[]) {
  const additions: Requirement[] = [];
  for (const v of variations) {
    if (v.from !== from || existing.some(r => r.generate?.from === from && r.generate.fixture === v.fixture)) continue;
    const base = ("check-" + v.fixture).slice(0,90);
    let id = base;
    for (let i=2; [...existing,...additions].some(r => r.id.toLowerCase() === id.toLowerCase()); i++) id = base + "-" + i;
    additions.push({ id, title:v.title, priority:"high", cases:[], probe:v.probe, expected:v.probe?v.layer:undefined, generate:{from, fixture:v.fixture} });
  }
  return additions;
}
