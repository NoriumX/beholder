import { createContext, memo, useCallback, useContext, useMemo, useState, type PointerEvent, type ReactNode, type RefCallback } from "react";
import clsx from "clsx";
import { Select } from "../../components/ui/Select";
import { formatBytes, formatMs } from "../../lib/format";
import { clock, pickedVisit, SLOTS, type Choice, type Latency, type Report } from "./report";

const MS_MIN = 10;
const MS_MAX = 10_000;
const HEAT_HEIGHT = 108;
const LABEL_CHAR = 8;

const Timeline = createContext<{ report: Report | null; at: number | null; setAt: (at: number | null) => void }>({
  report: null, at: null, setAt: () => {},
});

function TimelineProvider({ report, children }: { report: Report; children: ReactNode }) {
  const [at, setAt] = useState<number | null>(null);
  const value = useMemo(() => ({ report, at, setAt }), [report, at]);
  return <Timeline.Provider value={value}>{children}</Timeline.Provider>;
}

function useCursor() {
  const { report, at, setAt } = useContext(Timeline);
  const onPointerMove = (e: PointerEvent<HTMLElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    setAt(Math.min(SLOTS - 1, Math.max(0, Math.floor(((e.clientX - box.left) / box.width) * SLOTS))));
  };
  return { report, at, track: { onPointerMove, onPointerLeave: () => setAt(null) } };
}

function useSize(): [RefCallback<HTMLDivElement>, number, number] {
  const [width, setWidth] = useState(0);
  const [height, setHeight] = useState(0);
  const ref = useCallback((node: HTMLDivElement | null) => {
    if (!node) return;
    const observer = new ResizeObserver(([entry]) => {
      setWidth(Math.floor(entry.contentRect.width));
      setHeight(Math.floor(entry.contentRect.height));
    });
    observer.observe(node);
    return () => observer.disconnect();
  }, []);
  return [ref, width, height];
}

export function logRatio(value: number): number {
  return Math.log(Math.min(MS_MAX, Math.max(MS_MIN, value)) / MS_MIN) / Math.log(MS_MAX / MS_MIN);
}

export function outside(ranges: [number, number][], length: number): [number, number][] {
  if (ranges.length === 0) return [];
  const gaps: [number, number][] = [];
  let last = 0;
  for (const [from, to] of ranges) {
    if (from > last) gaps.push([last, Math.min(from, length)]);
    last = Math.max(last, to);
  }
  if (last < length) gaps.push([last, length]);
  return gaps;
}

export function segments(values: (number | null)[]): { from: number; values: number[] }[] {
  const out: { from: number; values: number[] }[] = [];
  values.forEach((value, i) => {
    if (value == null) return;
    const last = out[out.length - 1];
    if (last && last.from + last.values.length === i) last.values.push(value);
    else out.push({ from: i, values: [value] });
  });
  return out;
}

function Shade({ width, height }: { width: number; height: number }) {
  const { report } = useCursor();
  if (!report) return null;
  const scale = width / Math.max(1, report.length_ms);
  return (
    <g fill="var(--surface)" fillOpacity={0.72}>
      {outside(report.ranges, report.length_ms).map(([from, to]) => (
        <rect key={from} x={from * scale} width={Math.max(0, (to - from) * scale)} height={height} />
      ))}
    </g>
  );
}

interface Line {
  values: (number | null)[];
  kind: "area" | "line" | "bars";
  className?: string;
}

