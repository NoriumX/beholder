import { useState } from "react";
import clsx from "clsx";
import { ArrowUpRight, ChevronLeft, ChevronRight, Layers, Timer } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { CanvasBoard, type BoardItem, type BoardLink } from "../canvas/CanvasBoard";
import { BusinessChecks } from "./BusinessCanvas";
import { statuses, type CoverageCase, type Destination } from "./coverage";
import { seconds, suiteName } from "./summary";

export const colors = {
  passed: "bg-ok", failed: "bg-danger", mixed: "bg-warn", blocked: "bg-warn",
  stale: "bg-warn", running: "bg-accent", untested: "bg-muted/40",
};
export const time = (ms?: number | null) => ms == null ? "—" : ms < 1000 ? Math.round(ms) + " ms" : seconds(ms);
export const cpu = (value?: number | null) => value == null ? "—" : value.toFixed(1) + "%";
export const memory = (bytes?: number | null) => bytes == null ? "—" : (bytes / 1048576).toFixed(1) + " MiB";

export function Trend({ item }: { item: CoverageCase }) {
  const samples = item.timing?.recent;
  if (!samples?.length) return <span className="text-muted">—</span>;
  const max = Math.max(1, ...samples.map((s) => s.ms));
  return <div className="flex h-6 items-end gap-0.5" aria-label={samples.map((s) => (s.ok ? "Pass " : "Fail ") + time(s.ms)).join(", ")}>
    {samples.map((s, i) => <span key={i} className={clsx("w-1.5 rounded-sm", s.ok ? "bg-accent" : "bg-danger")}
      style={{ height: Math.max(12, 100 * s.ms / max) + "%" }} title={(s.ok ? "Passed · " : "Failed · ") + time(s.ms)} />)}
  </div>;
}

function Status({ item }: { item: CoverageCase }) {
  return <span className="inline-flex items-center gap-1.5">
    <span className={clsx("size-2 rounded-full", colors[item.state])} />{statuses[item.state]}
  </span>;
}

