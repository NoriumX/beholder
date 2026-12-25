import { describe, expect, it } from "vitest";
import { directTests, scenarioMs, activeRuns, isBusyOn, pickRun, failedStep, failingRows, matchesTest, overallState, requestFailed, resultsIn, stepNumber, visibleSteps, groupTests, lastRunOf, matrixName, matrixStats, nextRowName, resultText, rowState, testLabel, testState, usedValues, valueGroups, valueName, valueSteps, variantChanges, variantValues, verdict } from "./summary";
import type { LabMatrix, LabRow, LabRun, LabRunning, LabStep, LabTestValue } from "./types";

const run = (ok: boolean, durationMs: number): LabRun => ({ ok, passed: 1, failed: ok ? 0 : 1, errored: 0, skipped: 0, startedAt: 0, durationMs });

const matrix: LabMatrix = {
  file: "matrices/oe.toml",
  test: "t.yaml",
  rows: [
    { name: "a", last: run(true, 30000) },
    { name: "b", last: run(false, 10000) },
    { name: "c", last: null },
  ],
};

describe("lab summary", () => {
  it("finds tests by folder, package, testID or variant", () => {
    const test = { path: ".argent/e2e/shop/cart.yaml", app: "com.example.shop", last: null, plan: [{ kind: "tap", id: "buy_now" }] };
    for (const term of ["shop/", "cart", "Example", " BUY_NOW ", "discount"]) {
      expect(matchesTest(test, { ...matrix, rows: [{ name: "discount", last: null }] }, term)).toBe(true);
    }
    expect(matchesTest(test, undefined, "missing")).toBe(false);
  });

  it("reports variant failures even when the standalone test passed and reruns only the failures", () => {
    const test = { path: matrix.test, last: run(true, 1) };
    const mixed = { ...matrix, rows: [...matrix.rows!, { name: "d", last: run(false, 200) }] };
    expect(overallState(test, null, mixed)).toBe("fail");
    expect(failingRows(mixed, null)).toEqual(["b", "d"]);
    const active = { matrix: mixed.file, row: "d", queue: ["b"], step: 1, startedAt: 1 };
    expect(overallState(test, active, mixed)).toBe("running");
    expect(failingRows(mixed, active)).toEqual([]);
    expect(overallState(test, null, { ...matrix, rows: matrix.rows!.slice(2) })).toBe("never");
    expect(overallState(test, null)).toBe("pass");
  });

  it("keeps the newest result of one environment for each test and variant", () => {
    const at = (environment: string, profile: string, startedAt: number) => ({ environment, profile, last: { ...run(true, 1), startedAt } });
    const item = { last: at("b", "", 9).last, results: [at("a", "", 1), at("a", "seller", 3), at("b", "", 9)] };
    const lab = { dir: "lab", problems: [], running: null, tests: [{ path: "t.yaml", ...item }, { path: "u.yaml", ...item }],
      matrices: [{ ...matrix, rows: [{ name: "a", ...item }, { name: "b", last: item.last }] }] };
    const shown = resultsIn(lab, (test) => (test === "t.yaml" ? "a" : "c"));
    expect(shown.tests.map((t) => t.last?.startedAt)).toEqual([3, undefined]);
    expect(shown.matrices[0].rows?.map((r) => r.last?.startedAt)).toEqual([3, undefined]);
  });

  it("reads row states from their last run", () => {
    expect(matrix.rows!.map((row) => rowState(matrix, row, null))).toEqual(["pass", "fail", "never"]);
  });

  it("gives a run one verdict in every view", () => {
    const passed = run(true, 1);
    const cases: [LabRun | null, string, string][] = [
      [null, "untested", "never"],
      [passed, "passed", "pass"],
      [{ ...passed, revisionMatches: false }, "stale", "never"],
      [{ ...run(false, 1), revisionMatches: false }, "stale", "fail"],
      [{ ...passed, guard: ["POST /orders"] }, "failed", "fail"],
      [{ ...passed, delivery: { verified: false } as LabRun["delivery"] }, "failed", "fail"],
      [{ ...run(false, 1), failureClass: "driver" }, "blocked", "fail"],
      [{ ...passed, passed: 0 }, "blocked", "fail"],
      [{ ...passed, skipped: 2 }, "passed", "pass"],
      [{ ...passed, skipped: 2, guard: ["POST /orders"] }, "failed", "fail"],
      [{ ...run(false, 1), failed: 0, skipped: 1 }, "blocked", "fail"],
    ];
    for (const [last, expected, state] of cases) {
      expect(verdict(last)).toBe(expected);
      expect(rowState(matrix, { name: "a", last }, null)).toBe(state);
      expect(testState({ path: "t.yaml", last }, null)).toBe(state);
    }
  });

  it("marks the running row and the rows still queued", () => {
    const running: LabRunning = { matrix: "matrices/oe.toml", row: "b", queue: ["c"], step: 3, startedAt: 0 };
    expect(matrix.rows!.map((row) => rowState(matrix, row, running))).toEqual(["pass", "running", "queued"]);
    expect(rowState(matrix, matrix.rows![1], { ...running, done: true, error: "boom" })).toBe("fail");
    expect(rowState(matrix, matrix.rows![1], { ...running, matrix: "matrices/other.toml" })).toBe("fail");
  });

  it("counts results and takes the median duration of rows that ran", () => {
    expect(matrixStats(matrix, null)).toMatchObject({ rows: 3, passing: 1, failing: 1, never: 1, medianMs: 10000 });
    expect(matrixName("matrices/shop-catalog.toml")).toBe("shop-catalog");
  });

  it("groups tests by folder and tracks a test run on its own", () => {
    const login = { path: ".argent/e2e/app/auth/login.yaml", last: run(true, 1000) };
    const tests = [login, { path: ".argent/e2e/app/auth/logout.yaml", last: null }, { path: ".argent/e2e/smoke.yaml", last: null }];
    expect(groupTests(tests).map((g) => [g.folder, g.tests.length])).toEqual([["", 1], ["app/auth", 2]]);
    const running: LabRunning = { matrix: null, test: login.path, row: login.path, queue: [login.path], step: 1, startedAt: 0 };
    expect(testState(login, running)).toBe("running");
    expect(testState(login, { ...running, done: true, stopped: true })).toBe("pass");
    expect(testState(tests[1], null)).toBe("never");
  });

  it("lists the values a variant can set and what it changes", () => {
    const value = (name: string, kind: LabTestValue["kind"], fallback = ""): LabTestValue => ({ name, kind, default: fallback, moving: false, uses: [] });
    const test = { path: "t.yaml", last: null, values: [value("category", "var", "1"), value("password", "secret"), value("Save", "text")] };
    const rows: LabRow[] = [
      { name: "a", vars: { category: "1", extra: "x", password: "no" }, last: null },
      { name: "b", vars: { category: "2" }, last: null },
      { name: "c", vars: { category: { live: "top category" } }, last: null },
    ];
    const values = variantValues(test, rows);
    expect(values.map((v) => v.name)).toEqual(["category", "extra"]);
    expect(rows.map((row) => variantChanges(row, values).map((c) => `${c.name}=${c.text}`))).toEqual([["extra=x"], ["category=2"], ["category=live: top category"]]);
    expect(usedValues(rows, "category")).toEqual(["1", "2"]);
    expect(nextRowName([{ name: "variant-4", last: null }, { name: "x", last: null }, { name: "y", last: null }])).toBe("variant-5");
  });

  it("says where a run failed, counting the steps it never reached", () => {
    const step = (index: number, kind: string, status: string) => ({ index, kind, status });
    expect(resultText(run(true, 7800))).toBe("Passed in 7.8s");
    expect(resultText({ ...run(false, 1), steps: [step(0, "launch", "pass"), step(1, "idle", "pass"), step(2, "tap", "fail"), step(3, "tap", "skip")] })).toBe("Failed at step 2 of 3");
    expect(resultText({ ...run(false, 0), steps: [step(0, "prepare", "error")] })).toBe("Failed before the first step");
  });

  it("finds the failing step and the latest run", () => {
    const failing: LabRun = { ...run(false, 1), startedAt: 5, steps: [
      { index: 0, kind: "tap", status: "pass" },
      { index: 1, kind: "await", target: "home", status: "fail" },
      { index: 2, kind: "tap", target: "later", status: "skip" },
    ] };
    expect(failedStep(failing)?.target).toBe("home");
    expect(failedStep({ ...run(false, 1), steps: [{ index: 0, kind: "tap", status: "skip" }] })).toBeNull();
    expect(failedStep(run(true, 1))).toBeNull();
    expect(failedStep({ ...run(false, 0), steps: [{ index: 0, kind: "prepare", status: "error", reason: "no captured response" }] })?.reason).toBe("no captured response");
    expect(lastRunOf(matrix.rows!.concat({ name: "d", last: failing }))).toBe(failing);
  });

  it("labels a test by its role, its steps and its last run", () => {
    const signIn = { path: "s.yaml", last: null, steps: 0 };
    expect(testLabel(signIn, null, "s.yaml").text).toBe("sign-in");
    expect(testLabel({ path: "e.yaml", last: null, steps: 0 }, null, "s.yaml").text).toBe("no steps");
    expect(testLabel({ path: "p.yaml", last: run(true, 1), steps: 4 }, null, undefined).text).toBe("passed");
    expect(testLabel({ path: "n.yaml", last: null, steps: 4 }, null, undefined).text).toBe("not run");
  });
});