function TimeChart({ lines, minHeight = 84, label }: { lines: Line[]; minHeight?: number; label: string }) {
  const [ref, width, room] = useSize();
  const height = Math.max(minHeight, room);
  const { report, at, track } = useCursor();
  const top = Math.max(1, ...lines.flatMap((line) => line.values.map((v) => v ?? 0))) * 1.06;
  const step = width / SLOTS;
  const x = (i: number) => (i + 0.5) * step;
  const y = (v: number) => height - (v / top) * height;
  const scale = report ? width / Math.max(1, report.length_ms) : 0;
  return (
    <div ref={ref} {...track} className="relative flex-1" style={{ minHeight }}>
      <svg width={width} height={height} role="img" aria-label={label} className="absolute inset-0">
        {[0.5, 1].map(t => <line key={t} x1={0} x2={width} y1={y(top*t/1.06)} y2={y(top*t/1.06)}
          className="stroke-line" strokeDasharray="4 4" />)}
        {report?.visits.slice(1).map((v) => (
          <line key={v.from} x1={v.from * scale} x2={v.from * scale} y1={0} y2={height} className="stroke-line" strokeDasharray="3 3" />
        ))}
        <line x1={0} x2={width} y1={height - 0.5} y2={height - 0.5} className="stroke-line" />
        {lines.map((line, n) => (line.kind === "bars" ? (
          <g key={n} className={line.className ?? "fill-accent"}>
            {line.values.map((v, i) => v != null && v > 0 && (
              <rect key={i} x={i * step + 0.5} width={Math.max(1, step - 1.5)} y={Math.min(height - 1.5, y(v))} height={Math.max(1.5, height - y(v))} rx={1.5} />
            ))}
          </g>
        ) : (
          <g key={n}>
            {segments(line.values).map(({ from, values }) => {
              if (values.length === 1) return <circle key={from} cx={x(from)} cy={y(values[0])} r={2.5} className="fill-accent" />;
              const points = values.map((v, i) => `${x(from + i)} ${y(v)}`);
              return (
                <g key={from}>
                  {line.kind === "area" && (
                    <path d={`M${x(from)} ${height}L${points.join("L")}L${x(from + values.length - 1)} ${height}Z`} className="fill-accent/15" />
                  )}
                  <path d={`M${points.join("L")}`} fill="none" strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" className={line.className ?? "stroke-accent"} />
                </g>
              );
            })}
          </g>
        )))}
        {report?.network.failures.map(f => (
          <g key={f.id} role="img" aria-label={(f.status || "No response") + " at " + clock(f.at)}
            transform={`translate(${Math.max(5, Math.min(width-5, f.at*scale))},0)`} className={f.retry_id != null ? "text-warn" : "text-danger"}>
            <title>{[f.status || "No response", f.method, f.path, clock(f.at), f.retry_status && "Recovered · " + f.retry_status].filter(Boolean).join(" ")}</title>
            <line y1="6" y2={height} stroke="currentColor" strokeDasharray="3 3" />
            <circle cy="6" r="4" fill="currentColor" />
          </g>
        ))}
        <Shade width={width} height={height} />
        {at != null && <line x1={x(at)} x2={x(at)} y1={0} y2={height} className="stroke-txt" strokeOpacity={0.6} />}
      </svg>
    </div>
  );
}

function heatColor(share: number): string {
  const level = share ** 0.45;
  return level < 0.6
    ? `color-mix(in oklab, var(--accent) ${Math.round(28 + (level / 0.6) * 72)}%, var(--surface))`
    : `color-mix(in oklab, var(--txt) ${Math.round(((level - 0.6) / 0.4) * 80)}%, var(--accent))`;
}

const Cells = memo(function Cells({ heat, width }: { heat: number[][]; width: number }) {
  const cell = width / SLOTS;
  const band = HEAT_HEIGHT / (heat[0]?.length || 1);
  const max = Math.max(1, ...heat.flat());
  return heat.map((column, i) => column.map((n, j) => n > 0 && (
    <rect key={`${i}-${j}`} x={i * cell + 0.5} y={HEAT_HEIGHT - (j + 1) * band + 0.5} width={Math.max(1, cell - 1)} height={band - 1} rx={1.5} fill={heatColor(n / max)} />
  )));
});

