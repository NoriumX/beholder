import { catalogId, makeScenario, type CatalogAction, type CatalogModule, type CatalogScenario } from "./catalog";
import type { Recording } from "./caseDraft";

export interface ScenarioDraft {
  path: CatalogAction[];
  values: Record<string, string>;
}

export function matchingScenarios(module: CatalogModule, path: CatalogAction[]) {
  return module.scenarios.filter((s) => s.actions.length === path.length && s.actions.every((id, i) => id === path[i].id));
}

export function reviewedScenario(module: CatalogModule, draft: ScenarioDraft, name: string, feature: string, requires: string,
  values: Record<string, string>, template?: CatalogScenario) {
  if (!draft.path.length) throw new Error("Resolve the plan first.");
  const matches = matchingScenarios(module, draft.path);
  if (matches.length && (!template || !matches.includes(template))) throw new Error("Choose which starting state and checks to reuse.");
  const scenario = makeScenario(module, draft.path, name, feature, requires, values);
  if ([name, feature, requires, ...Object.values(scenario.values)].some((s) => !s.trim() || s.includes("{{") || /[\r\n]/.test(s))) {
    throw new Error("Complete the starting state, name, feature and all test values.");
  }
  if (scenario.mode === "navigate" && (!(module.local ?? module.cockpit) || !module.block.length)) {
    throw new Error("Navigation requires configured services and blocked request paths.");
  }
  if (template?.expect) scenario.expect = template.expect;
  return scenario;
}

export function tapOptions(module: CatalogModule, recording: Recording, index: number) {
  if (recording.taps[index] !== null) return [];
  return (recording.tapCandidates?.[index] ?? []).filter((id) => id && !module.inspect_only.includes(id));
}

export function recordedAction(module: CatalogModule, recording: Recording, name: string, from: string, to: string, visible: string,
  choices: Record<number, string> = {}): CatalogAction {
  if (recording.app !== module.app || !recording.taps.length || !visible || !recording.finalCandidates?.includes(visible)) {
    throw new Error("Record taps on this app and select an observed final check.");
  }
  const taps = recording.taps.map((tap, index) => {
    const id = tap ?? choices[index];
    if (!id || module.inspect_only.includes(id) || (!tap && !tapOptions(module, recording, index).includes(id))) {
      throw new Error("Resolve each missing tap with an observed control or record again.");
    }
    return { visible: id, tap: true };
  });
  if (![name, from, to].every((s) => s.trim())) throw new Error("Name the action and both screens.");
  return { id: catalogId(name, module.actions.map((a) => a.id), "action"), name: name.trim(), from: from.trim(), to: to.trim(),
    steps: [...taps, { visible }] };
}
