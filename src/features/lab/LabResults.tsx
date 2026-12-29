import clsx from "clsx";
import { Activity, ChartNoAxesCombined, ChevronRight, Search } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { colors, time } from "./CoverageCanvas";
import { statuses, type CoverageCase } from "./coverage";
import { RunStatus } from "./LabPieces";
import type { OverviewTarget } from "./LabOverview";

const filters = [
  ["all", "Test cases"], ["review", "Needs review"], ["passed", "Passed"], ["untested", "Not run"], ["running", "Running"], ["probes", "Fault probes"],
] as const;
type Result = CoverageCase & { probe?: string };
type Filter = typeof filters[number][0];
export interface ResultFilters {
  filter: Filter;
  query: string;
}

export function matchingResults(cases: Result[], filter: Filter, query: string) {
  const term = query.trim().toLowerCase();
  return cases.filter(({ state, group, name, probe }) => {
    if (term && !(group + " " + name).toLowerCase().includes(term)) return false;
    if (filter === "probes") return !!probe;
    if (probe) return false;
    if (filter === "review") return ["failed", "blocked", "mixed", "stale"].includes(state);
    return filter === "all" || state === filter;
  });
}

export function Verdict({ state, probe }: Pick<Result, "state" | "probe">) {
  if (probe || state === "failed" || state === "blocked" || state === "stale") return <RunStatus status={probe ?? state} />;
  return <span className="inline-flex items-center gap-2 whitespace-nowrap text-[12px]">
    <span className={clsx("size-2 rounded-full", colors[state])} />{statuses[state]}
  </span>;
}

export function LabResults({ cases, open, selection, change }: {
  cases: Result[]; open: (target: OverviewTarget) => void;
  selection?: ResultFilters; change: (filters: ResultFilters) => void;
}) {
  const { filter = "all", query = "" } = selection ?? {};
  const displayed = matchingResults(cases, filter, query);
  const clean = matchingResults(cases, "all", query).length;
  const checks = displayed.flatMap((c) => c.evidence.checks);
  const layers = [...new Set(checks.map((c) => c.layer))];
  const runs = displayed.filter((c) => c.evidence.run).slice(0, 18);
  const max = Math.max(1, ...runs.map((c) => c.evidence.run!.durationMs));
  return <>
    <div className="lab-heading">
      <h2>Test results</h2>
      <Button icon={ChartNoAxesCombined} onClick={() => open({ kind: "coverage" })}>Coverage &amp; performance</Button>
    </div>
    <div className="lab-split">
      <section className="min-w-0">
        <div className="mb-3 flex flex-wrap gap-2">
          {filters.map(([value, label]) => {
            const count = matchingResults(cases, value, query).length;
            if (value !== filter && value !== "all" && (!count || (value === "passed" && count === clean))) return null;
            return <button type="button" key={value} aria-pressed={filter === value} onClick={() => change({ filter: value, query })}
              className="lab-filter focus-ring">{label}<span>{count}</span></button>;
          })}
        </div>
        <div className="lab-sheet">
          <div className="flex items-center gap-2 border-b border-line px-4 py-2">
            <Search size={15} className="shrink-0 text-muted" />
            <Input type="search" placeholder="Find a scenario or group" aria-label="Find a scenario or group"
              value={query} onChange={(e) => change({ filter, query: e.target.value })} className="!bg-transparent" />
          </div>
          {displayed.map(({ id, name, group, target, state, evidence, probe }) =>
            <button type="button" key={id} onClick={() => open(target)} className="lab-result focus-ring">
              <span className="min-w-0"><strong className="block break-words font-medium">{name}</strong>
                <span className="block truncate text-[12px] text-muted">{group}</span></span>
              <Verdict state={state} probe={probe} /><span className="text-right text-muted">{time(evidence.run?.durationMs)}</span>
              <ChevronRight size={15} className="text-muted" />
            </button>)}
          {!displayed.length && <p role="status" className="p-6 text-muted">{cases.length
            ? "No matching scenarios. Try another filter or name." : "Create a scenario to see its status here."}</p>}
        </div>
      </section>
      <aside className="lab-side">
        <section>
          <h3><Activity size={16} />Run duration</h3>
          {runs.length ? <>
            <strong className="text-[26px] font-medium tracking-tight">{time(runs[0].evidence.run!.durationMs)}</strong>
            <p className="break-words text-muted">Latest · {runs[0].name}</p>
            {runs.length > 1 && <div className="my-3 flex h-20 items-end gap-1">
              {[...runs].reverse().map(({ id, name, state, target, evidence, probe }) => {
                const title = [name, probe ?? statuses[state], time(evidence.run!.durationMs)].join(" · ");
                return <button type="button" key={id} aria-label={title} title={title} onClick={() => open(target)}
                  className="focus-ring group flex h-full max-w-8 flex-1 items-end rounded-sm bg-surface-2">
                  <span className={clsx("w-full rounded-sm group-hover:brightness-110", probe === "Fault detected" ? "bg-accent" : probe ? "bg-warn" : colors[state])}
                    style={{ height: Math.max(7, evidence.run!.durationMs / max * 100) + "%" }} />
                </button>;
              })}
            </div>}
            {runs.length > 1 && <span className="text-[11px] text-muted">Latest run per scenario, oldest to newest</span>}
          </> : <p className="text-muted">Run times appear when a scenario finishes.</p>}
        </section>
        {filter === "probes" ? displayed.length > 0 && (
          <section>
            <h3>Fault detection</h3>
            <p>{displayed.filter((item) => item.probe === "Fault detected").length}/{displayed.length} detected</p>
          </section>
        ) : <section>
          <h3>Business checks</h3>
          {layers.length ? layers.map((layer) => {
            const list = checks.filter((c) => c.layer === layer);
            const passed = list.filter((c) => c.status === "passed").length;
            return <div key={layer} className="my-3 flex items-center gap-2 text-[12px]"><span className="w-14">{layer}</span>
              <span className="h-1.5 flex-1 overflow-hidden rounded-full bg-surface-2"><span className="block h-full rounded-full bg-accent" style={{ width: passed / list.length * 100 + "%" }} /></span>
              {passed}/{list.length} passed</div>;
          }) : <p className="text-muted">No check evidence for this selection.</p>}
        </section>}
      </aside>
    </div>
  </>;
}
