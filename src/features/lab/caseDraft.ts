type Facts = Record<string, string | number | boolean>;

export interface Recording {
  epoch: number;
  since: number;
  serial: string;
  app: string;
  taps: (string | null)[];
  tapCandidates?: string[][];
  candidates: string[];
  finalCandidates?: string[];
}

interface Step {
  action: { tap: string } | { type: { into: string; text: string } } | { run: string };
  note?: string | null;
  expect?: Facts;
  reject?: Facts;
  when?: Facts;
  before?: Facts;
  order?: { id: string; path: string };
}

export interface CasePlan {
  name: string;
  mode: string;
  steps: Step[];
  before: Facts;
  expect: Facts;
  flows?: Record<string, Step[]>;
}

export interface CaseDocument {
  plan: CasePlan;
  file: string;
}

export function boundaries(plan: CasePlan, field: string, limit: number) {
  const targets = plan.steps.filter((step) => "type" in step.action && step.action.type.into === field);
  if (targets.length !== 1 || ![limit - 1, limit, limit + 1].every(Number.isSafeInteger)) {
    throw new Error("Choose one numeric input with a single typing step.");
  }
  return [limit - 1, limit, limit + 1].map((value) => {
    const copy = structuredClone(plan);
    copy.steps[plan.steps.indexOf(targets[0])].action = { type: { into: field, text: String(value) } };
    copy.name = plan.name + " · " + value;
    return copy;
  });
}

export function draft(recording: Recording, field: string, before: string, expect: string): CasePlan {
  if (!recording.taps.length) throw new Error("Record at least one tap.");
  if (!field.trim() || !before || !expect || before === expect) {
    throw new Error("Choose a text field and two distinct values.");
  }
  const key = `text.${field.trim()}`;
  return {
    name: `Check ${field.trim()}`,
    mode: "regression",
    steps: recording.taps.map((tap) => {
      if (!tap?.trim()) throw new Error("Resolve every unidentified tap first.");
      return { action: { tap: tap.trim() } };
    }),
    before: { [key]: before },
    expect: { [key]: expect },
  };
}

export function tapCounts(plan: CasePlan) {
  const counts = new Map<string, number>();
  for (const steps of [plan.steps, ...Object.values(plan.flows ?? {})]) {
    for (const { action } of steps) {
      if ("tap" in action) counts.set(action.tap, (counts.get(action.tap) ?? 0) + 1);
    }
  }
  return counts;
}

export function repair(plan: CasePlan, from: string, to: string): CasePlan {
  if (!to.trim() || to.trim() === from) throw new Error("Choose a different ID.");
  if (!tapCounts(plan).has(from)) throw new Error("Tap ID not found in this plan.");
  const update = (steps: Step[]) => steps.map((step) =>
    "tap" in step.action && step.action.tap === from
      ? { ...step, action: { tap: to.trim() } } : step);
  return {
    ...plan,
    steps: update(plan.steps),
    flows: Object.fromEntries(Object.entries(plan.flows ?? {}).map(([key, steps]) => [key, update(steps)])),
  };
}

export function sentence({ action }: Step) {
  if ("tap" in action) return `Tap ${action.tap}`;
  if ("run" in action) return `Run ${action.run}`;
  return `Type into ${action.type.into}`;
}
