import { useMemo, useState } from "react";
import clsx from "clsx";
import { Flag, Trash2 } from "lucide-react";
import { Select } from "../../components/ui/Select";
import { formatBytes, formatMs } from "../../lib/format";
import { quantity, signedBytes } from "./insights";
import type { Report } from "./report";
import { comparable, regressions, snapshotChanges, buildSnapshot, chooseSides, compareSnapshots, MAX_SNAPSHOTS, type MetricSnapshot } from "./snapshots";

export function SnapshotCompare({ report, snapshots, onDelete, onBaseline }: {
  report: Report | null;
  snapshots: MetricSnapshot[];
  onDelete: (id: string) => void;
  onBaseline?: (id: string) => void;
}) {
  const [beforeId, setBeforeId] = useState<string>();
  const [afterId, setAfterId] = useState<string>();
  const current = useMemo(() => report ? buildSnapshot(report, { id: "__current", label: "Current session", createdAt: 0 }) : null, [report]);
  const { before, after } = chooseSides(snapshots, current, beforeId, afterId);
  const newest = [...snapshots].reverse();
  if (!snapshots.length) return (
    <div className="grid h-full place-content-center gap-1 text-center">
      <h2 className="text-[14px] font-semibold">Compare sessions</h2>
      <p className="text-muted">{report ? "Save this session and capture the same flow again." : "Capture a session and save it to start."}</p>
    </div>
  );
  return (
    <section className="flex flex-col gap-4" aria-label="Compare sessions">
      <div className="grid grid-cols-[repeat(auto-fit,minmax(min(220px,100%),1fr))] gap-3">
        <Select label="Before" value={before?.id ?? ""} onChange={e => setBeforeId(e.target.value)}>
          {!before && <option value="">Choose a session</option>}
          {newest.map(s => <option key={s.id} value={s.id}>{s.label}</option>)}
        </Select>
        <Select label="After" value={after?.id ?? ""} onChange={e => setAfterId(e.target.value)}>
          {current && <option value={current.id}>{current.label}</option>}
          {newest.map(s => <option key={s.id} value={s.id}>{s.label}</option>)}
        </Select>
      </div>
      {!before || !after ? <p>Capture again to compare with this session.</p> :
        before.id === after.id ? <p>Choose two different sessions.</p> : <Changes before={before} after={after} />}
      <div>
        <h2 className="mb-2 text-[13px] font-semibold">Saved sessions</h2>
        {snapshots.length >= MAX_SNAPSHOTS && <p className="mb-2 text-warn">Delete a session to save another.</p>}
        <ul className="divide-y divide-line">
          {newest.map(s => (
            <li key={s.id} className="flex min-h-9 flex-wrap items-center gap-3">
              <span className="min-w-0 flex-1 truncate" title={s.label}>{s.label}</span>
              <span className="text-muted tabular-nums">{quantity(s.coverage.total)} requests · {formatBytes(s.totals.wireBytesIn)}</span>
              {onBaseline && <button type="button" aria-pressed={!!s.baseline}
                className="focus-ring flex items-center gap-1 rounded px-2 py-1 text-muted hover:text-txt aria-pressed:text-accent"
                onClick={() => { onBaseline(s.id); setBeforeId(s.baseline ? undefined : s.id); setAfterId(undefined); }}>
                <Flag size={13} />{s.baseline ? "Baseline" : "Set baseline"}
              </button>}
              <button type="button" onClick={() => onDelete(s.id)} aria-label={`Delete session ${s.label}`} title="Delete session"
                className="focus-ring rounded p-1.5 text-muted hover:bg-surface-2 hover:text-danger"><Trash2 size={13} /></button>
            </li>
          ))}
        </ul>
      </div>
    </section>
  );
}

const percentage = (n: number) => n.toFixed(1) + "%";

function Changes({ before, after }: { before: MetricSnapshot; after: MetricSnapshot }) {
  const formats = { count: quantity, bytes: formatBytes, ms: formatMs, percent: percentage };
  const rows = snapshotChanges(before, after);
  const flags = regressions(before, after);
  const { domains } = compareSnapshots(before, after);
  const changed = domains.filter(d => d.deltaWire || d.deltaCount);
  const partial = [before, after].some(s => s.coverage.captured < s.coverage.total);
  return (
    <>
      {partial ? <p className="text-warn">Partial capture. Automatic regression checks are unavailable.</p> :
        !comparable(before, after) ? <p className="text-muted">Automatic checks need separate sessions from the same app or matching hosts.</p> :
        !!flags.length && <div className="flex flex-wrap items-center gap-2" role="status">
          <span className="metric-warning">Possible regressions</span>{flags.join(" · ")}
        </div>}
      <div className="overflow-x-auto">
        <table className="w-full whitespace-nowrap text-right tabular-nums">
          <thead className="text-muted">
            <tr>{["Metric", "Before", "After", "Change"].map(name => <th key={name} className="px-2 py-1.5 font-medium first:text-left">{name}</th>)}</tr>
          </thead>
          <tbody>
            {rows.map(({ name, was, now, unit, delta }) => {
              const format = formats[unit];
              const diff = delta == null ? "—" : delta === 0 ? "No change" : (delta > 0 ? "+" : "−") +
                (format === percentage ? Math.abs(delta).toFixed(1) + " pp" : format(Math.abs(delta)));
              return (
                <tr key={name} className="h-9 border-t border-line hover:bg-surface-2">
                  <th className="px-2 text-left font-medium">{name}{flags.includes(name) && <span className="metric-warning ml-2">Review</span>}</th>
                  <td className="px-2 text-muted">{was == null ? "—" : format(was)}</td>
                  <td className="px-2">{now == null ? "—" : format(now)}</td>
                  <td className={clsx("px-2", delta == null || delta === 0 ? "text-muted" : flags.includes(name) && "text-warn")}>{diff}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {changed.length > 0 && <div className="overflow-x-auto">
        <table className="w-full whitespace-nowrap text-right tabular-nums">
          <thead className="text-muted">
            <tr>{["Domain", "Before", "After", "Downloaded", "Requests"].map(name => <th key={name} className="px-2 py-1.5 font-medium first:text-left">{name}</th>)}</tr>
          </thead>
          <tbody>
            {changed.map(d => <tr key={d.host} className="h-9 border-t border-line">
              <th className="max-w-72 truncate px-2 text-left font-mono font-normal" title={d.host}>{d.host}</th>
              <td className="px-2">{d.a ? formatBytes(d.a.wireBytesIn) : "New"}</td>
              <td className="px-2">{d.b ? formatBytes(d.b.wireBytesIn) : "Gone"}</td>
              <td className="px-2">{signedBytes(d.deltaWire)}</td>
              <td className="px-2">{d.deltaCount > 0 && "+"}{d.deltaCount}</td>
            </tr>)}
          </tbody>
        </table>
      </div>}
    </>
  );
}
