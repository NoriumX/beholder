import { describe, expect, it } from "vitest";
import { buildAssignments } from "./parallel";
import type { LabSuite } from "./types";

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
