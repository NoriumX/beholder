import type { LabRun } from "./types";
import type { Screen, ScreenMap } from "../screenmap/types";

export interface CatalogStep {
  visible: string;
  equals?: string | null;
  equals_var?: string | null;
  tap?: boolean;
  type_var?: string | null;
}

export interface CatalogAction {
  id: string;
  name: string;
  from: string;
  to: string;
  steps: CatalogStep[];
}

export interface CatalogScenario {
  id: string;
  draft_only?: boolean;
  name: string;
  feature: string;
  requires: string;
  actions: string[];
  values: Record<string, string>;
  mode: "inspect" | "navigate";
  expect?: {
    within_ms?: number | null;
    sqlite?: { database: string; table: string; before: number | "missing"; after: number } | null;
    requests?: { method: string; path: string; status: number; count: number }[];
    screens?: string[];
  };
  last?: LabRun | null;
}

export interface CatalogServices {
  environment: string;
  services: string[];
  fixture?: {
    id: string;
    service: string;
    service_revisions?: Record<string, string>;
    draft_revision?: string;
    scoped_draft?: boolean;
    connectivity_service?: string;
    post_reads?: { service: string; path: string }[];
    simulate_post?: { service: string; path: string };
    delivery?: { order_id: string; retry_after_ms?: number; observe_ms: number; recover_after_commit?: boolean; restart_receiver?: boolean; restart_after_ack?: boolean };
  };
}

export interface CatalogModule {
  file: string;
  parallelInstall?: boolean;
  regressions?: string[];
  revision: string;
  name: string;
  app: string;
  version_name?: string;
  fresh_install?: {
    avd: string;
    apk: string;
    version_code: number;
    grant?: string[];
    required_packages?: string[];
    location?: { latitude: number; longitude: number };
    outbox?: { database: string; table: string; restart_client?: boolean };
  };
  cockpit: CatalogServices | null;
  local?: CatalogServices;
  block: string[];
  inspect_only: string[];
  actions: CatalogAction[];
  scenarios: CatalogScenario[];
}

export function compatibleActions(module: CatalogModule, path: CatalogAction[]) {
  const state = path[path.length - 1]?.to;
  return module.actions.filter((action) => !state || action.from === state);
}

export function proposeActions(module: CatalogModule, request: string, path: CatalogAction[]) {
  if (request.length > 2048) throw new Error("Use a shorter sequence of action names.");
  const normalize = (value: string) => value.normalize("NFKC").toLowerCase().trim().replace(/\s+/g, " ");
  const parts = request.trim().replace(/[.!]$/, "").split(/,?\s+then\s+|→|\n|;/i);
  if (path.length + parts.length > 64) throw new Error("Review at most 64 actions together.");
  const next = [...path];
  for (const part of parts) {
    const phrase = normalize(part);
    if (!phrase) throw new Error("Enter an action name for each step.");
    const options = compatibleActions(module, next).filter((action) =>
      normalize(action.name) === phrase || normalize(action.id) === phrase);
    if (options.length > 1) throw new Error(`More than one action matches “${part}”. Choose an action below.`);
    if (options.length === 0) throw new Error(`No reachable action matches “${part}”. Check the name and starting screen.`);
    next.push(options[0]);
  }
  return next;
}

export function checkedIds(actions: CatalogAction[], run?: LabRun | null) {
  const passed = new Set(run?.steps?.filter((step) => step.kind === "await" && step.status === "pass").map((step) => step.target));
  const ids = new Set(actions.flatMap((action) => action.steps.map((step) => step.visible)));
  return [...ids].filter((id) => passed.has("visible id=" + id));
}

export function isNamedVisit(screen: Screen) {
  return screen.visits > 0 && screen.name.trim() !== "" && screen.name !== "(no screen view)";
}

export function compareMap(ids: string[], map: ScreenMap) {
  const matches = new Map(ids.map((id) => [id, new Set<string>()]));
  for (const screen of map.screens) {
    if (!isNamedVisit(screen)) continue;
    for (const id of screen.readOnlyIds ?? []) matches.get(id)?.add(screen.name);
    for (const element of screen.elements) {
      if (element.kind === "testId") matches.get(element.id)?.add(screen.name);
    }
  }
  return Array.from(matches, ([id, names]) => ({ id, screens: [...names].sort() }));
}

export function inspectionGroups(module: CatalogModule, selected: CatalogScenario) {
  const actions = new Map(module.actions.map((action) => [action.id, action]));
  const screen = actions.get(selected.actions[0])?.from;
  const sameScreen = (scenario: CatalogScenario) =>
    scenario.mode === "inspect" && scenario.actions.every((id) => {
      const action = actions.get(id);
      return action && action.from === screen && action.to === screen;
    });
  const available = sameScreen(selected) ? module.scenarios.filter((s) => s.id !== selected.id && sameScreen(s)) : [];
  const feature = available.filter((s) => s.feature === selected.feature);
  return { screen, feature, available };
}

export function actionMode(path: CatalogAction[]): CatalogScenario["mode"] {
  return path.some((action) => action.steps.some((step) => step.tap || step.type_var)) ? "navigate" : "inspect";
}

export function parameters(path: CatalogAction[]) {
  const keys = path.flatMap((action) => action.steps.flatMap((step) => [step.equals_var, step.type_var]));
  return [...new Set(keys.filter((key): key is string => !!key))];
}

export function catalogId(name: string, taken: string[], fallback: string) {
  const base = name.toLowerCase().normalize("NFKD").replace(/\p{M}/gu, "").replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 90) || fallback;
  let id = base;
  for (let i = 2; taken.includes(id); i++) id = base + "-" + i;
  return id;
}

export function makeScenario(module: CatalogModule, path: CatalogAction[], name: string, feature: string, requires: string, inputs: Record<string, string>): CatalogScenario {
  return {
    id: catalogId(name, module.scenarios.map((s) => s.id), "scenario"),
    name: name.trim(),
    feature: feature.trim(),
    requires: requires.trim(),
    actions: path.map((a) => a.id),
    mode: module.fresh_install ? "navigate" : actionMode(path),
    values: Object.fromEntries(parameters(path).map((key) => [key, inputs[key] ?? ""])),
  };
}
