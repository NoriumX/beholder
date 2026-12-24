import type { LabAssignment } from "../../queries/lab";
import type { Device } from "../../store/types";
import { directTests, isBusyOn, scenarioMs } from "./summary";
import type { Lab, LabSuite } from "./types";

export function buildAssignments(choices: Record<string, string>, suites: LabSuite[], extra: Pick<LabAssignment, "environment" | "allowWrites">, runnable: (scenario: string) => boolean = () => true, cost: (scenario: string) => number = () => 1): LabAssignment[] {
  const bySuite = new Map<string, string[]>();
  for (const [serial, file] of Object.entries(choices)) {
    if (file) bySuite.set(file, [...(bySuite.get(file) ?? []), serial]);
  }
  const out: LabAssignment[] = [];
  for (const [file, serials] of bySuite) {
    const suite = suites.find((s) => s.file === file);
    if (!suite) continue;
    const scenarios = suite.scenarios.filter(runnable);
    const shared = { ...extra, environment: suite.environment ?? extra.environment };
    if (scenarios.length === 0) continue;
    if (serials.length === 1) {
      out.push({ serial: serials[0], suite: file, matrices: scenarios, ...shared });
      continue;
    }
    const load = serials.map(() => 0);
    const owner = new Map<string, number>();
    const weighted = scenarios.map((scenario) => ({ scenario, ms: Math.max(1, cost(scenario)) }));
    for (const { scenario, ms } of weighted.sort((a, b) => b.ms - a.ms)) {
      const lightest = load.indexOf(Math.min(...load));
      owner.set(scenario, lightest);
      load[lightest] += ms;
    }
    serials.forEach((serial, i) => {
      const matrices = scenarios.filter((scenario) => owner.get(scenario) === i);
      if (matrices.length) out.push({ serial, suite: file, matrices, ...shared });
    });
  }
  return out;
}

export function planDevices(lab: Lab, devices: Device[], choices: Record<string, string>, environment: string, allowWrites: boolean) {
  const selected = Object.entries(choices).filter(([, file]) => file);
  const unavailable = selected.find(([serial]) =>
    !devices.some((d) => d.serial === serial && d.state === "Online") || isBusyOn(lab, serial));
  if (unavailable) return { assignments: [], problem: `${unavailable[0]} is busy or offline. Deselect it or refresh devices.` };

  const suites = lab.suites ?? [];
  const runnable = (scenario: string) => runnableScenario(lab, scenario);
  const claims = new Map<string, string>();
  const assignments = buildAssignments(choices, suites, { environment, allowWrites: allowWrites || undefined }, runnable, (s) => scenarioMs(lab, s));
  for (const assignment of assignments) {
    for (const scenario of assignment.matrices ?? []) {
      const folder = directTests(lab.tests, scenario.replace(/\/$/, ""));
      for (const key of folder.length ? folder.map((t) => t.path) : [scenario]) {
        const owner = claims.get(key);
        if (owner && owner !== assignment.serial) {
          return { assignments, problem: `Shared test on ${owner} and ${assignment.serial}. Assign it to one device to keep reports separate.` };
        }
        claims.set(key, assignment.serial);
      }
    }
    const env = lab.environments?.find((e) => e.file === assignment.environment);
    if (assignment.environment && !env) return { assignments, problem: `${assignment.environment} does not exist.` };
    if (env?.checkpoint && !devices.find((d) => d.serial === assignment.serial)?.is_emulator) {
      return { assignments, problem: "Saved starting states require an emulator. Deselect the physical device or change the environment." };
    }
  }
  const idle = selected.find(([serial]) => !assignments.some((a) => a.serial === serial));
  return { assignments, problem: idle ? `No runnable scenarios left for ${idle[0]}. Choose another suite or deselect it.` : null };
}

function runnableScenario(lab: Lab, scenario: string) {
  const matrix = lab.matrices.find((m) => m.file === scenario);
  if (matrix && !matrix.rows?.length) return false;
  const path = matrix?.test ?? scenario;
  const test = lab.tests.find((t) => t.path === path);
  if (test) return test.steps !== 0;
  return directTests(lab.tests, path.replace(/\/$/, "")).some((t) => t.steps !== 0);
}

export function suggestSuites(lab: Lab, devices: Device[], current: LabSuite) {
  const available = devices.filter((d) => d.is_emulator && d.state === "Online" && !isBusyOn(lab, d.serial));
  const suites = [current, ...(lab.suites ?? []).filter((s) => s.file !== current.file)];
  const choices: Record<string, string> = {};
  for (const suite of suites) {
    const device = available[Object.keys(choices).length];
    if (!device) break;
    if (!suite.scenarios.some((scenario) => runnableScenario(lab, scenario))) {
      if (suite === current) break;
      continue;
    }
    const next = { ...choices, [device.serial]: suite.file };
    if (!planDevices(lab, devices, next, "", false).problem) choices[device.serial] = suite.file;
    else if (suite === current) break;
  }
  return choices;
}
