import { createContext, memo, useCallback, useContext, useMemo, useState, type PointerEvent, type ReactNode, type RefCallback } from "react";
import clsx from "clsx";
import { formatMs } from "../../lib/format";
import { clock, pickedVisit, SLOTS, type Choice, type Latency, type Report } from "./report";

const MS_MIN = 10;
const MS_MAX = 10_000;
const HEAT_HEIGHT = 176;
const LABEL_CHAR = 6.5;

const Timeline = createContext<{ report: Report | null; at: number | null; setAt: (at: number | null) => void }>({
  report: null, at: null, setAt: () => {},
});

export function TimelineProvider({ report, children }: { report: Report; children: ReactNode }) {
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

export type Tone = "warn" | "danger";

const SPAN = {
  4: "md:basis-[calc(50%-7px)] xl:basis-[calc(33.333%-9px)]",
  6: "xl:basis-[calc(50%-7px)]",
  8: "xl:basis-[calc(66.666%-5px)]",
  12: "",
};

export function Card({ title, value, note, tone, read, span = 4, children }: {
  title: string;
  value?: string;
  note?: string;
  tone?: Tone;
  read?: (slot: number) => string | null;
  span?: keyof typeof SPAN;
  children?: ReactNode;
}) {
  const { report, at } = useCursor();
  const live = read != null && at != null && report != null;
  return (
    <section aria-label={title} className={clsx("flex min-w-0 grow basis-full flex-col rounded-[10px] bg-surface-2/60 p-4", SPAN[span])}>
      <h2 className="text-[12px] font-medium text-muted">{title}</h2>
      {value != null && (
        <p className="mt-0.5 flex min-w-0 items-baseline gap-2">
          <b className="whitespace-nowrap text-[24px] font-semibold leading-8 tracking-[-0.02em] tabular-nums text-txt">
            {live ? read(at) ?? "No data" : value}
          </b>
          <span className={clsx("truncate text-[12px]", live || !tone ? "text-muted" : tone === "warn" ? "text-warn" : "text-danger")}>
            {live ? `at ${clock(at * report.series.slot_ms)}` : note}
          </span>
        </p>
      )}
      <div className={clsx("pt-3", read && "flex flex-1 flex-col")}>{children}</div>
    </section>
  );
}

export function Hint({ children }: { children: ReactNode }) {
  return <p className="mt-2.5 text-[11px] text-muted">{children}</p>;
}

export function Keys({ items }: { items: [string, string][] }) {
  return (
    <p className="mt-2.5 flex gap-4 text-[11px] text-muted">
      {items.map(([color, name]) => (
        <span key={name} className="flex items-center gap-1.5">
          <span aria-hidden="true" className={clsx("h-1 w-3 rounded-full", color)} />
          {name}
        </span>
      ))}
    </p>
  );
}

function Shade({ width, height }: { width: number; height: number }) {
  const { report } = useCursor();
  if (!report) return null;
  const scale = width / report.length_ms;
  return (
    <g fill="var(--surface)" fillOpacity={0.72}>
      {outside(report.ranges, report.length_ms).map(([from, to]) => (
        <rect key={from} x={from * scale} width={Math.max(0, (to - from) * scale)} height={height} />
      ))}
    </g>
  );
}

export interface Line {
  values: (number | null)[];
  kind: "area" | "line" | "bars";
  className?: string;
}

export function TimeChart({ lines, minHeight = 84, label }: { lines: Line[]; minHeight?: number; label: string }) {
  const [ref, width, room] = useSize();
  const height = Math.max(minHeight, room);
  const { report, at, track } = useCursor();
  const top = Math.max(1, ...lines.flatMap((line) => line.values.map((v) => v ?? 0))) * 1.06;
  const step = width / SLOTS;
  const x = (i: number) => (i + 0.5) * step;
  const y = (v: number) => height - (v / top) * height;
  const scale = report ? width / report.length_ms : 0;
  return (
    <div ref={ref} {...track} className="relative flex-1" style={{ minHeight }}>
      <svg width={width} height={height} role="img" aria-label={label} className="absolute inset-0">
        {report?.visits.slice(1).map((v) => (
          <line key={v.from} x1={v.from * scale} x2={v.from * scale} y1={0} y2={height} className="stroke-line" strokeOpacity={0.55} />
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
              const points = values.map((v, i) => `${x(from + i)} ${y(v)}`);
              return (
                <g key={from}>
                  {line.kind === "area" && (
                    <path d={`M${x(from)} ${height}L${points.join("L")}L${x(from + values.length - 1)} ${height}Z`} className="fill-accent/15" />
                  )}
                  <path d={`M${points.join("L")}${points.length === 1 ? "h0.01" : ""}`} fill="none" strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" className={line.className ?? "stroke-accent"} />
                </g>
              );
            })}
          </g>
        )))}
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

