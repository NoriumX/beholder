import { expect, it } from "vitest";
import type { Lab, LabRun } from "../lab/types";
import { element, map } from "./fixtures";
import { labChecks } from "./labChecks";

const last: LabRun = {
  ok: true, passed: 1, failed: 0, errored: 0, skipped: 0, startedAt: 1, durationMs: 1, revisionMatches: true,
  steps: [
    { index: 0, kind: "await", status: "pass", target: "visible id=btn_next" },
    { index: 1, kind: "await", status: "pass", target: "visible id=btn_next" },
    { index: 2, kind: "assert", status: "pass", target: 'id=count equals "2 items"' },
  ],
};
const test = { app: map.app, path: "cart.yaml", last };
const lab: Lab = { dir: "lab", problems: [], matrices: [], running: null, tests: [test] };

it("separates observed controls from value assertions without storing expected text", () => {
  const result = labChecks(map, lab);
  expect(result.counts).toEqual({ "Value checked": 0, "Visibility only": 1, "No checks": 1 });
  expect(result.missing).toEqual(["count"]);
  expect(result.screens.get("HOME")?.checks).toEqual([{ id: "btn_next", kind: "Visible", cases: new Set(["cart"]) }]);
  const updated = { ...map, screens: [{ ...map.screens[0], elements: [...map.screens[0].elements, element("count", 0)] }] };
  const value = labChecks(updated, lab).screens.get("HOME");
  expect(value?.label).toBe("Value checked");
  expect(value?.checks).toHaveLength(2);
  expect(JSON.stringify(value)).not.toContain("2 items");
});

it("never credits a stage solely for shared controls, labels, taps or provisional observations", () => {
  const stages = ["Start", "Review", "Finish"].map((name) => ({
    ...map.screens[0], name, elements: [element("btn_next", 1), { ...element("count", 1), kind: "text" as const }],
  }));
  const unknown = { ...map.screens[0], name: "(no screen view)", elements: [element("count", 2)] };
  const result = labChecks({ ...map, screens: [...stages, unknown, map.screens[2]] }, lab);
  expect(result.counts["No checks"]).toBe(3);
  expect(result.shared).toEqual(["btn_next"]);
  expect(result.missing).toEqual(["count"]);
  expect(result.screens.size).toBe(3);
});

it("credits a read-only assertion only on the visited screen that owns its ID", () => {
  const home = { ...map.screens[0], readOnlyIds: ["count"] };
  const result = labChecks({ ...map, screens: [home, map.screens[1]] }, lab);
  expect(result.screens.get("HOME")?.label).toBe("Value checked");
  expect(result.missing).toEqual([]);
  const detail = { ...map.screens[1], elements: [element("count", 1)] };
  const ambiguous = labChecks({ ...map, screens: [home, detail] }, lab);
  expect(ambiguous.shared).toEqual(["count"]);
  expect(ambiguous.screens.get("HOME")?.label).toBe("Visibility only");
  expect(ambiguous.screens.get("DETAIL")?.label).toBe("No checks");
});

it("ignores other apps, stale, interrupted, failed and active runs and non-check steps", () => {
  const inputs: Lab[] = [
    { ...lab, tests: [{ ...test, app: "other" }] },
    { ...lab, running: { matrix: null, test: test.path, row: test.path, queue: [], step: 1, startedAt: 2 } },
    ...[{ revisionMatches: false }, { revisionMatches: undefined }, { ok: false }, { guard: ["blocked"] }, { steps: [
      { index: 0, kind: "tap", status: "pass", target: "btn_next" },
      { index: 1, kind: "assert", status: "skip", target: 'id=btn_next equals "Next"' },
      { index: 2, kind: "await", status: "pass", target: "visible id=btn_next", shutdown: true },
    ] }].map((change) => ({ ...lab, tests: [{ ...test, last: { ...last, ...change } }] })),
  ];
  for (const input of inputs) expect(labChecks(map, input).counts["No checks"]).toBe(2);
});

it("keeps variants and revision-scoped catalog cases separate and rejects conflicting app overrides", () => {
  const matrix = { file: "matrices/orders.toml", test: test.path, rows: [{ name: "small", last }] };
  const data = { ...lab, matrices: [matrix] };
  expect(labChecks(map, { ...data, matrices: [{ ...matrix, app: "other" }] }).counts["No checks"]).toBe(2);
  const result = labChecks(map, { ...data, catalog: [{
    file: "store.toml", revision: "v1", app: map.app, name: "Store", actions: [], cockpit: null, block: [], inspect_only: [],
    scenarios: [{ id: "ready", name: "Ready", actions: [], mode: "inspect", feature: "Orders", requires: "",
      values: {}, last: { ...last, revisionMatches: undefined } }],
  }] });
  expect(result.screens.get("HOME")?.checks[0].cases).toEqual(new Set(["orders / small", "Store · Orders / Ready"]));
});
