import { expect, it } from "vitest";
import { compareSessions, metricView } from "./agentReports";
import { demoReport } from "./demoReport";
import { buildSnapshot, editSnapshots, MAX_SNAPSHOTS } from "./snapshots";

const before = { ...buildSnapshot(demoReport, { id: "first", label: "First", createdAt: 1 }), baseline: true };
const after = { ...before, id: "next", startedAt: demoReport.started_at + 1, baseline: false,
  totals: { ...before.totals, failed: before.totals.failed + 1 },
  resources: { ...before.resources!, repeatedBytes: before.resources!.repeatedBytes * 2 + 65536 } };

it("compares only the requested sessions and suppresses automatic checks for partial captures", () => {
  expect(compareSessions([before, after], null, { after: after.id })).toMatchObject({
    before: { id: before.id }, after: { id: after.id }, comparable: true,
    regressions: ["Failed", "Repeated bytes"], totals: { failed: 1 },
  });
  expect(compareSessions([before], { ...after, coverage: { captured: 0, total: 1 } }, { before: before.id }))
    .toMatchObject({ comparable: false, partial: true, regressions: [] });
  expect(() => compareSessions([before], after, { before: "absent" })).toThrow();
  expect(() => compareSessions([before], after, { after: "absent" })).toThrow();
  expect(() => compareSessions([before], null, { before: before.id, after: before.id })).toThrow();
});

it("returns bounded, filtered resources and the original failure and retry without response bodies", () => {
  const failure = { id: 21, method: "GET", host: "example.test", path: "/items", status: 503, at: 1, retry_id: 22, retry_status: 200 };
  const image = { id: 12, path: "/card", host: "example.test", mime: "image/png", largest: 600000, downloads: 2,
    revalidated: 1, repeated_bytes: 600000, wire_bytes: 1200000, max_age: 60, policy: "fresh" };
  const report = { ...demoReport, app: null, findings: [], network: { ...demoReport.network,
    assets: [image, { ...image, id: 14 }], failures: [failure], failed: 1 } };
  expect(metricView("assets", report, { filter: "large", limit: 1 }, 500)).toMatchObject({
    total: 2, next: 1, items: [{ id: 12 }], resources: { large: 2, repeatedBytes: 1200000 },
  });
  expect(metricView("assets", report, { filter: "revalidated", offset: 1 }, 500))
    .toMatchObject({ next: null, items: [{ id: 14 }] });
  expect(metricView("insights", report, { view: "issues" }, 500)).toMatchObject({
    items: expect.arrayContaining([expect.objectContaining({ failure, tone: "warn" })]),
  });
});

it("keeps session transitions independent of persistent maps and isolates devices", () => {
  const visits = ["A", "B", "B", "A", "B"].map((screen, i) => ({ screen, from: i, to: i + 1 }));
  expect(metricView("session_map", { ...demoReport, visits }, {}, 500)).toMatchObject({
    transitions: [{ from: "A", to: "B", count: 2 }, { from: "B", to: "A", count: 1 }],
  });
  expect(() => metricView("session_map", { ...demoReport, devices: [...demoReport.devices, ...demoReport.devices] }, {}, 500)).toThrow();
});

it("keeps one baseline and refuses stale IDs, accidental removal and silent eviction", () => {
  expect(editSnapshots("set_baseline", [before, after], { id: after.id, enabled: true }))
    .toMatchObject([{ baseline: false }, { baseline: true }]);
  expect(() => editSnapshots("set_baseline", [before], { id: "gone", enabled: true })).toThrow();
  expect(() => editSnapshots("delete_snapshot", [before], { id: before.id })).toThrow();
  expect(editSnapshots("delete_snapshot", [before], { id: before.id, confirm: true })).toEqual([]);
  expect(() => editSnapshots("save_snapshot", Array(MAX_SNAPSHOTS).fill(before), {}, demoReport)).toThrow();
});
