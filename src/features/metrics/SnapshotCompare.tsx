import { useEffect, useMemo, useRef, useState } from "react";
import clsx from "clsx";
import { ChevronRight, Save, Trash2 } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Select } from "../../components/ui/Select";
import { toast } from "../../components/ui/toast";
import { formatBytes, formatMs } from "../../lib/format";
import { loadMetricSnapshots, saveMetricSnapshots } from "../../lib/prefs";
import type { Report } from "./report";
import { ROW, Stat, STATS, type StatTone } from "./Stat";
import { buildSnapshot, chooseSides, compareSnapshots, MAX_SNAPSHOTS, type MetricSnapshot } from "./snapshots";
import { syncSnapshots } from "./syncSnapshots";

const DOMAIN_ROWS = 15;

export function SnapshotCompare({ report, device }: { report: Report | null; device: string | null }) {
  const [snapshots, setSnapshots] = useState<MetricSnapshot[]>(() => loadMetricSnapshots());
  const [open, setOpen] = useState(false);
  const [beforeId, setBeforeId] = useState<string | null>(null);
  const [afterId, setAfterId] = useState<string | null>(null);
  const ref = useRef<HTMLElement>(null);
  const full = snapshots.length >= MAX_SNAPSHOTS;
  const current = useMemo(
    () => (open && report ? buildSnapshot(report, { id: "__current", label: "Current session", createdAt: 0 }) : null),
    [open, report],
  );
  const { before, after } = chooseSides(snapshots, current, beforeId, afterId);

  useEffect(() => {
    if (open) ref.current?.scrollIntoView({ block: "start", behavior: "smooth" });
  }, [open]);

  function store(next: MetricSnapshot[]) {
    setSnapshots(next);
    saveMetricSnapshots(next);
    syncSnapshots(next);
  }

  function save() {
    if (!report) return;
    const now = Date.now();
    const label = [device, savedAt(now)].filter(Boolean).join(", ");
    store([...snapshots, buildSnapshot(report, { id: `snap-${now}`, label, createdAt: now })]);
    toast("Snapshot saved. Capture again and compare the two.");
  }

  if (!report && snapshots.length === 0) return null;

  const newest = [...snapshots].reverse();
  const saved = snapshots.length === 1 ? "1 snapshot saved" : `${snapshots.length} snapshots saved`;

  return (
    <section ref={ref} aria-label="Compare sessions" className="flex shrink-0 flex-col gap-3">
      <div className="flex items-center gap-3 text-[12px]">
        {snapshots.length === 0 ? (
          <h2 className="text-[13px] font-semibold text-txt">Compare sessions</h2>
        ) : (
          <h2>
            <button
              type="button"
              aria-expanded={open}
              onClick={() => setOpen(!open)}
              className="focus-ring -ml-1 flex h-7 items-center gap-1 rounded-[var(--radius-md)] pr-1.5 text-[13px] font-semibold text-txt hover:bg-surface-2"
            >
              <ChevronRight size={15} aria-hidden="true" className={clsx("text-muted transition-transform", open && "rotate-90")} />
              Compare sessions
            </button>
          </h2>
        )}
        <span className="min-w-0 flex-1 truncate text-muted">
          {snapshots.length === 0
            ? "Save a snapshot, capture again and see what changed"
            : full
              ? `${saved}. Delete one to save another`
              : saved}
        </span>
        {report && (
          <Button variant="subtle" size="sm" icon={Save} onClick={save} disabled={full}>
            Save snapshot
          </Button>
        )}
      </div>

      {open && snapshots.length > 0 && (
        <>
          <div className="flex flex-wrap items-center gap-2 text-[12px] text-muted">
            <Side label="Before" value={before?.id} options={newest} onChange={setBeforeId} />
            <Side label="After" value={after?.id} options={current ? [current, ...newest] : newest} onChange={setAfterId} />
          </div>
          <Changes before={before} after={after} />
          <ul aria-label="Saved snapshots" className="flex flex-wrap gap-1.5">
            {newest.map((s) => (
              <li
                key={s.id}
                className="flex h-6 items-center gap-1.5 rounded-[var(--radius-sm)] bg-surface-2 pl-2 pr-0.5 font-mono text-[11px] tabular-nums"
              >
                <span className="text-txt">{s.label}</span>
                <span className="text-muted">
                  {s.coverage.total} reqs, {formatBytes(s.totals.wireBytesIn)}
                </span>
                <button
                  type="button"
                  onClick={() => store(snapshots.filter((other) => other.id !== s.id))}
                  aria-label={`Delete snapshot ${s.label}`}
                  title="Delete snapshot"
                  className="focus-ring grid size-5 place-items-center rounded text-muted transition-colors hover:bg-surface hover:text-txt"
                >
                  <Trash2 size={11} />
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}

function Side({ label, value, options, onChange }: {
  label: string;
  value: string | undefined;
  options: MetricSnapshot[];
  onChange: (id: string) => void;
}) {
  return (
    <label className="flex items-center gap-2">
      {label}
      <span className="w-60">
        <Select value={value ?? ""} onChange={(e) => onChange(e.target.value)}>
          {value == null && <option value="">Pick a snapshot</option>}
          {options.map((s) => (
            <option key={s.id} value={s.id}>
              {s.label}
            </option>
          ))}
        </Select>
      </span>
    </label>
  );
}

function Changes({ before, after }: { before: MetricSnapshot | null; after: MetricSnapshot | null }) {
  if (!before || !after) return <Note>Capture again to compare with this snapshot.</Note>;
  if (before.id === after.id) return <Note>Choose two different sessions.</Note>;
  const { totals, domains } = compareSnapshots(before, after);
  const changed = domains.filter((d) => d.deltaWire !== 0 || d.deltaCount !== 0);
  const same = domains.length - changed.length;
  const partial = [before, after].some((s) => s.coverage.captured < s.coverage.total);
  return (
    <>
      <div className={STATS}>
        <Stat label="Downloaded" value={formatBytes(after.totals.wireBytesIn)} {...change(totals.wireBytesIn, formatBytes)} />
        <Stat label="Uploaded" value={formatBytes(after.totals.bytesOut)} {...change(totals.bytesOut, formatBytes)} />
        <Stat label="Requests" value={String(after.totals.count)} {...change(totals.count, String)} subTone="muted" />
        <Stat label="Failed" value={String(after.totals.failed)} {...change(totals.failed, String)} />
        <Stat
          label="P95 latency"
          value={formatMs(after.totals.p95Ms)}
          {...(totals.p95DeltaMs == null ? { sub: "not enough data" } : change(totals.p95DeltaMs, formatMs))}
        />
      </div>
      <AppChanges before={before} after={after} />
      {changed.length > 0 && (
        <table className="w-full text-left text-[12px]">
          <thead className="text-[11px] text-muted">
            <tr>
              <th className="px-2.5 py-1.5 font-normal">Domain</th>
              <th className="px-2 py-1.5 text-right font-normal">Before</th>
              <th className="px-2 py-1.5 text-right font-normal">After</th>
              <th className="px-2 py-1.5 text-right font-normal">Downloaded</th>
              <th className="px-2.5 py-1.5 text-right font-normal">Requests</th>
            </tr>
          </thead>
          <tbody>
            {changed.slice(0, DOMAIN_ROWS).map((row) => {
              const wire = change(row.deltaWire, formatBytes);
              return (
                <tr key={row.host} className={ROW}>
                  <td className="w-full max-w-0 truncate px-2.5 font-mono text-txt" title={row.host}>{row.host}</td>
                  <td className={NUMBER}>{row.a ? formatBytes(row.a.wireBytesIn) : "new"}</td>
                  <td className={NUMBER}>{row.b ? formatBytes(row.b.wireBytesIn) : "gone"}</td>
                  <td className={clsx(NUMBER, wire.subTone === "warn" && "text-warn!", wire.subTone === "ok" && "text-ok!")}>{wire.sub}</td>
                  <td className={NUMBER}>{change(row.deltaCount, String).sub}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      <Note>
        {[
          changed.length > DOMAIN_ROWS && `${changed.length - DOMAIN_ROWS} more domains changed.`,
          same > 0 && (same === 1 ? "1 domain did not change." : `${same} domains did not change.`),
          partial && "Domains and P95 cover only the latest requests of a long session.",
        ].filter(Boolean).join(" ")}
      </Note>
    </>
  );
}

function AppChanges({ before, after }: { before: MetricSnapshot; after: MetricSnapshot }) {
  const [a, b] = [before.app, after.app];
  if (!a || !b || a.package !== b.package) return null;
  const items: [string, number | null, number | null, (n: number) => string][] = [
    ["Memory peak", a.memoryPeak, b.memoryPeak, formatBytes],
    ["CPU average", a.cpuAverage, b.cpuAverage, tenths],
    ["Late frames", a.lateFrames, b.lateFrames, tenths],
    ["Cold start", a.coldStartMs, b.coldStartMs, formatMs],
  ];
  return (
    <div className={clsx(STATS, "grid-cols-4!")}>
      {items.map(([label, was, now, format]) => (
        <Stat
          key={label}
          label={label}
          value={now == null ? "—" : format(now)}
          {...(was == null || now == null ? { sub: "not enough data" } : change(now - was, format))}
        />
      ))}
    </div>
  );
}

const tenths = (n: number) => `${n.toFixed(1)}%`;

const NUMBER = "whitespace-nowrap px-2.5 text-right font-mono tabular-nums text-muted";

function Note({ children }: { children: string }) {
  return children ? <p className="text-[11px] text-muted">{children}</p> : null;
}

function change(delta: number, format: (n: number) => string): { sub: string; subTone: StatTone } {
  if (delta === 0) return { sub: "no change", subTone: "muted" };
  return { sub: `${delta > 0 ? "+" : "−"}${format(Math.abs(delta))}`, subTone: delta > 0 ? "warn" : "ok" };
}

function savedAt(unixMs: number): string {
  return new Date(unixMs).toLocaleString([], { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false });
}
