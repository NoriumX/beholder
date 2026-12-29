import { describe, expect, it } from "vitest";
import { demoReport } from "./demoReport";
import type { HostStat, Report } from "./report";
import { buildSnapshot, chooseSides, compareSnapshots, parseSnapshots, serializeSnapshots } from "./snapshots";

const host = (name: string, wire: number): HostStat => ({
  host: name, count: 1, failed: 0, wire_bytes: wire, decoded_bytes: wire * 2, sent_bytes: 0, p95_ms: 10,
});

function reportOf(hosts: HostStat[], session: Partial<Report["session"]> = {}): Report {
  const wire = hosts.reduce((n, h) => n + h.wire_bytes, 0);
  return {
    ...demoReport,
    app: null,
    session: { count: hosts.length, failed: 0, wire_bytes_in: wire, bytes_out: 0, ...session },
    network: { ...demoReport.network, hosts },
  };
}

function makeSnapshot(label: string, wire: number) {
  return buildSnapshot(reportOf([host("a.com", wire)]), { id: `snap-${label}`, label, createdAt: 1_000 });
}

describe("buildSnapshot", () => {
  it("keeps the session totals and every host", () => {
    const hosts = Array.from({ length: 12 }, (_, i) => host(`h${i}.com`, 10 + i));
    const report = { ...reportOf(hosts, { count: 20, wire_bytes_in: 9_000, bytes_out: 70, failed: 3 }), kept: 12 };
    const snap = buildSnapshot(report, { id: "s1", label: "before", createdAt: 5_000 });
    expect(snap).toMatchObject({ id: "s1", label: "before", createdAt: 5_000, coverage: { captured: 12, total: 20 } });
    expect(snap.domains).toHaveLength(12);
    expect(snap.totals).toMatchObject({ count: 20, wireBytesIn: 9_000, bytesOut: 70, failed: 3 });
    expect(snap.app).toBeUndefined();
  });

  it("keeps the app readings and the last cold start", () => {
    const { app } = buildSnapshot(demoReport, { id: "s", label: "s", createdAt: 1 });
    expect(app).toMatchObject({ package: "com.shop.app", memoryPeak: demoReport.app?.memory?.peak, coldStartMs: 1_840 });
    expect(app?.lateFrames).toBeCloseTo(2.2, 1);
  });
});

describe("snapshot persistence", () => {
  it("round-trips through serialize and parse", () => {
    const list = [makeSnapshot("a", 10), makeSnapshot("b", 20)];
    const parsed = parseSnapshots(serializeSnapshots(list));
    expect(parsed).toHaveLength(2);
    expect(parsed[0].label).toBe("a");
    expect(parsed[0].totals.wireBytesIn).toBe(10);
  });

  it("caps the stored list and drops garbage", () => {
    expect(parseSnapshots("not json")).toEqual([]);
    expect(parseSnapshots(null)).toEqual([]);
    const many = Array.from({ length: 25 }, (_, i) => makeSnapshot(`s${i}`, i));
    const parsed = parseSnapshots(serializeSnapshots(many));
    expect(parsed).toHaveLength(20);
    expect(parsed[0].label).toBe("s5");
    expect(parsed[19].label).toBe("s24");
  });

  it("still reads snapshots saved before the app readings existed", () => {
    const old = { ...buildSnapshot(demoReport, { id: "old", label: "old", createdAt: 1 }), app: undefined };
    const [parsed] = parseSnapshots(JSON.stringify([old]));
    expect(parsed.app).toBeUndefined();
    expect(compareSnapshots(parsed, makeSnapshot("new", 10)).totals.count).toBe(1 - demoReport.session.count);
  });
});

describe("compareSnapshots", () => {
  it("returns totals deltas and per-domain rows sorted by abs wire delta", () => {
    const a = buildSnapshot(reportOf([host("x.com", 100), host("gone.com", 40)]), { id: "a", label: "a", createdAt: 1 });
    const b = buildSnapshot(reportOf([host("x.com", 150), host("new.com", 50)]), { id: "b", label: "b", createdAt: 2 });
    const cmp = compareSnapshots(a, b);
    expect(cmp.totals.wireBytesIn).toBe(60);
    expect(cmp.totals.count).toBe(0);
    expect(cmp.domains.map((r) => r.host)).toEqual(["x.com", "new.com", "gone.com"]);
    expect(cmp.domains[0].deltaWire).toBe(50);
    expect(cmp.domains[1].a).toBeNull();
    expect(cmp.domains[2].b).toBeNull();
    expect(cmp.domains[2].deltaWire).toBe(-40);
  });

  it("handles null p95 deltas", () => {
    const a = makeSnapshot("a", 10);
    const b = makeSnapshot("b", 20);
    const cmp = compareSnapshots(a, b);
    expect(cmp.totals.p95DeltaMs).toBe(0);
  });
});

describe("chooseSides", () => {
  const [old, recent, current] = [makeSnapshot("old", 1), makeSnapshot("recent", 2), makeSnapshot("current", 3)];
  const labels = (sides: ReturnType<typeof chooseSides>) => [sides.before?.label ?? null, sides.after?.label ?? null];

  it("reads from the last snapshot to the current session, so growth is positive", () => {
    const sides = chooseSides([old, recent], current);
    expect(labels(sides)).toEqual(["recent", "current"]);
    expect(compareSnapshots(sides.before!, sides.after!).totals.wireBytesIn).toBe(1);
  });

  it("compares the last two snapshots when there is no traffic", () => {
    expect(labels(chooseSides([old, recent], null))).toEqual(["old", "recent"]);
    expect(labels(chooseSides([old], null))).toEqual([null, "old"]);
  });

  it("keeps what the person chose and recovers when it was deleted", () => {
    expect(labels(chooseSides([old, recent], current, old.id, recent.id))).toEqual(["old", "recent"]);
    expect(labels(chooseSides([recent], current, old.id, old.id))).toEqual(["recent", "current"]);
  });
});