export function Heatmap() {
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

export function Bars({ rows }: {
  rows: { name: string; share: number; value: string; split?: number; danger?: boolean; hint?: string }[];
}) {
  return (
    <ul className="flex flex-col gap-2 text-[12px]">
      {rows.map((row) => (
        <li key={row.name} title={row.hint} className="grid grid-cols-[minmax(0,2fr)_minmax(0,3fr)_auto] items-center gap-3">
          <span className="truncate font-mono text-txt">{row.name}</span>
          <span aria-hidden="true" className="flex h-2 gap-px">
            {row.share > 0 && (
              <span className={clsx("min-w-0.5 rounded-[2px]", row.danger ? "bg-danger" : "bg-accent")} style={{ width: `${row.share * (row.split ?? 1) * 100}%` }} />
            )}
            {row.split != null && <span className="rounded-[2px] bg-accent/35" style={{ width: `${row.share * (1 - row.split) * 100}%` }} />}
          </span>
          <span className="min-w-14 text-right font-mono tabular-nums text-muted">{row.value}</span>
        </li>
      ))}
    </ul>
  );
}

export function LatencyRange({ latency }: { latency: Latency }) {
  const at = (value: number) => `${logRatio(value) * 100}%`;
  return (
    <span role="img" aria-label={`p50 ${formatMs(latency.p50)}, p95 ${formatMs(latency.p95)}, p99 ${formatMs(latency.p99)}`} className="relative block h-4">
      <span className="absolute inset-x-0 top-1/2 h-px bg-line" />
      <span className="absolute top-1/2 h-[3px] -translate-y-1/2 rounded-full bg-accent/45" style={{ left: at(latency.p50), right: `calc(100% - ${at(latency.p99)})` }} />
      <span className="absolute top-1/2 h-3 w-[3px] -translate-x-1/2 -translate-y-1/2 rounded-full bg-txt" style={{ left: at(latency.p50) }} />
      <span className="absolute top-1/2 size-2 -translate-x-1/2 -translate-y-1/2 rounded-full bg-accent ring-2 ring-surface" style={{ left: at(latency.p95) }} />
    </span>
  );
}

export function Ribbon({ pick, onPick }: { pick: Choice | null; onPick: (pick: Choice | null) => void }) {
  const { report, at, track } = useCursor();
  const [ref, width] = useSize();
  if (!report || report.visits.length === 0) return null;
  const { visits, length_ms: length } = report;
  const chosen = pickedVisit(visits, pick);
  return (
    <div ref={ref} className="relative h-8" role="group" aria-label="Screens in this session" {...track}>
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
              "focus-ring absolute inset-y-0 truncate rounded-[4px] text-left text-[11px]",
              space > 20 && "px-1.5",
              picked ? "bg-accent text-accent-fg" : pick ? "bg-surface-2/50 text-muted hover:bg-surface-2" : "bg-surface-2 text-txt hover:bg-line",
            )}
            style={{ left: `${(v.from / length) * 100}%`, width: `max(2px, calc(${((v.to - v.from) / length) * 100}% - 2px))` }}
          >
            {space > Math.min(52, v.screen.length * LABEL_CHAR + 14) && v.screen}
          </button>
        );
      })}
      {at != null && <span className="pointer-events-none absolute -bottom-1 top-0 w-px bg-txt" style={{ left: `${((at + 0.5) / SLOTS) * 100}%` }} />}
    </div>
  );
}