describe("valueName", () => {
  it("names a value after the text it replaces and avoids names in use", () => {
    expect(valueName("txt_category_label_1", [])).toBe("category_label_1");
    expect(valueName("Browse the catalog", [])).toBe("browse_the_catalog");
    expect(valueName("123", [])).toBe("value_123");
    expect(valueName("!!", [])).toBe("value");
    expect(valueName("Client", ["client", "client_2"])).toBe("client_3");
  });
});

describe("stepNumber", () => {
  it("counts only the steps the list shows", () => {
    const steps = [0, 1, 2, 3].map((index) => ({ index, kind: index % 2 ? "idle" : "tap", status: "pass" }));
    expect(stepNumber(steps, 2)).toBe(2);
    expect(stepNumber(steps, 0)).toBe(1);
    expect(stepNumber(undefined, 6)).toBe(7);
  });
});

describe("visibleSteps", () => {
  it("preserves screen signals during idle steps without changing the report", () => {
    const steps = [
      { index: 0, kind: "launch", status: "pass", screens: ["Start"] },
      { index: 1, kind: "idle", status: "pass", screens: ["Review"] },
      { index: 2, kind: "idle", status: "pass", requests: ["GET /a 200"] },
    ];
    const [shown] = visibleSteps(steps);
    expect(shown.screens).toEqual(["Start", "Review"]);
    expect(shown.requests).toEqual(["GET /a 200"]);
    expect(steps[0].screens).toEqual(["Start"]);
  });

  it("hides waits and keeps their requests on the step before", () => {
    const steps = [
      { index: 0, kind: "tap", status: "pass", requests: ["GET /a 200"] },
      { index: 1, kind: "idle", status: "pass", requests: ["POST /b 201"] },
      { index: 2, kind: "assert", status: "pass" },
    ];
    const shown = visibleSteps(steps);
    expect(shown.map((s) => s.index)).toEqual([0, 2]);
    expect(shown[0].requests).toEqual(["GET /a 200", "POST /b 201"]);
  });

  it("keeps which mock answered a request made during a wait", () => {
    const steps: LabStep[] = [
      { index: 0, kind: "tap", status: "pass", requests: ["GET /a 200"], mocks: { "GET /a 200": "a" } },
      { index: 1, kind: "idle", status: "pass", requests: ["POST /b 201"], mocks: { "POST /b 201": "b" } },
    ];
    expect(visibleSteps(steps)[0].mocks).toEqual({ "GET /a 200": "a", "POST /b 201": "b" });
  });
});

