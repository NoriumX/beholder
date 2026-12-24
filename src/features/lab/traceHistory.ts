import type { CasePlan } from "./caseDraft";

export type Facts = CasePlan["expect"];
type Action = CasePlan["steps"][number]["action"];

export interface Recording {
  version: number;
  plan: CasePlan;
  initial: Facts;
  complete: boolean;
  attempts: {
    atMs: number;
    ack: "confirmed" | "rejected" | "unknown";
    action: Action;
    observations: { atMs: number; facts: Facts }[];
  }[];
}

export function linear(trace: Recording) {
  return trace.plan.steps.every(({ action, when }) =>
    !("run" in action) && !Object.keys(when ?? {}).length);
}

export function atInput(trace: Recording, index: number) {
  const attempt = trace.attempts[index];
  const previous = trace.attempts[index - 1]?.observations;
  const before = index === 0 ? trace.initial : previous?.[previous.length - 1]?.facts;
  const step = linear(trace) ? trace.plan.steps[index] : undefined;
  const final = step && index === trace.plan.steps.length - 1;
  const expected = { ...step?.expect, ...(final && trace.plan.expect) };
  const reject = Object.entries(step?.reject ?? {});
  const forbidden = reject.length ? attempt.observations.findIndex(({ facts }) =>
    reject.every(([key, value]) => fact(facts, key) === value)) : -1;
  return { attempt, before, expected, reject, forbidden };
}

export function fact(facts: Facts | undefined, key: string) {
  return facts && Object.prototype.hasOwnProperty.call(facts, key) ? facts[key] : undefined;
}

export function display(value: Facts[string] | undefined) {
  if (value === undefined) return "Missing";
  return value === "" ? "Empty" : String(value);
}
