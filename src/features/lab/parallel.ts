import type { LabAssignment } from "../../queries/lab";
import type { LabSuite } from "./types";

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
    for (const scenario of [...scenarios].sort((a, b) => cost(b) - cost(a))) {
      const lightest = load.indexOf(Math.min(...load));
      owner.set(scenario, lightest);
      load[lightest] += cost(scenario);
    }
    serials.forEach((serial, i) => {
      const matrices = scenarios.filter((scenario) => owner.get(scenario) === i);
      if (matrices.length) out.push({ serial, suite: file, matrices, ...shared });
    });
  }
  return out;
}