function Heatmap() {
  const [ref, width] = useSize();
  const { report, at, track } = useCursor();
  if (!report) return null;
  return (
    <div className="flex gap-2">
      <div aria-hidden="true" className="relative w-10 shrink-0 font-mono text-[10px] text-muted">
        {[100, 1_000, 10_000].map((tick) => (
          <span key={tick} className={clsx("absolute right-0", tick < MS_MAX && "translate-y-1/2")} style={{ bottom: `${logRatio(tick) * 100 - (tick < MS_MAX ? 0 : 7)}%` }}>
            {tick < 1_000 ? `${tick} ms` : `${tick / 1_000} s`}
          </span>
        ))}
      </div>
      <div ref={ref} className="min-w-0 flex-1" {...track}>
        <svg width={width} height={HEAT_HEIGHT} role="img" aria-label="Requests by when they started and how long they took" className="block">
          {[30, 100, 300, 1_000, 3_000].map((tick) => (
            <line key={tick} x1={0} x2={width} y1={HEAT_HEIGHT * (1 - logRatio(tick))} y2={HEAT_HEIGHT * (1 - logRatio(tick))} className="stroke-line" strokeOpacity={0.7} />
          ))}
          <Cells heat={report.series.heat} width={width} />
          <Shade width={width} height={HEAT_HEIGHT} />
          {at != null && <line x1={((at + 0.5) / SLOTS) * width} x2={((at + 0.5) / SLOTS) * width} y1={0} y2={HEAT_HEIGHT} className="stroke-txt" strokeOpacity={0.6} />}
        </svg>
      </div>
    </div>
  );
}

export function LatencyRange({ latency, max }: { latency: Latency; max: number }) {
  const at = (value: number) => `${value / max * 100}%`;
  const label = `p50 ${formatMs(latency.p50)}, p95 ${formatMs(latency.p95)}, p99 ${formatMs(latency.p99)}`;
  return (
    <span role="img" aria-label={label} title={label} className="relative block h-4">
      <span className="absolute inset-x-0 top-1/2 h-px bg-line" />
      <span className="absolute top-1/2 h-[3px] -translate-y-1/2 rounded-full bg-accent/45" style={{ left: at(latency.p50), right: `calc(100% - ${at(latency.p99)})` }} />
      <span className="absolute top-1/2 h-3 w-[3px] -translate-x-1/2 -translate-y-1/2 rounded-full bg-txt" style={{ left: at(latency.p50) }} />
      <span className="absolute top-1/2 size-2 -translate-x-1/2 -translate-y-1/2 rounded-full bg-accent ring-2 ring-surface" style={{ left: at(latency.p95) }} />
    </span>
  );
}

function Ribbon({ pick, onPick }: { pick: Choice | null; onPick: (pick: Choice | null) => void }) {
  const { report, at, track } = useCursor();
  const [ref, width] = useSize();
  if (!report || report.visits.length === 0) return null;
  const { visits } = report;
  const length = Math.max(1, report.length_ms);
  const chosen = pickedVisit(visits, pick);
  return (
    <div ref={ref} className="relative h-6" role="group" aria-label="Screens in this session" aria-description="Pick a screen to read only that visit." {...track}>
      {visits.map((v) => {
        const picked = chosen ? chosen === v : pick?.screen === v.screen;
        const space = ((v.to - v.from) / length) * width;
        return (
          <button
            key={v.from}
            type="button"
            aria-label={`${v.screen}, ${clock(v.from)} to ${clock(v.to)}`}
            aria-pressed={picked}
            title={`${v.screen}, ${clock(v.from)} to ${clock(v.to)}`}
            onClick={() => onPick(chosen === v ? null : { screen: v.screen, from: v.from })}
            className={clsx(
              "focus-ring absolute inset-y-0 truncate rounded-[4px] text-[12px]",
              space > 64 ? "px-1.5 text-left" : "text-center",
              picked ? "bg-accent text-accent-fg" : pick ? "bg-surface-2/50 text-muted hover:bg-surface-2" : "bg-surface-2 text-muted hover:bg-line hover:text-txt",
            )}
            style={{ left: `${(v.from / length) * 100}%`, width: `max(2px, calc(${((v.to - v.from) / length) * 100}% - 2px))` }}
          >
            {space > Math.min(64, v.screen.length * LABEL_CHAR + 6) && v.screen}
          </button>
        );
      })}
      {at != null && <span className="pointer-events-none absolute -bottom-1 top-0 w-px bg-txt" style={{ left: `${((at + 0.5) / SLOTS) * 100}%` }} />}
    </div>
  );
}

