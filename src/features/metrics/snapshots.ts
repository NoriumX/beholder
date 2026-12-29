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
  const before = all.find((s) => s.id === beforeId) ?? newest.find((s) => s.id !== after?.id) ?? null;
  return { before, after };
}

export function serializeSnapshots(list: MetricSnapshot[]): string {
  return JSON.stringify(list);
}

export function parseSnapshots(raw: string | null): MetricSnapshot[] {
  const parsed = raw == null ? null : tryParseSnapshots(raw);
  return parsed ?? [];
}

function tryParseSnapshots(raw: string): MetricSnapshot[] | null {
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
  const capped = snapshots.slice(-MAX_SNAPSHOTS);
  return capped;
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
