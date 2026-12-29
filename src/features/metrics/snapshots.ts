import { resources } from "./resources";
import type { Report } from "./report";

export const MAX_SNAPSHOTS = 20;

export interface MetricTotals {
  count: number;
  failed: number;
  bytesIn: number;
  wireBytesIn: number;
  bytesOut: number;
  p50Ms: number | null;
  p95Ms: number | null;
  avgTtfbMs: number | null;
}

export interface DomainStat {
  host: string;
  count: number;
  failed: number;
  bytesIn: number;
  wireBytesIn: number;
  bytesOut: number;
  p95Ms: number | null;
}

export interface AppStats {
  package: string;
  memoryPeak: number | null;
  cpuAverage: number | null;
  lateFrames: number | null;
  coldStartMs: number | null;
}

export interface MetricSnapshot {
  id: string;
  label: string;
  createdAt: number;
  totals: MetricTotals;
  domains: DomainStat[];
  coverage: { captured: number; total: number };
  app?: AppStats;
  startedAt?: number;
  build?: Report["build"];
  resources?: ReturnType<typeof resources>;
  baseline?: boolean;
}

export interface SnapshotDomainRow {
  host: string;
  a: DomainStat | null;
  b: DomainStat | null;
  deltaWire: number;
  deltaCount: number;
}

export interface SnapshotComparison {
  totals: {
    wireBytesIn: number;
    bytesOut: number;
    count: number;
    failed: number;
    p95DeltaMs: number | null;
  };
  domains: SnapshotDomainRow[];
}

export function buildSnapshot(report: Report, meta: { id: string; label: string; createdAt: number }): MetricSnapshot {
  const { session, network, app } = report;
  const cold = app?.starts.filter((start) => start.cold).pop();
  return {
    ...meta,
    startedAt: report.started_at,
    build: report.build,
    resources: resources(network),
    totals: {
      count: session.count,
      failed: session.failed,
      bytesIn: network.decoded_bytes,
      wireBytesIn: session.wire_bytes_in,
      bytesOut: session.bytes_out,
      p50Ms: network.latency?.p50 ?? null,
      p95Ms: network.latency?.p95 ?? null,
      avgTtfbMs: network.first_byte_ms,
    },
    domains: network.hosts.map((h) => ({
      host: h.host, count: h.count, failed: h.failed, bytesIn: h.decoded_bytes, wireBytesIn: h.wire_bytes, bytesOut: h.sent_bytes, p95Ms: h.p95_ms,
    })),
    coverage: { captured: report.kept, total: session.count },
    ...(app && {
      app: {
        package: app.package,
        memoryPeak: app.memory?.peak ?? null,
        cpuAverage: app.cpu?.average ?? null,
        lateFrames: app.frames?.total ? (app.frames.late / app.frames.total) * 100 : null,
        coldStartMs: cold?.ms ?? null,
      },
    }),
  };
}

export function chooseSides(
  snapshots: MetricSnapshot[], current: MetricSnapshot | null, beforeId?: string | null, afterId?: string | null,
): { before: MetricSnapshot | null; after: MetricSnapshot | null } {
  const newest = [...snapshots].reverse();
  const all = current ? [current, ...newest] : newest;
  const after = all.find((s) => s.id === afterId) ?? all[0] ?? null;
  const before = newest.find((s) => s.id === beforeId) ?? (after && baselineFor(snapshots, after))
    ?? newest.find((s) => s.id !== after?.id) ?? null;
  return { before, after };
}

export function serializeSnapshots(list: MetricSnapshot[]): string {
  return JSON.stringify(list);
}

export function parseSnapshots(raw: string | null, strict = false): MetricSnapshot[] {
  if (raw == null) return [];
  const parsed = tryParseSnapshots(raw, strict);
  if (strict && !parsed) throw new Error("Saved sessions need review before changes can be made.");
  return parsed ?? [];
}

function tryParseSnapshots(raw: string, strict: boolean): MetricSnapshot[] | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return null;
  }
  if (!Array.isArray(parsed)) return null;
  const snapshots: MetricSnapshot[] = [];
  for (const entry of parsed) {
    const snap = tryParseSnapshot(entry);
    if (snap != null) snapshots.push(snap);
  }
  if (strict && (parsed.length !== snapshots.length || snapshots.length > MAX_SNAPSHOTS)) return null;
  return snapshots.slice(-MAX_SNAPSHOTS);
}

