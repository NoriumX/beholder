import { compareMap, isNamedVisit } from "../lab/catalog";
import { coverage } from "../lab/coverage";
import { checkId, navigation } from "./navigation";
import type { Lab, LabRun } from "../lab/types";
import type { ScreenMap } from "./types";

type Check = { id: string; kind: "Value" | "Visible"; cases: Set<string> };
export type ScreenChecks = { label: "Value checked" | "Visibility only" | "No checks"; checks: Check[] };

export function labChecks(map: ScreenMap, lab: Lab) {
  const tests = new Map(lab.tests.map((test) => [test.path, test.app]));
  const modules = new Map(lab.catalog?.map((module) => [module.file, module.app]));
  const cases: { name: string; run: LabRun }[] = [];
  const byId = new Map<string, Check[]>();
  for (const { target, name, group, last, state } of coverage(lab, [])) {
    if (state !== "passed" || !last || target.kind === "suite") continue;
    const app = target.kind === "catalog" ? modules.get(target.id) : tests.get(target.id);
    if (!app || app !== map.app) continue;
    if (target.kind === "test" && target.matrix) {
      const matrix = lab.matrices.find((m) => m.file === target.matrix);
      if (matrix?.test !== target.id || (matrix.app && matrix.app !== app)) continue;
    }
    const label = target.kind === "catalog" || target.matrix ? group + " / " + name : name;
    cases.push({ name: label, run: last });
    for (const step of last.steps ?? []) {
      const id = checkId(step);
      if (!id) continue;
      const kind = step.kind === "assert" ? "Value" : "Visible";
      const checks = byId.get(id) ?? [];
      let check = checks.find((item) => item.kind === kind);
      if (!check) {
        check = { id, kind, cases: new Set() };
        checks.push(check);
        byId.set(id, checks);
      }
      check.cases.add(label);
    }
  }

  const screens = new Map<string, ScreenChecks>();
  for (const screen of map.screens) {
    if (isNamedVisit(screen)) screens.set(screen.name, { label: "No checks", checks: [] });
  }
  const shared: string[] = [];
  const missing: string[] = [];
  for (const match of compareMap([...byId.keys()], map)) {
    if (match.screens.length !== 1) {
      (match.screens.length ? shared : missing).push(match.id);
      continue;
    }
    const screen = screens.get(match.screens[0])!;
    screen.checks.push(...byId.get(match.id)!);
    screen.label = screen.checks.some((c) => c.kind === "Value") ? "Value checked" : "Visibility only";
  }
  const counts = { "Value checked": 0, "Visibility only": 0, "No checks": 0 };
  for (const { label } of screens.values()) counts[label]++;
  return { screens, counts, shared, missing, ...navigation(map, cases) };
}
