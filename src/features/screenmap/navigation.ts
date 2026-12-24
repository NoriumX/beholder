import { compareMap, isNamedVisit } from "../lab/catalog";
import type { LabRun, LabStep } from "../lab/types";
import { pathNames, type Stop } from "./testPath";
import type { ScreenMap, ScreenMapStatus, Transition } from "./types";

type Case = { name: string; run: LabRun };
export type RouteChecks = Map<Transition, Map<string, Set<string>>>;

export function checkId(step: LabStep) {
  if (step.status !== "pass" || step.shutdown || !step.target) return;
  if (step.kind === "assert") return /^id=(\S+) equals .+$/.exec(step.target)?.[1];
  if (step.kind === "await") return /^visible id=(\S+)$/.exec(step.target)?.[1];
}

const passive = new Set(["await", "idle", "assert", "echo"]);

function checkedArrival(steps: LabStep[], start: number, end: number, unique: Map<string, string>, screen: string) {
  for (let i = start; i < end && passive.has(steps[i].kind); i++) {
    const id = checkId(steps[i]);
    if (id && unique.get(id) === screen) return true;
  }
  return false;
}

export function navigation(map: ScreenMap, cases: Case[]) {
  const screens = new Map(map.screens.filter(isNamedVisit).map((s) => [s.name, s]));
  const ids = [...screens.values()].flatMap((s) => [...(s.readOnlyIds ?? []), ...s.elements.map((e) => e.id)]);
  const unique = new Map(compareMap(ids, map).filter((m) => m.screens.length === 1).map((m) => [m.id, m.screens[0]]));
  const routes: RouteChecks = new Map();
  const journeys: { name: string; path: string[] }[] = [];
  for (const edge of map.transitions) {
    if (edge.count > 0 && screens.has(edge.from) && screens.has(edge.to)) routes.set(edge, new Map());
  }
  for (const { name, run } of cases) {
    const steps = run.steps ?? [];
    if (!run.device || run.runContexts?.length || steps.some((s, i) =>
      s.status !== "pass" || s.shutdown || s.test || s.index !== i || s.e2eTest !== steps[0].e2eTest)) continue;
    const visits = steps.flatMap((step, i) => step.screens?.length ? [{
      at: i, screen: step.screens.length === 1 ? step.screens[0] : "", segment: step.screenSegment,
    }] : []);
    const first = visits[0];
    if (!first) continue;
    const path = [first.screen];
    let continuous = steps[0].kind === "launch" && steps.slice(1, first.at + 1).every((s) => passive.has(s.kind));
    for (let i = 1; i < visits.length; i++) {
      const from = visits[i - 1];
      const to = visits[i];
      const edge = map.transitions.find((e) => e.from === from.screen && e.to === to.screen);
      const evidence = edge && routes.get(edge);
      const actions = steps.slice(from.at + 1, to.at + 1).filter((s) => !passive.has(s.kind));
      const tap = actions.length === 1 && actions[0].kind === "tap" ? /^id=(\S+)$/.exec(actions[0].target ?? "")?.[1] : null;
      const control = screens.get(from.screen)?.elements.some((e) => e.kind === "testId" && e.id === tap);
      const checked = tap && checkedArrival(steps, actions[0].index + 1, visits[i + 1]?.at ?? steps.length, unique, to.screen);
      if (!edge || !evidence || !tap || !control || unique.get(tap) !== from.screen || !checked ||
        !from.segment || !Number.isSafeInteger(from.segment) || from.segment < 1 || from.segment !== to.segment || (edge.via.length && !edge.via.some((v) => v.element === tap && v.count > 0))) {
        continuous = false;
        continue;
      }
      if (!evidence.has(tap)) evidence.set(tap, new Set());
      evidence.get(tap)!.add(name);
      if (continuous) path.push(to.screen);
    }
    if (path.length > 1) journeys.push({ name, path });
  }
  const gaps = [...routes].filter(([, evidence]) => !evidence.size).map(([edge]) => edge);
  function pathCases(path: string[]) {
    return journeys.filter((j) => path.length > 1 && path.every((screen, i) => j.path[i] === screen)).map((j) => j.name);
  }
  return { routes, gaps, pathCases };
}

export function launchGaps(status: ScreenMapStatus, pathCases: (path: string[]) => string[]) {
  const gaps = new Set<string>();
  const named = new Set(status.map.screens.filter(isNamedVisit).map((s) => s.name));
  for (const target of named) {
    const path = pathNames(status, target);
    if (path.length > 2 && path.every((name) => named.has(name)) && !pathCases(path).length) gaps.add(target);
  }
  return gaps;
}

export function routeDraft(path: Stop[], routes: RouteChecks) {
  return path.map((stop, i) => {
    const next = path[i + 1];
    if (!next || stop.check.tap) return stop;
    const match = [...routes].find(([e]) => e.from === stop.screen.name && e.to === next.screen.name);
    if (!match) return stop;
    const controls = [...match[1].keys()];
    const tap = controls.length === 1 ? controls[0] : "";
    return { ...stop, check: { ...stop.check, tap } };
  });
}
