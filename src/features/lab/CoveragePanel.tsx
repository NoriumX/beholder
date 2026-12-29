import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import clsx from "clsx";
import { ArrowUpRight, GitBranch, RefreshCw, Search } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { Select } from "../../components/ui/Select";
import { invoke, isTauri } from "../../lib/tauri";
import { labQueryKey } from "../../queries/lab";
import { changeImpact, coverage, requirements, statuses, type Destination, type Sample } from "./coverage";
import { activeRuns, suiteName } from "./summary";
import { CoverageCanvas, colors, cpu, memory, time, Trend } from "./CoverageCanvas";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import type { Lab } from "./types";
import { displayCases, probeCases } from "./androidPlan";
import { useLabInventory } from "./useLabInventory";
import { AndroidPlan } from "./AndroidPlanPanel";

const order = ["failed", "blocked", "mixed", "stale", "untested", "running", "passed"] as const;

interface Props {
  lab: Lab;
  embedded?: boolean;
  impact?: Record<string, string[]>;
  onOpen: (target: Destination) => void;
}

export function useLabHistory(lab: Lab) {
  return useQuery({
    queryKey: [...labQueryKey, "history", lab.dir, activeRuns(lab).length],
    queryFn: () => invoke<Sample[]>("lab_history", { dir: lab.dir }),
    enabled: isTauri, staleTime: 0, retry: false,
  });
}