function tryParseSnapshot(entry: unknown): MetricSnapshot | null {
  if (typeof entry !== "object" || entry === null || Array.isArray(entry)) return null;
  const source = entry as Record<string, unknown>;
  if (typeof source.id !== "string" || source.id === "") return null;
  if (typeof source.label !== "string") return null;
  if (typeof source.createdAt !== "number") return null;
  if (typeof source.totals !== "object" || source.totals === null) return null;
  if (!Array.isArray(source.domains)) return null;
  if (typeof source.coverage !== "object" || source.coverage === null) return null;
  return entry as MetricSnapshot;
}

export function compareSnapshots(a: MetricSnapshot, b: MetricSnapshot): SnapshotComparison {
  const hosts = new Map<string, { a: DomainStat | null; b: DomainStat | null }>();
  for (const stat of a.domains) hosts.set(stat.host, { a: stat, b: null });
  for (const stat of b.domains) {
    const existing = hosts.get(stat.host);
    if (existing == null) hosts.set(stat.host, { a: null, b: stat });
    else existing.b = stat;
  }
  const domains = [...hosts.entries()]
    .map(([host, pair]) => ({
      host,
      a: pair.a,
      b: pair.b,
      deltaWire: (pair.b?.wireBytesIn ?? 0) - (pair.a?.wireBytesIn ?? 0),
      deltaCount: (pair.b?.count ?? 0) - (pair.a?.count ?? 0),
    }))
    .sort((x, y) => Math.abs(y.deltaWire) - Math.abs(x.deltaWire));
  const p95a = a.totals.p95Ms;
  const p95b = b.totals.p95Ms;
  return {
    totals: {
      wireBytesIn: b.totals.wireBytesIn - a.totals.wireBytesIn,
      bytesOut: b.totals.bytesOut - a.totals.bytesOut,
      count: b.totals.count - a.totals.count,
      failed: b.totals.failed - a.totals.failed,
      p95DeltaMs: p95a != null && p95b != null ? p95b - p95a : null,
    },
    domains,
  };
}

export function comparable(a: MetricSnapshot, b: MetricSnapshot) {
  if (a.id === b.id || (a.startedAt != null && a.startedAt === b.startedAt)) return false;
  if ([a,b].some(s => s.coverage.captured < s.coverage.total)) return false;
  const left = a.build?.package ?? a.app?.package;
  const right = b.build?.package ?? b.app?.package;
  if (left || right) return !!left && left === right;
  const hosts = new Set(a.domains.map(d => d.host));
  return b.domains.some(d => hosts.has(d.host));
}

export function baselineFor(sessions: MetricSnapshot[], current: MetricSnapshot) {
  const candidates = sessions.filter(s => comparable(s, current));
  return candidates.find(s => s.baseline) ?? candidates[candidates.length - 1];
}

export function regressions(before: MetricSnapshot, after: MetricSnapshot) {
  if (!comparable(before, after)) return [];
  const warnings: string[] = [];
  const growth = (key: string, was: number | null, now: number | null, floor: number) => {
    if (was != null && now != null && now - was >= Math.max(floor, was * 0.2)) warnings.push(key);
  };
  const a = before.totals;
  const b = after.totals;
  if (b.failed > a.failed) warnings.push("Failed");
  growth("95% within", a.p95Ms, b.p95Ms, 50);
  growth("Median response", a.p50Ms, b.p50Ms, 25);
  growth("First byte", a.avgTtfbMs, b.avgTtfbMs, 25);
  growth("Downloaded", a.wireBytesIn, b.wireBytesIn, 100 * 1024);
  growth("Uploaded", a.bytesOut, b.bytesOut, 100 * 1024);
  if (before.resources && after.resources) {
    growth("Image bytes", before.resources.imageBytes, after.resources.imageBytes, 100 * 1024);
    growth("Repeated bytes", before.resources.repeatedBytes, after.resources.repeatedBytes, 20 * 1024);
    growth("No policy", before.resources.missing, after.resources.missing, 1);
    growth("Large images", before.resources.large, after.resources.large, 1);
  }
  if (before.app && after.app && before.app.package === after.app.package) {
    growth("Peak memory", before.app.memoryPeak, after.app.memoryPeak, 5 * 1024 * 1024);
    growth("Average CPU", before.app.cpuAverage, after.app.cpuAverage, 5);
    growth("Late frames", before.app.lateFrames, after.app.lateFrames, 2);
    growth("Cold start", before.app.coldStartMs, after.app.coldStartMs, 100);
  }
  return warnings;
}