describe("testLabel with one variant", () => {
  it("reports the variant's last run", () => {
    const last = { ok: false, passed: 1, failed: 1, errored: 0, skipped: 0, startedAt: 0, durationMs: 1 };
    const matrix = { file: "matrices/t.toml", test: "t.yaml", rows: [{ name: "default", vars: {}, last }] };
    expect(testLabel({ path: "t.yaml", last: null, steps: 3 }, null, undefined, matrix).text).toBe("failed");
  });
});

describe("requestFailed", () => {
  it("flags errors and refusals but not pending requests", () => {
    expect(requestFailed("POST /orders 403")).toBe(true);
    expect(requestFailed("GET /a connection reset")).toBe(true);
    expect(requestFailed("GET /a 200")).toBe(false);
    expect(requestFailed("POST /report/download pending")).toBe(false);
  });
});

describe("test values", () => {
  const value = (name: string, kind: LabTestValue["kind"], uses: LabTestValue["uses"] = []): LabTestValue => ({ name, kind, default: "", moving: false, uses });
  const step = (index: number, kind: string, e2eTest = "order") => ({ index, kind, e2eTest, status: "pass" });
  const ran = (steps: ReturnType<typeof step>[]) => ({ ok: true, passed: 1, failed: 0, errored: 0, skipped: 0, startedAt: 0, durationMs: 1, steps });

  it("finds the steps of a value past the steps of a nested test", () => {
    const run = ran([step(0, "launch"), step(1, "run"), step(2, "tap", "visit"), step(3, "type"), step(4, "assert")]);
    expect(valueSteps(value("client", "var", [{ step: 2, role: "typed" }, { step: 3, role: "checked" }]), run)).toEqual([3, 4]);
  });

  it("marks nothing when the test changed since the run", () => {
    const run = ran([step(0, "launch"), step(1, "tap")]);
    expect(valueSteps(value("client", "var", [{ step: 1, role: "typed" }]), run)).toEqual([]);
    expect(valueSteps(value("client", "var", [{ step: 5, role: "typed" }]), run)).toEqual([]);
    expect(valueSteps(value("client", "var", [{ step: 0, role: "typed" }]), null)).toEqual([]);
  });

  it("groups values by what the test does with them", () => {
    const values = [
      value("client", "var", [{ step: 1, role: "typed" }, { step: 2, role: "checked" }]),
      value("title", "var", [{ step: 2, role: "checked" }]),
      value("debt", "var", [{ step: 1, role: "typed" }]),
      value("password", "secret"),
      value("Save", "text", [{ step: 3, role: "picked" }]),
      value("spare", "var"),
    ];
    const row = { name: "a", vars: { debt: { live: "with debt" } }, last: null };
    expect(valueGroups(values, row).map((g) => [g.title, g.values.map((v) => v.name)])).toEqual([
      ["What the test types or picks", ["client"]],
      ["What it expects on screen", ["title"]],
      ["Looked up before each run", ["debt"]],
      ["Secrets", ["password"]],
      ["Fixed text, the same in every run", ["Save"]],
      ["Other values", ["spare"]],
    ]);
  });
});

