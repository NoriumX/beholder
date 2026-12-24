import { afterEach, describe, expect, it } from "vitest";
import { browserLab, demoLab, demoQueue, stopDemo } from "./browser";
import type { Lab } from "./types";

const test = ".argent/e2e/shop/checkout/apply-discount.yaml";
const base = {
  dir: "lab", running: null, matrices: [], problems: [], runs: [], environments: [{ file: "environments/shop-qa-mx.toml", app: "dev.sample" }],
  suites: [{ file: "suites/checkout.toml", scenarios: [test] }],
  tests: [{ path: test, last: { ok: true, startedAt: 1, durationMs: 1, steps: [] } }],
} as unknown as Lab;
const columns = [{ environment: "environments/shop-qa-mx.toml", profile: "profiles/preseller-mx.toml" }, { environment: "environments/shop-qa-mx.toml", profile: "profiles/manager-mx.toml" }];

afterEach(stopDemo);

describe("the Lab sample data", () => {
  it("runs every column of a suite and finishes on its own", () => {
    browserLab("lab_run_columns", { tests: ["suites/checkout.toml"], columns }, base);
    const started = demoQueue();
    expect(started.runs.map((r) => [r.test, r.column?.profile, r.done])).toEqual([[test, columns[0].profile, false], [test, columns[1].profile, false]]);
    const later = demoLab(base, Date.now() + 60_000);
    expect(later.queue?.done).toBe(true);
    expect(later.tests[0].results?.map((r) => [r.profile, r.last?.ok])).toEqual([["", false], [columns[0].profile, true], [columns[1].profile, false]]);
  });

  it("saves, refuses to overwrite and deletes", () => {
    const value = { tests: ["suites/checkout.toml"] };
    expect(browserLab("lab_save_file", { kind: "plans", file: "nightly", value, create: true }, base)).toBe("plans/nightly.toml");
    expect(() => browserLab("lab_save_file", { kind: "plans", file: "nightly", value, create: true }, base)).toThrow("already exists");
    browserLab("lab_delete_file", { kind: "plans", file: "plans/nightly.toml" }, base);
    expect(demoLab(base).plans?.map((p) => p.file)).toEqual(["plans/before-a-release.toml"]);
  });
});