export function CoveragePanel({ lab, impact, onOpen, embedded }: Props) {
  const [view, setView] = useState<"canvas" | "table" | "plans">("canvas");
  const [filter, setFilter] = useState("");
  const [scope, setScope] = useState("");
  const [search, setSearch] = useState("");
  const [sort, setSort] = useState("attention");
  const [changes, setChanges] = useState("");
  const [showImpact, setShowImpact] = useState(false);
  const query = useQueryClient();
  const history = useLabHistory(lab);
  const inventory = useLabInventory(lab.dir);
  const probes = inventory.data && probeCases(inventory.data);
  const raw = coverage(lab, history.data ?? []);
  const all = displayCases(lab, raw, inventory.data)
    .filter((c) => c.target.kind !== "catalog" || !probes?.has(c.scenario + "#" + c.row));
  const excluded = raw.length-all.length;
  if (inventory.isLoading || inventory.error) return <section className="m-5 space-y-2">
    {inventory.error ? <><p role="alert">Coverage unavailable. {String(inventory.error)}</p><Button onClick={()=>void inventory.refetch()}>Retry</Button></> : <p role="status">Checking the catalog…</p>}
  </section>;
  const { paths, affected, unmapped } = changeImpact(all, showImpact ? changes : "", impact);
  const needle = search.trim().toLowerCase();
  const cases = all.filter((c) => (!scope || (scope === "catalog" ? c.target.kind === "catalog" : c.suites.includes(scope)))
    && (!paths.length || affected.has(c.id)) && (c.group + " " + c.name).toLowerCase().includes(needle));
  const count = (state: keyof typeof statuses) => cases.filter((c) => c.state === state).length;
  const passed = count("passed");
  const features = requirements(all);
  const rows = cases.filter((c) => !filter || c.state === filter).sort((a, b) => {
    if (sort === "duration") return (b.timing?.latest ?? -1) - (a.timing?.latest ?? -1);
    if (sort === "change") return (b.timing?.change ?? -101) - (a.timing?.change ?? -101);
    if (sort === "cpu" || sort === "memory") {
      const metric = sort === "cpu" ? "cpuPercent" : "peakRssBytes";
      return (b.evidence.run?.resources?.[metric] ?? -1) - (a.evidence.run?.resources?.[metric] ?? -1);
    }
    return order.indexOf(a.state) - order.indexOf(b.state) || a.group.localeCompare(b.group);
  });
  return <section className="anim-view-enter @container/coverage flex min-w-0 flex-1 flex-col overflow-auto px-4 py-3 text-[12px] tabular-nums">
    <header className="mb-2 flex flex-wrap items-center gap-2">
      {!embedded && <h2 className="text-[16px] font-semibold">Coverage</h2>}
      {view !== "plans" && <div className="mr-auto flex flex-wrap items-baseline gap-x-2">
        <strong className="text-[15px] font-semibold">{passed} / {cases.length}</strong>
        <span className="text-muted">{cases.length ? Math.round(100 * passed / cases.length) + "% passing" : "No cases"}</span>
        {excluded > 0 && <span className="text-muted">{excluded} fault probe{excluded === 1 ? "" : "s"} excluded</span>}
      </div>}
      <Button icon={GitBranch} aria-pressed={showImpact} variant={showImpact ? "subtle" : "ghost"}
        onClick={() => { setShowImpact(!showImpact); setFilter(""); }}>Change impact</Button>
      <SegmentedControl ariaLabel="Coverage view" value={view} onChange={setView}
        options={[{ value: "canvas", label: "Canvas" }, { value: "table", label: "Table" }, ...(!embedded ? [{ value: "plans" as const, label: "Android plans" }] : [])]} />
      {!embedded && <Button icon={RefreshCw} disabled={history.isFetching} onClick={() => void query.invalidateQueries({ queryKey: labQueryKey })}>Refresh</Button>}
    </header>
    {view !== "plans" && features.length > 0 && <details className="mb-2 text-muted">
      <summary className="cursor-pointer">Features ({features.filter((f) => f.passed === f.total).length}/{features.length})</summary>
      {features.map((item, index) => <div key={index} className="mt-2 flex justify-between gap-2">
        <span>{item.name}</span><span>{item.passed} of {item.total} passed</span>
      </div>)}
    </details>}
    {showImpact && <div className="mb-2 grid grid-cols-2 gap-3 @max-[570px]/coverage:grid-cols-1 rounded-xl border border-line bg-surface p-2.5">
      <textarea aria-label="Changed files" rows={3} maxLength={32768} spellCheck={false}
        className="focus-ring resize-y rounded-md bg-surface-2 p-2 font-mono text-[11px]"
        placeholder="Paste relative paths, one per line" value={changes}
        onChange={(e) => { setChanges(e.target.value); setFilter(""); }} />
      <div className="min-w-0 space-y-1">
        {paths.length ? <>
          <strong>{paths.length - unmapped.length} / {paths.length} files mapped · {affected.size} affected cases</strong>
          <p className="text-muted">Last results only. Rerun affected cases to verify the change.</p>
          {unmapped.length > 0 && <details className="text-warn">
            <summary className="cursor-pointer">{unmapped.length} unmapped</summary>
            <div className="max-h-24 overflow-y-auto break-all">{unmapped.map((p) => <div key={p}>{p}</div>)}</div>
          </details>}
        </> : <>
          <strong>Find affected scenarios</strong>
          <p className="text-muted">Paste paths from git diff --name-only or enter Lab files. Map source paths in [lab.impact] in config.toml.</p>
        </>}
      </div>
    </div>}
    {view === "plans" ? <AndroidPlan history={history.data ?? []} key={lab.dir} lab={lab} cases={raw} affected={affected} onOpen={onOpen} /> : <>
    <div className="mb-3 grid grid-cols-[minmax(140px,1fr)_minmax(128px,200px)_minmax(112px,160px)] gap-2 @max-[571px]/coverage:grid-cols-2 @max-[571px]/coverage:[&>*:first-child]:col-span-2">
      <Input aria-label="Search coverage" trailingIcon={Search} value={search} placeholder="Find a case, suite or feature"
        onChange={(e) => { setSearch(e.target.value); setFilter(""); }} />
      <Select aria-label="Coverage scope" value={scope} onChange={(e) => { setScope(e.target.value); setFilter(""); }}>
        <option value="">All cases</option>
        <option value="catalog">Action catalog</option>
        {lab.suites?.map((s) => <option key={s.file} value={s.file}>{suiteName(s.file)}</option>)}
      </Select>
      <Select aria-label="Sort cases" value={sort} onChange={(e) => setSort(e.target.value)}>
        <option value="attention">Failures first</option>
        <option value="duration">Slowest first</option>
        <option value="change">Largest increase</option>
        <option value="cpu">Highest CPU</option>
        <option value="memory">Highest peak RSS</option>
      </Select>
    </div>
    {lab.problems.length > 0 && <p className="mb-3 text-warn">Some files could not be read. Totals include loaded definitions only.</p>}
    {history.isError && <p className="mb-3 text-warn">Timing history unavailable. Showing the latest case results.</p>}
    {(filter || cases.some((c) => c.state !== "passed")) && <div className="mb-2 flex flex-wrap gap-y-1">
        {(["", ...order] as const).filter((s) => !s || s === filter || count(s) > 0).map((s) => <button type="button" key={s} aria-pressed={filter === s} onClick={() => setFilter(s)}
          className={clsx("focus-ring flex items-center gap-1.5 rounded-md px-2 py-1 hover:bg-surface-2", filter === s ? "bg-surface-2 text-txt" : "text-muted")}>
          {s && <span className={clsx("size-1.5 rounded-full", colors[s])} />}{s ? statuses[s] : "All"} <strong>{s ? count(s) : cases.length}</strong>
        </button>)}
    </div>}
    {view === "canvas" && rows.length > 0 ? (
      <CoverageCanvas key={JSON.stringify([scope, filter, search, sort])} rows={rows} scope={scope} paths={affected} onOpen={onOpen} />
    ) : <>
      <div className="shrink-0 overflow-x-auto rounded-xl bg-surface ring-1 ring-line">
        <table className="w-full min-w-[680px] text-left">
          <thead className="bg-surface-2/50 text-[11px] text-muted"><tr>
            {["Case", "Result", "Recent", "Latest", "Median", "P95", "vs prior", "App CPU", "Peak RSS"].map((name) =>
              <th key={name} className="whitespace-nowrap px-3 py-2 font-medium">{name}</th>)}
          </tr></thead>
          <tbody className="divide-y divide-line">{rows.map((item) => {
            const { timing, state } = item;
            const change = timing?.change;
            return <tr key={item.id} className="hover:bg-surface-2/40">
              <td className="min-w-48 max-w-[300px] px-3 py-3">
                <button type="button" onClick={() => onOpen(item.target)} className="focus-ring block max-w-full text-left hover:text-accent">
                  <span className="flex items-center gap-1 font-medium"><span className="min-w-0 break-words">{item.name}</span><ArrowUpRight size={12} className="shrink-0 text-muted" /></span>
                  <span className="block break-words text-[11px] text-muted">{item.group}</span>
                </button>
              </td>
              <td className="whitespace-nowrap px-3"><span className={clsx("mr-1.5 inline-block size-1.5 rounded-full", colors[state])} />{statuses[state]}</td>
              <td className="px-3"><Trend item={item} /></td>
              <td className="whitespace-nowrap px-3">{time(timing?.latest)}{timing && !timing.scenario && <div className="text-[10px] text-muted">Job time</div>}{timing?.partial && <div className="text-[10px] text-muted">Partial match</div>}</td>
              <td className="whitespace-nowrap px-3">{time(timing?.p50)}</td>
              <td className="whitespace-nowrap px-3">{time(timing?.p95)}</td>
              <td className={clsx("px-3 font-medium", change == null || !change ? "text-muted" : change > 0 ? "text-warn" : "text-ok")}>
                {change == null ? "—" : (change > 0 ? "+" : "") + change + "%"}
              </td>
              <td className="whitespace-nowrap px-3">{cpu(item.evidence.run?.resources?.cpuPercent)}</td>
              <td className="whitespace-nowrap px-3">{memory(item.evidence.run?.resources?.peakRssBytes)}</td>
            </tr>;
          })}</tbody>
        </table>
        {!rows.length && <p className="px-4 py-8 text-center text-muted">{all.length ? "No cases match these filters." : "Add a test or catalog scenario to start tracking coverage."}</p>}
      </div>
      <details className="mt-3 max-w-3xl text-[12px] leading-relaxed text-muted"><summary className="focus-ring cursor-pointer">How timing is measured</summary>Scenario times exclude setup. Older records show job time including setup. Median and P95 use passes among the last 20 matching runs. Change compares the latest pass with the prior median. Partial matches lack verified services, a fixture or an active bundle.</details>
    </>}
    </>}
  </section>;
}