function Details({ item, paths, onOpen }: { item: CoverageCase; paths?: string[]; onOpen: (target: Destination) => void }) {
  const { timing, evidence: { run, passed, total, checks, requests } } = item;
  const start = run?.runContext?.appStart;
  const resources = run?.resources;
  const baseline = run?.baseline;
  const labels = [...new Set(checks.map((c) => c.layer))];
  const change = timing?.change;
  const lastPass = timing?.lastPass ?? (run && item.state === "passed" ? run.startedAt : null);
  return <aside aria-label="Scenario details" className="w-[29%] min-w-[248px] max-w-[340px] overflow-y-auto border-l border-line bg-surface @max-[806px]/coverage:grid @max-[806px]/coverage:w-full @max-[806px]/coverage:max-w-none @max-[806px]/coverage:grid-cols-2 @max-[806px]/coverage:overflow-visible @max-[806px]/coverage:border-t @max-[806px]/coverage:border-l-0">
    <header className="col-span-2 space-y-1.5 border-b border-line px-4 py-3">
      <div className="flex flex-wrap items-center justify-between gap-1 text-muted">
        <Status item={item} />
        {run && <span>{run.attempt || timing?.cleanInstall ? "Clean install" : start === "warm" ? "Warm app" : start === "cold" ? "Cold app" : "Start unknown"}</span>}
      </div>
      <h3 className="break-words text-[16px] font-semibold">{item.name}</h3>
      <p className="break-words text-muted">{item.group}</p>
      {paths && <details className="break-all text-muted">
        <summary className="cursor-pointer text-accent">{paths.length} changed {paths.length === 1 ? "file" : "files"}</summary>
        {paths.map((p) => <div key={p}>{p}</div>)}
      </details>}
      <Button size="sm" icon={ArrowUpRight} onClick={() => onOpen(item.target)}>Open scenario</Button>
    </header>
    <div className="space-y-2 border-b border-line px-4 py-3">
      <h4 className="flex items-center gap-1.5 font-medium"><Layers size={14} className="text-accent" />Coverage</h4>
      {run && total > 0 && <div>
        <p className="mb-1.5">{passed} / {total} {checks.length ? "checks" : "steps"} passed</p>
        <div className="h-1.5 overflow-hidden rounded-full bg-surface-2">
          <div className="h-full rounded-full bg-ok" style={{ width: Math.min(100, 100 * passed / total) + "%" }} />
        </div>
      </div>}
      {item.state === "mixed" && <p className="text-warn">Latest run passed. An earlier run failed on the same profile.</p>}
      {baseline?.verifiedAfter === false && <p className="text-danger">Service or fixture verification failed. Excluded from comparisons.</p>}
      {run?.businessIncomplete && <p className="text-warn">Missing business evidence</p>}
      {labels.map((layer) => {
        const group = checks.filter((c) => c.layer === layer);
        return <div key={layer} className="flex justify-between">
          {layer}<span className={group.some((c) => c.status !== "passed") ? "text-warn" : "text-muted"}>
            {group.filter((c) => c.status === "passed").length} / {group.length}
          </span>
        </div>;
      })}
      {run && <div className="flex justify-between gap-2">Requests<span className="text-muted">{requests ?? "Unavailable"}</span></div>}
      <p className="text-muted">{lastPass ? "Last pass · " + new Date(lastPass).toLocaleString()
        : item.state === "stale" ? "Run the current revision to refresh coverage." : "No verified pass for this profile."}</p>
      {run && <BusinessChecks name={item.name} run={run} />}
    </div>
    <div className="space-y-2 px-4 py-3">
      <h4 className="flex items-center gap-1.5 font-medium"><Timer size={15} className="text-accent" />Performance</h4>
      {run && <div className="flex justify-between gap-1">
        <div><span className="text-muted">Scenario</span><p className="text-[20px] font-semibold">{time(run.durationMs)}</p></div>
        <div className="text-right"><span className="text-muted">With setup</span><p className="text-[20px]">{time(timing?.jobMs)}</p></div>
      </div>}
      {run && <div className="grid grid-cols-2 gap-1 rounded-lg bg-surface-2 px-2 py-1.5">
        <div title="Mean process CPU across observed intervals. One core is 100%.">
          <p className="text-muted">App CPU</p>
          <strong className="text-sm">{cpu(resources?.cpuPercent)}</strong>
          {timing?.priorCpu != null && <p className="text-[11px] text-muted">Prior {cpu(timing.priorCpu)}</p>}
        </div>
        <div className="text-right" title="Highest sampled resident memory of the Android app process">
          <p className="text-muted">Peak RSS</p>
          <strong className="text-sm">{memory(resources?.peakRssBytes)}</strong>
          {timing?.priorRss != null && <p className="text-[11px] text-muted">Prior {memory(timing.priorRss)}</p>}
        </div>
        <span className="col-span-2 text-[11px] text-muted">{resources
          ? resources.samples + " samples · " + time(resources.observedMs) + " observed" : "App samples unavailable"}</span>
      </div>}
      {timing ? <>
        <div className="flex items-end justify-between gap-2">
          <Trend item={item} />
          <span className="text-muted">{timing.count} {timing.count === 1 ? "pass" : "passes"} · {timing.scenario ? "Scenario" : "Job"}</span>
        </div>
        <dl className="grid grid-cols-3 gap-1">
          <div><dt className="text-muted">Median</dt><dd>{time(timing.p50)}</dd></div>
          <div><dt className="text-muted">P95</dt><dd>{time(timing.p95)}</dd></div>
          <div><dt className="text-muted">vs prior</dt><dd className={clsx(change && (change > 0 ? "text-warn" : "text-ok"))}>
            {change == null ? "—" : (change > 0 ? "+" : "") + change + "%"}
          </dd></div>
        </dl>
        {timing.verified && baseline?.verifiedAfter && <details className="break-words text-muted">
          <summary className="cursor-pointer text-ok">Services and fixture verified</summary>
          <p>{baseline.environment} · {baseline.fixture}</p>
          {Object.entries(baseline.serviceRevisions ?? {}).map(([name, revision]) =>
            <p key={name}>{name} · {revision}</p>)}
        </details>}
        {timing.partial && <p className="text-muted">Partial match · {timing.verified
          ? "Active bundle unavailable." : "Services or fixture unverified."}</p>}
      </> : baseline?.verifiedAfter !== false && <p className="text-muted">No matching timing history.</p>}
    </div>
  </aside>;
}

