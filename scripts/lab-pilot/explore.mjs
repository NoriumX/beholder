import { spawnSync } from "node:child_process";
import { readFileSync, statSync } from "node:fs";
import { explore } from "../../src/features/lab/explore.ts";

const [path, seed = "1", mode] = process.argv.slice(2);
try {
  if (!path || !statSync(path).isFile() || statSync(path).size > 4 * 1024 * 1024) {
    throw new Error("Expected a trace file up to 4 MiB.");
  }
  if (mode && mode !== "--all") throw new Error("Unknown exploration mode.");
  const document = readFileSync(path, "utf8");
  const evaluate = async (input) => {
    const result = spawnSync(process.env.BEHOLDER_ENGINE ?? "target/debug/bh-engine", ["replay", "-"], {
      input, encoding: "utf8", timeout: 10000,
    });
    if (![0, 1, 2].includes(result.status)) throw new Error("The engine could not replay this trace.");
    const decision = JSON.parse(result.stdout);
    if (decision.verdict !== ["pass", "fail", "inconclusive"][result.status]) throw new Error("Engine verdict disagrees with exit status.");
    return decision;
  };
  const report = await explore(document, Number(seed), evaluate);
  while (mode === "--all" && report.remaining) {
    const next = await explore(document, Number(seed), evaluate, report.cases.length);
    report.cases.push(...next.cases);
    report.remaining = next.remaining;
  }
  console.log(JSON.stringify(report));
  process.exitCode = report.cases.some((c) => c.expected !== c.actual) ? 1 : report.remaining ? 2 : 0;
} catch {
  console.error("Exploration requires a passing v1 JSON trace with input, a valid seed and a local engine.");
  process.exitCode = 3;
}