describe("scenarioMs", () => {
  const tests = [
    { path: ".argent/e2e/cart/a.yaml", last: run(true, 60000) },
    { path: ".argent/e2e/cart/b.yaml", last: null, steps: 10 },
    { path: ".argent/e2e/cart/variants/c.yaml", last: run(true, 999000) },
    { path: ".argent/e2e/one.yaml", last: run(true, 5000) },
  ];
  const matrices: LabMatrix[] = [{ file: "matrices/cart.toml", test: ".argent/e2e/cart", rows: [{ name: "x", last: run(true, 40000) }, { name: "y", last: null }] }];

  it("uses the last duration and falls back to the number of steps", () => {
    const lab = { tests, matrices };
    expect(scenarioMs(lab, ".argent/e2e/one.yaml")).toBe(5000);
    expect(scenarioMs(lab, ".argent/e2e/cart/")).toBe(80000);
    expect(scenarioMs(lab, "matrices/cart.toml")).toBe(120000);
  });
});

describe("concurrent runs", () => {
  const base = { matrix: null, row: "r", queue: [], step: 1, startedAt: 0 };
  const lab = {
    running: { ...base, test: "a.yaml", serial: "emulator-5554" } as LabRunning,
    runs: [
      { ...base, test: "a.yaml", serial: "emulator-5554" },
      { ...base, test: "b.yaml", serial: "emulator-5556" },
      { ...base, test: "c.yaml", serial: "emulator-5558", done: true },
    ] as LabRunning[],
  };

  it("is busy only on the devices that have an active run", () => {
    expect(isBusyOn(lab, "emulator-5554")).toBe(true);
    expect(isBusyOn(lab, "emulator-5558")).toBe(false);
    expect(isBusyOn(lab, "emulator-5560")).toBe(false);
    expect(isBusyOn(lab, null)).toBe(true);
  });

  it("is busy everywhere while a queue is getting its devices ready", () => {
    const queue = { startedAt: 1, tests: [], columns: [], done: false };
    expect([isBusyOn({ running: null, runs: [], queue }, "emulator-5560"), isBusyOn({ running: null, runs: [], queue: { ...queue, done: true } }, "emulator-5560")]).toEqual([true, false]);
  });

  it("is busy everywhere while an exclusive run is active", () => {
    expect(isBusyOn({ running: null, runs: [{ ...base, serial: "emulator-5554", exclusive: true }] }, "emulator-5560")).toBe(true);
    expect(isBusyOn({ running: null, runs: [{ ...base, serial: "emulator-5554", profile: "Lab" }] }, "emulator-5560")).toBe(true);
  });

  it("picks the run that is executing the test, whatever device it is on", () => {
    expect(pickRun(lab, null, "b.yaml")?.serial).toBe("emulator-5556");
    expect(pickRun(lab, null, "z.yaml")).toBeNull();
    expect(pickRun(lab, null, "c.yaml")?.serial).toBe("emulator-5558");
    expect(activeRuns(lab)).toHaveLength(2);
  });
});

describe("directTests", () => {
  it("counts only the files directly in the folder", () => {
    const tests = [".argent/e2e/f/a.yaml", ".argent/e2e/f/sub/b.yaml", ".argent/e2e/fx/c.yaml"].map((path) => ({ path, last: null }));
    expect(directTests(tests, ".argent/e2e/f").map((t) => t.path)).toEqual([".argent/e2e/f/a.yaml"]);
  });
});