type Signal = "p95" | "p50" | "memory" | "cpu" | "late_frames" | "wire_bytes" | "in_flight" | "heat";
const SIGNALS: Record<Signal, string> = {
  p95: "Response time", p50: "Median response", wire_bytes: "Downloaded", in_flight: "In flight", heat: "Requests over time",
  memory: "Memory", cpu: "CPU", late_frames: "Late frames",
};

export function SessionTimeline({ report, ...props }: {
  report: Report;
  performance: boolean;
  mapButton?: ReactNode;
  pick: Choice | null;
  onPick: (pick: Choice | null) => void;
}) {
  return <TimelineProvider report={report}><Plot {...props} /></TimelineProvider>;
}

function Plot({ performance, pick, onPick, mapButton }: {
  performance: boolean;
  mapButton?: ReactNode;
  pick: Choice | null;
  onPick: (pick: Choice | null) => void;
}) {
  const { report, at } = useCursor();
  const [chosen, setChosen] = useState<Signal>();
  if (!report) return null;
  const { series } = report;
  const signals = (Object.keys(SIGNALS) as Signal[]).filter(key =>
    key === "heat" || key === "wire_bytes" || key === "in_flight"
      ? report.kept > 0
      : series[key].some(v => v != null));
  const preferred = performance && signals.includes("memory") ? "memory" : signals[0];
  const signal = chosen && signals.includes(chosen) ? chosen : preferred;
  const visit = pickedVisit(report.visits, pick);
  const selection = visit ? `${visit.screen} · ${clock(visit.from)}–${clock(visit.to)}` : pick?.screen;
  const format = (n: number | null) => {
    if (n == null) return "—";
    if (signal === "memory" || signal === "wire_bytes") return formatBytes(n);
    if (signal === "p95" || signal === "p50") return formatMs(n);
    if (signal === "in_flight") return String(n);
    return n + "%";
  };
  if (!signal) return null;
  const values = signal === "heat" ? [] : series[signal];
  const peak = Math.max(0, ...values.map(v => v ?? 0));
  const bars = signal === "late_frames" || signal === "wire_bytes" || signal === "in_flight";
  return (
    <section aria-label="Session timeline" className="mb-4">
      <div className="mb-2 flex flex-wrap items-center gap-2.5">
        <div className="w-44">
          <Select aria-label="Timeline metric" value={signal} onChange={e => setChosen(e.target.value as Signal)}>
            {signals.map(key => <option key={key} value={key}>{SIGNALS[key]}</option>)}
          </Select>
        </div>
        <span className="text-[12px] tabular-nums text-muted">
          {signal === "heat" ? "Stronger color means more requests" : at == null ?
            (signal === "p95" ? "95th percentile · " : "") + "Peak interval " + format(peak) :
            clock(at * series.slot_ms) + " · " + format(values[at])}
        </span>
        <div className="ml-auto flex min-w-0 flex-wrap items-center gap-2">
          {mapButton}
          {selection && <span title={selection} className="max-w-52 truncate text-[12px]">{selection}</span>}
          {pick && <button className="focus-ring shrink-0 text-[12px] text-accent hover:underline" onClick={() => onPick(null)}>Whole session</button>}
        </div>
      </div>
      {signal === "heat" ? <Heatmap /> : (
        <div className="flex gap-2">
          <div className="flex w-14 shrink-0 flex-col justify-between text-right text-[12px] tabular-nums text-muted">
            <span>{format(peak)}</span>{peak >= 2 && <span>{format(Math.round(peak/2))}</span>}<span>0</span>
          </div>
          <TimeChart minHeight={102} label={SIGNALS[signal] + " over time"} lines={[{ kind: bars ? "bars" : "area", values }]} />
        </div>
      )}
      <div className={clsx("flex justify-between py-1 text-[12px] tabular-nums text-muted", signal === "heat" ? "pl-12" : "pl-16")}>
        {[0, 0.25, 0.5, 0.75, 1].map(t => <span key={t}>{clock(t * report.length_ms)}</span>)}
      </div>
      <div className={signal === "heat" ? "pl-12" : "pl-16"}><Ribbon pick={pick} onPick={onPick} /></div>
    </section>
  );
}