type Change = [string, number | null, number | null, "count" | "ms" | "bytes" | "percent"];

export function snapshotChanges(before: MetricSnapshot, after: MetricSnapshot) {
  const a = before.totals;
  const b = after.totals;
  const rows: Change[] = [
    ["Requests", a.count, b.count, "count"],
    ["Failed", a.failed, b.failed, "count"],
    ["Downloaded", a.wireBytesIn, b.wireBytesIn, "bytes"],
    ["Uploaded", a.bytesOut, b.bytesOut, "bytes"],
    ["Median response", a.p50Ms, b.p50Ms, "ms"],
    ["95% within", a.p95Ms, b.p95Ms, "ms"],
    ["First byte", a.avgTtfbMs, b.avgTtfbMs, "ms"],
  ];
  const earlier = before.resources;
  const later = after.resources;
  if (earlier && later) {
    rows.push(
      ["Image bytes", earlier.imageBytes, later.imageBytes, "bytes"],
      ["Image downloads", earlier.images, later.images, "count"],
      ["Large images", earlier.large, later.large, "count"],
      ["Repeated bytes", earlier.repeatedBytes, later.repeatedBytes, "bytes"],
      ["GETs with max-age", earlier.cacheable, later.cacheable, "count"],
      ["No policy", earlier.missing, later.missing, "count"],
      ["Revalidated · 304", earlier.revalidated, later.revalidated, "count"],
    );
  }
  const x = before.app;
  const y = after.app;
  if (x && y && x.package === y.package) {
    rows.push(
      ["Peak memory", x.memoryPeak, y.memoryPeak, "bytes"],
      ["Average CPU", x.cpuAverage, y.cpuAverage, "percent"],
      ["Late frames", x.lateFrames, y.lateFrames, "percent"],
      ["Cold start", x.coldStartMs, y.coldStartMs, "ms"],
    );
  }
  return rows.filter(([,was,now]) => was != null || now != null).map(([name, was, now, unit]) => ({
    name, was, now, unit, delta: was == null || now == null ? null : now - was,
  }));
}

export type SnapshotEdit = "save_snapshot" | "set_baseline" | "delete_snapshot";
export interface SnapshotArgs {
  id?: string;
  label?: string;
  enabled?: boolean;
  confirm?: boolean;
}

export function editSnapshots(kind: SnapshotEdit, saved: MetricSnapshot[], args: SnapshotArgs, report?: Report) {
  if (kind === "save_snapshot") {
    if (!report || (!report.session.count && !report.app) || report.ranges.length) throw new Error("Capture a whole session first.");
    if (saved.length >= MAX_SNAPSHOTS) throw new Error("Saved sessions are full. Review them in Compare.");
    const now = Date.now();
    const time = new Date(now).toLocaleString([], { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false });
    const build = report.build;
    const label = [build && `v${build.version} (${build.code})`, args.label?.trim(), time].filter(Boolean).join(", ");
    const id = "snap-" + now;
    if (saved.some(s => s.id === id)) throw new Error("A session was just saved. Retry.");
    return [...saved, buildSnapshot(report, { id, label, createdAt: now })];
  }
  if (saved.filter(s => s.id === args.id).length !== 1) throw new Error("Choose an existing session ID.");
  if (kind === "delete_snapshot" && args.confirm === true) return saved.filter(s => s.id !== args.id);
  if (kind === "set_baseline" && typeof args.enabled === "boolean") {
    return saved.map(s => ({ ...s, baseline: args.enabled ? s.id === args.id : s.id !== args.id && !!s.baseline }));
  }
  throw new Error("Invalid saved session change.");
}
