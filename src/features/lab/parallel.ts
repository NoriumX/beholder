import type { LabAssignment } from "../../queries/lab";
import type { LabSuite } from "./types";

export function buildAssignments(choices: Record<string, string>, suites: LabSuite[], extra: Pick<LabAssignment, "environment" | "allowWrites">, runnable: (scenario: string) => boolean = () => true): LabAssignment[] {
  const bySuite = new Map<string, string[]>();
  for (const [serial, file] of Object.entries(choices)) {
    if (file) bySuite.set(file, [...(bySuite.get(file) ?? []), serial]);
  }
  const out: LabAssignment[] = [];
  for (const [file, serials] of bySuite) {
    const suite = suites.find((s) => s.file === file);
    if (!suite) continue;
    const scenarios = suite.scenarios.filter(runnable);
    if (scenarios.length === 0) continue;
    if (serials.length === 1) {
      out.push({ serial: serials[0], suite: file, matrices: scenarios, ...extra });
      continue;
    }
    serials.forEach((serial, i) => {
      const matrices = scenarios.filter((_, index) => index % serials.length === i);
      if (matrices.length) out.push({ serial, suite: file, matrices, ...extra });
    });
  }
  return out;
}