const pageSize = 4;

export function CoverageCanvas({ rows, scope, paths, onOpen }: {
  rows: CoverageCase[]; scope: string; paths?: Map<string, string[]>; onOpen: (target: Destination) => void;
}) {
  const [page, setPage] = useState(0);
  const [focus, setFocus] = useState("");
  const current = Math.min(page, Math.ceil(rows.length / pageSize) - 1);
  const visible = rows.slice(current * pageSize, (current + 1) * pageSize);
  const selected = visible.find((item) => item.id === focus) ?? visible[0];
  if (!selected) return null;
  const groups = new Map<string, CoverageCase[]>();
  const links: BoardLink[] = [];
  const items: BoardItem[] = visible.map((item, i) => {
    const { evidence: { total, passed, run } } = item;
    const parents = item.suites.length ? (scope ? [scope] : item.suites) : [item.group];
    for (const group of parents) {
      if (!groups.has(group)) groups.set(group, []);
      groups.get(group)!.push(item);
      links.push({ from: "group:" + group, to: item.id });
    }
    return {
      id: item.id, x: 260, y: (i - (visible.length - 1) / 2) * 80 - 34, width: 310, height: 68,
      content: <button type="button" aria-label={"Inspect " + item.name + " · " + item.group} aria-pressed={selected === item}
        onClick={() => setFocus(item.id)}
        className={clsx("focus-ring flex h-full w-full cursor-[inherit] flex-col justify-center gap-1 rounded-lg border bg-surface px-3 py-1 text-left",
          selected === item ? "border-accent ring-4 ring-accent/10" : "border-line hover:border-muted")}>
        <strong className="line-clamp-2 w-full break-words text-[14px] font-medium leading-[17px]" title={item.name}>{item.name}</strong>
        <span className="flex w-full items-center justify-between text-[13px] leading-5">
          <Status item={item} />
          {run && total > 0 && <span className="text-muted">{passed}/{total}</span>}
          {run && <span className="inline-flex items-center gap-1"><Timer size={13} />{time(run.durationMs)}</span>}
        </span>
      </button>,
    };
  });
  [...groups].forEach(([id, cases], index) => {
    const count = cases.filter((item) => item.state === "passed").length;
    items.push({ id: "group:" + id, x: 0, y: (index - (groups.size - 1) / 2) * Math.max(80, visible.length * 80 / groups.size) - 34,
      width: 208, height: 68, content: <div className="flex h-full flex-col justify-center rounded-lg border border-line bg-surface px-3">
        <strong className="line-clamp-2 break-words text-[14px] font-medium leading-[17px]" title={suiteName(id)}>{suiteName(id)}</strong>
        <span className="text-[12px] text-muted">
          {cases[0].suites.length ? "Suite" : cases[0].target.kind === "catalog" ? "Feature" : "Tests"}
          {cases.length > 1 && " · " + count + "/" + cases.length + " passed"}
        </span>
    </div> });
  });
  return <div className="flex min-h-[414px] flex-1 overflow-hidden rounded-xl border border-line @max-[806px]/coverage:min-h-0 @max-[806px]/coverage:flex-none @max-[806px]/coverage:flex-col @max-[806px]/coverage:overflow-visible">
    <div className="relative flex min-w-0 flex-1 @max-[806px]/coverage:min-h-[360px]">
      <CanvasBoard key={current} items={items} links={links} selected={selected.id} />
      {rows.length > pageSize && <div className="absolute right-2 top-1 flex items-center gap-2 rounded-lg bg-surface p-0.5 ring-1 ring-line">
        <Button size="icon" icon={ChevronLeft} disabled={!current} aria-label="Previous cases" onClick={() => setPage(current - 1)} />
        {current + 1} / {Math.ceil(rows.length / pageSize)}
        <Button size="icon" icon={ChevronRight} disabled={(current + 1) * pageSize >= rows.length} aria-label="Next cases" onClick={() => setPage(current + 1)} />
      </div>}
    </div>
    <Details key={selected.id} item={selected} paths={paths?.get(selected.id)} onOpen={onOpen} />
  </div>;
}
