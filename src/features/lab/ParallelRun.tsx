import { useState } from "react";
import { Play } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { toast } from "../../components/ui/toast";
import { qError } from "../../lib/query";
import { useRunLabParallel } from "../../queries/lab";
import { useAdbDevicesQuery } from "../../queries/devices";
import { buildAssignments } from "./parallel";
import { useLabSession } from "./setupStore";
import { directTests, isBusyOn, scenarioMs, suiteName } from "./summary";
import type { Lab, LabEnvironment } from "./types";

function scenarioRunnable(lab: Lab, scenario: string): boolean {
  const matrix = lab.matrices.find((m) => m.file === scenario);
  const path = matrix?.test ?? scenario;
  const test = lab.tests.find((t) => t.path === path);
  if (test) return test.steps !== 0;
  return directTests(lab.tests, path.replace(/\/$/, "")).some((t) => t.steps !== 0);
}

export function ParallelRun({ lab, env }: { lab: Lab; env: LabEnvironment | undefined }) {
  const devices = (useAdbDevicesQuery().data ?? []).filter((d) => d.state === "Online");
  const suites = lab.suites ?? [];
  const [choices, setChoices] = useState<Record<string, string>>({});
  const allowWrites = useLabSession((s) => s.allowWrites);
  const run = useRunLabParallel();
  const assignments = buildAssignments(choices, suites, { environment: env?.file ?? "", allowWrites: allowWrites || undefined }, (scenario) => scenarioRunnable(lab, scenario), (scenario) => scenarioMs(lab, scenario));
  const busy = devices.some((d) => isBusyOn(lab, d.serial));
  if (devices.length < 2 || suites.length === 0) return null;
  return (
    <section className="mb-4 rounded-[10px] bg-surface ring-1 ring-line">
      <header className="flex items-baseline gap-2 border-b border-line px-3.5 py-2.5">
        <h2 className="text-[13px] font-semibold">Run on several devices</h2>
        <span className="min-w-0 flex-1 truncate text-[12px] text-muted">a suite picked on more than one device is split between them, so they finish at about the same time</span>
        <Button
          size="sm"
          variant="primary"
          icon={Play}
          disabled={assignments.length === 0 || busy || run.isPending}
          onClick={() => run.mutate({ assignments }, { onError: (e) => toast(qError(e) ?? "Could not start the runs", "danger") })}
        >
          {assignments.length > 1 ? `Run on ${assignments.length} devices` : "Run"}
        </Button>
      </header>
      <ul className="px-3.5 py-2">
        {devices.map((d) => (
          <li key={d.serial} className="flex items-center gap-3 py-1 text-[12px]">
            <span className="w-40 truncate font-mono">{d.serial}</span>
            <select
              aria-label={`Suite on ${d.serial}`}
              value={choices[d.serial] ?? ""}
              onChange={(e) => setChoices({ ...choices, [d.serial]: e.target.value })}
              className="focus-ring h-7 rounded-[7px] bg-surface-2 px-2 text-[12px] text-txt ring-1 ring-line"
            >
              <option value="">Not used</option>
              {suites.map((s) => (
                <option key={s.file} value={s.file}>
                  {suiteName(s.file)}
                </option>
              ))}
            </select>
          </li>
        ))}
      </ul>
    </section>
  );
}
