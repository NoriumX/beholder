import { describe, expect, it } from "vitest";
import type { Device } from "../../store/types";
import { buildAssignments, planDevices, suggestSuites } from "./parallel";
import type { Lab, LabSuite } from "./types";

const suites: LabSuite[] = [
  { file: "suites/smoke.toml", scenarios: ["a.yaml", "b.yaml", "c.yaml"] },
  { file: "suites/cart.toml", scenarios: ["d.yaml"] },
];

describe("buildAssignments", () => {
  it("gives a suite chosen on one device whole to that device", () => {
    expect(buildAssignments({ "emulator-5554": "suites/smoke.toml", "emulator-5556": "suites/cart.toml" }, suites, { environment: "e" })).toEqual([
      { serial: "emulator-5554", suite: "suites/smoke.toml", matrices: ["a.yaml", "b.yaml", "c.yaml"], environment: "e" },
      { serial: "emulator-5556", suite: "suites/cart.toml", matrices: ["d.yaml"], environment: "e" },
    ]);
  });

  it("splits a suite chosen on several devices between them in order", () => {
    const result = buildAssignments({ a: "suites/smoke.toml", b: "suites/smoke.toml" }, suites, {});
    expect(result.map((r) => [r.serial, r.matrices])).toEqual([
      ["a", ["a.yaml", "c.yaml"]],
      ["b", ["b.yaml"]],
    ]);
  });

  it("balances a split by how long each scenario takes and keeps the suite order on each device", () => {
    const minutes: Record<string, number> = { cart: 13, checkout: 7, guided: 6, pdp: 21, plp: 29, returnables: 25 };
    const all: LabSuite[] = [{ file: "suites/all.toml", scenarios: Object.keys(minutes) }];
    const split = buildAssignments({ a: "suites/all.toml", b: "suites/all.toml", c: "suites/all.toml" }, all, {}, undefined, (s) => minutes[s]);
    expect(split.map((r) => r.matrices)).toEqual([["guided", "plp"], ["checkout", "returnables"], ["cart", "pdp"]]);
  });

  it("sends only the runnable scenarios, alone or split", () => {
    const runnable = (s: string) => s !== "b.yaml";
    expect(buildAssignments({ a: "suites/smoke.toml" }, suites, {}, runnable)[0].matrices).toEqual(["a.yaml", "c.yaml"]);
    const split = buildAssignments({ a: "suites/smoke.toml", b: "suites/smoke.toml" }, suites, {}, runnable);
    expect(split.map((r) => r.matrices)).toEqual([["a.yaml"], ["c.yaml"]]);
    expect(buildAssignments({ a: "suites/smoke.toml" }, suites, {}, () => false)).toEqual([]);
  });

  it("runs a suite in the environment it names", () => {
    const named = [{ ...suites[0], environment: "environments/mx.toml" }, suites[1]];
    const alone = buildAssignments({ a: "suites/smoke.toml", b: "suites/cart.toml" }, named, { environment: "environments/br.toml" });
    expect(alone.map((r) => r.environment)).toEqual(["environments/mx.toml", "environments/br.toml"]);
    const split = buildAssignments({ a: "suites/smoke.toml", b: "suites/smoke.toml" }, named, { environment: "" });
    expect(split.map((r) => r.environment)).toEqual(["environments/mx.toml", "environments/mx.toml"]);
  });

  it("drops devices left without tests and devices without a choice", () => {
    const result = buildAssignments({ a: "suites/cart.toml", b: "suites/cart.toml", c: "" }, suites, {});
    expect(result).toEqual([{ serial: "a", suite: "suites/cart.toml", matrices: ["d.yaml"] }]);
  });
});

describe("device plan", () => {
  const devices: Device[] = ["A", "B", "C"].map((serial) => ({ serial, state: "Online", is_emulator: serial !== "C", model: null }));
  const lab: Lab = {
    dir: "lab", suites, matrices: [], problems: [], running: null,
    environments: [{ file: "qa", app: "app", checkpoint: true }],
    tests: ["a.yaml", "b.yaml", "c.yaml", "d.yaml"].map((path, i) => ({ path, last: null, steps: i })),
  };
  const selected = { A: suites[0].file, B: suites[0].file };

  it("splits runnable work, respects write permissions and ignores unrelated busy devices", () => {
    const running = { serial: "C", row: "D", queue: [], matrix: null, step: 1, startedAt: 1 };
    const plan = planDevices({ ...lab, running }, devices, selected, "qa", false);
    expect(plan.problem).toBeNull();
    expect(plan.assignments.map((a) => [a.serial, a.matrices, a.environment, a.allowWrites])).toEqual([
      ["A", ["c.yaml"], "qa", undefined], ["B", ["b.yaml"], "qa", undefined],
    ]);
    expect(planDevices({ ...lab, running: { ...running, serial: "B" } }, devices, selected, "qa", true).problem).toContain("busy");
    expect(planDevices(lab, devices, selected, "qa", true).assignments[0].allowWrites).toBe(true);
  });

  it("blocks stale choices, missing environments, extra devices and incompatible checkpoints", () => {
    expect(planDevices(lab, devices.slice(1), selected, "qa", false).problem).toContain("offline");
    expect(planDevices(lab, devices, selected, "absent", false).problem).toContain("does not exist");
    expect(planDevices(lab, devices, { ...selected, C: suites[0].file }, "", false).problem).toContain("No runnable");
    expect(planDevices(lab, devices, { C: suites[1].file }, "qa", false).problem).toContain("emulator");
  });

  it("previews independent suites only on idle emulators and rejects shared report paths", () => {
    const overlap = { file: "suites/overlap.toml", scenarios: ["b.yaml"] };
    const data = { ...lab, suites: [overlap, ...suites] };
    expect(suggestSuites(data, devices, suites[0])).toEqual({ A: suites[0].file, B: suites[1].file });
    expect(planDevices(data, devices, { A: suites[0].file, B: overlap.file }, "", false).problem).toContain("Shared test");
    const busy = { serial: "A", matrix: null, row: "x", queue: [], step: 1, startedAt: 1 };
    expect(suggestSuites({ ...data, running: busy }, devices, suites[1])).toEqual({ B: suites[1].file });
    expect(suggestSuites(data, devices, { file: "empty", scenarios: [] })).toEqual({});
  });

  it("looks up each scenario cost once when balancing", () => {
    const calls: string[] = [];
    buildAssignments(selected, suites, {}, undefined, (scenario) => calls.push(scenario));
    expect(calls).toEqual(suites[0].scenarios);
  });
});
