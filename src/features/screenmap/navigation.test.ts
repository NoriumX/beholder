import { expect, it } from "vitest";
import type { Lab, LabRun, LabStep } from "../lab/types";
import { launchGaps, routeDraft } from "./navigation";
import { testPath } from "./testPath";
import { element, map, status } from "./fixtures";
import { labChecks } from "./labChecks";

const route = {
  ...map,
  screens: [
    map.screens[0],
    { ...map.screens[1], elements: [element("finish", 1)], readOnlyIds: ["detail"] },
    { ...map.screens[2], visits: 1, readOnlyIds: ["message"] },
  ],
  transitions: [
    ...map.transitions,
    { from: "DETAIL", to: "SETTINGS", count: 2, declared: false, via: [] },
    { from: "DETAIL", to: "HOME", count: 1, declared: false, via: [] },
  ],
};

const flow: Partial<LabStep>[] = [
  { kind: "launch", screens: ["HOME"], screenSegment: 1 },
  { kind: "tap", target: "id=btn_next" },
  { kind: "await", target: "visible id=detail", screens: ["DETAIL"], screenSegment: 1 },
  { kind: "tap", target: "id=finish", screens: ["SETTINGS"], screenSegment: 1 },
  { kind: "idle" },
  { kind: "assert", target: 'id=message equals "Done"' },
];

function run(steps: Partial<LabStep>[], override: Partial<LabRun> = {}): LabRun {
  return {
    device: "one", ok: true, revisionMatches: true, passed: steps.length, failed: 0, errored: 0, skipped: 0,
    startedAt: 10, durationMs: 50, steps: steps.map((s, index) => ({ index, status: "pass", kind: "idle", ...s })), ...override,
  };
}

function lab(...runs: LabRun[]): Lab {
  return { dir: "lab", problems: [], matrices: [], running: null,
    tests: runs.map((last, i) => ({ app: map.app, path: `case${i}.yaml`, last })) };
}

it("links each direction to its control, passing case and destination check in one session", () => {
  const result = labChecks(route, lab(run(flow)));
  expect(result.routes.get(route.transitions[0])?.get("btn_next")).toEqual(new Set(["case0"]));
  expect(result.routes.get(route.transitions[2])?.get("finish")).toEqual(new Set(["case0"]));
  expect(result.gaps).toEqual([route.transitions[3]]);
  expect(result.pathCases(["HOME", "DETAIL", "SETTINGS"])).toEqual(["case0"]);
  expect(result.pathCases(["HOME", "SETTINGS"])).toEqual([]);
  expect(result.pathCases(["HOME", "DETAIL"])).toEqual(["case0"]);
});

it("accepts a destination check before its delayed signal only after the matching tap", () => {
  const [start, tap, arrival] = flow;
  const check = { ...arrival, screens: undefined, screenSegment: undefined };
  const signal = { ...arrival, kind: "idle", target: undefined };
  const paths = (...steps: Partial<LabStep>[]) => labChecks(route, lab(run(steps))).pathCases(["HOME", "DETAIL"]);
  expect(paths(start, tap, check, signal)).toEqual(["case0"]);
  expect(paths(start, check, tap, signal)).toEqual([]);
  expect(paths(start, tap, signal, tap, check)).toEqual([]);
});

it("does not stitch two passing fragments into a launch path", () => {
  const first = run(flow.slice(0, 3));
  const second = run([{ ...flow[2], kind: "launch" }, ...flow.slice(3)], { device: "two" });
  const result = labChecks(route, lab(first, second));
  expect(result.gaps).toHaveLength(1);
  expect(result.pathCases(["HOME", "DETAIL", "SETTINGS"])).toEqual([]);
});

it("leaves a gap across missing, interrupted or ambiguous evidence", () => {
  const [start, tap, arrival] = flow;
  const partial = [start, tap, arrival];
  for (const last of [
    run(partial, { revisionMatches: false }), run(partial, { ok: false }), run(partial, { device: undefined }),
    run(partial, { runContexts: [{ test: "other", runContext: null }] }),
    run([start, arrival]), run([start, tap, tap, arrival]), run([start, tap, { kind: "launch" }, arrival]),
    run([start, { ...tap, target: "id=btn_help" }, arrival]), run([start, { ...tap, status: "skip" }, arrival]),
    run([start, { ...tap, shutdown: true }, arrival]), run([start, { ...tap, test: "other" }, arrival]),
    run([start, tap, { ...arrival, screenSegment: undefined }]), run([start, tap, { ...arrival, screenSegment: 2 }]),
    run([start, tap, { ...arrival, screens: ["HOME", "DETAIL"] }]), run([start, tap, { ...arrival, target: "visible id=message" }]),
    run([start, tap, { ...arrival, kind: "idle" }, { kind: "tap" }, { ...arrival, screens: undefined }]),
  ]) {
    expect(labChecks(route, lab(last)).gaps).toHaveLength(3);
  }
  const shared = { ...route, screens: [...route.screens, { ...route.screens[1], name: "OTHER" }] };
  expect(labChecks(shared, lab(run(flow))).gaps).toHaveLength(3);
});

it("finds fragmented launch paths and only preselects proven controls in a reviewable draft", () => {
  const data = { ...status, map: route, steps: { ...status.steps, SETTINGS: ["launch", "wait DETAIL", "wait SETTINGS"] },
    arrivals: { DETAIL: { from: "HOME", tap: null }, SETTINGS: { from: "DETAIL", tap: null } } };
  const partial = labChecks(route, lab(run(flow.slice(0, 3)), run([{ ...flow[2], kind: "launch" }, ...flow.slice(3)])));
  expect(launchGaps(data, partial.pathCases)).toEqual(new Set(["SETTINGS"]));
  const full = labChecks(route, lab(run(flow)));
  expect(launchGaps(data, full.pathCases)).toEqual(new Set());
  const path = testPath(data, "SETTINGS");
  const taps = (checks: typeof partial) => routeDraft(path, checks.routes).map((s) => s.check.tap);
  expect(taps(partial)).toEqual(["btn_next", "finish", null]);
  expect(taps(labChecks(route, lab(run(flow.slice(0, 3)))))).toEqual(["btn_next", "", null]);
  expect(path[0].check.tap).toBeNull();
});
