import { describe, expect, it } from "vitest";
import { columnsOf, columnTitle, environmentHint, expected, explain, fileName, happened, joined, OTHER, progress, rowsOf, runTests, samePick, savedPick, stepLine, suiteChoices, suiteItems, validPick, withTests } from "./combos";
import { resultText } from "./summary";
import type { Lab, LabRun, LabStep } from "./types";

const qa = "environments/shop-qa.toml";
const clean = "environments/shop-clean.toml";
const seller = "profiles/seller-mx.toml";
const manager = "profiles/manager-mx.toml";
const cart = ".argent/e2e/checkout/add-to-cart.yaml";
const pay = ".argent/e2e/checkout/pay-order.yaml";
const loose = ".argent/e2e/open-app.yaml";
const signIn = ".argent/e2e/auth/sign-in.yaml";

const step = (index: number, more: Partial<LabStep> = {}): LabStep => ({ index, kind: "tap", target: `id=btn_${index}`, status: "pass", ...more });
const run = (more: Partial<LabRun> = {}): LabRun => ({ ok: true, passed: 2, failed: 0, errored: 0, skipped: 0, startedAt: 100, durationMs: 1000, ...more });
const bad = (more: Partial<LabRun> = {}) => run({ ok: false, failed: 1, ...more });
const on = (environment: string, profile: string, last: LabRun) => ({ environment, profile, last });
const library = (last: LabRun) => ({ last, results: [on(qa, "", last)] });

const lab: Lab = {
  dir: "lab", problems: [], running: null, runs: [], queue: null,
  tests: [{ path: cart, ...library(run()) }, { path: pay, last: null }, { path: loose, last: null }, { path: signIn, last: null }],
  matrices: [{ file: "matrices/sizes.toml", test: loose, rows: [{ name: "small", ...library(run()) }, { name: "big-one", ...library(bad()) }] }],
  suites: [{ file: "suites/checkout.toml", scenarios: [".argent/e2e/checkout"] }],
  environments: [{ file: qa, app: "shop", sign_in: signIn }, { file: clean, app: "shop" }],
  profiles: [{ file: seller }, { file: manager }],
};
const both = columnsOf({ tests: [], environments: [qa], profiles: [seller, manager] });
const alone = columnsOf({ tests: [], environments: [qa], profiles: [] });
const rows = (changed: Partial<Lab>, columns = both, suite = "suites/checkout.toml") => rowsOf({ ...lab, ...changed }, suiteItems({ ...lab, ...changed }, suite), columns);

describe("choosing what to run", () => {
  it("opens a suite folder into its tests", () => {
    expect(suiteItems(lab, "suites/checkout.toml").map((i) => i.title)).toEqual(["Add to cart", "Pay order"]);
  });

  it("offers what no suite holds, without sign-in tests or tests that need variants", () => {
    expect(suiteChoices(lab)).toEqual(["suites/checkout.toml", OTHER]);
    expect(runTests(lab, [OTHER, "suites/checkout.toml"])).toEqual(["matrices/sizes.toml", "suites/checkout.toml"]);
  });

  it("forgets files that were deleted", () => {
    const pick = { tests: ["suites/gone.toml", OTHER], environments: [qa, "environments/gone.toml"], profiles: [seller] };
    expect(validPick(lab, pick)).toEqual({ tests: [OTHER], environments: [qa], profiles: [seller] });
    expect(samePick(pick, { ...pick, tests: [OTHER, "suites/gone.toml"] })).toBe(true);
    expect(samePick(pick, { ...pick, profiles: [] })).toBe(false);
  });

  it("crosses environments with profiles, or uses the environment alone", () => {
    expect(columnsOf({ tests: [], environments: [qa, clean], profiles: [seller, manager] })).toHaveLength(4);
    expect(alone).toEqual([{ environment: qa, profile: "" }]);
    expect([columnTitle(lab, both[0]), columnTitle(lab, alone[0])]).toEqual(["Shop QA, Seller MX", "Shop QA"]);
  });

  it("follows the environment a suite was made for until you choose another", () => {
    const suites = [{ file: "suites/a.toml", scenarios: [], environment: qa }, { file: "suites/b.toml", scenarios: [], environment: clean }];
    const pick = withTests({ ...lab, suites }, { tests: [], environments: [], profiles: [] }, ["suites/a.toml"]);
    expect(pick.environments).toEqual([qa]);
    expect(withTests({ ...lab, suites }, pick, ["suites/b.toml"]).environments).toEqual([clean]);
    const both = withTests({ ...lab, suites }, pick, ["suites/a.toml", "suites/b.toml"]);
    expect(both.environments).toEqual([qa]);
    expect(withTests({ ...lab, suites }, both, ["suites/b.toml"]).environments).toEqual([clean]);
    expect(withTests({ ...lab, suites }, { ...pick, environments: [clean] }, ["suites/a.toml", OTHER]).environments).toEqual([clean]);
  });

  it("says everything that answers the app in an environment", () => {
    const hint = (more: object) => environmentHint({ file: qa, app: "shop", ...more }).split(", ")[1];
    expect([hint({}), hint({ routes: ["a"] }), hint({ routes: ["a"], mocks: "Late" })]).toEqual(["real server", "local service", "mocks “Late” and local service"]);
  });

  it("turns a name into a file name", () => {
    expect([fileName(" Preventa México 2 "), fileName("---"), joined(["A", "B", "C"])]).toEqual(["preventa-mexico-2", "", "A, B and C"]);
  });
});

describe("results per environment and profile", () => {
  it("never shows the result of one profile under another", () => {
    const tests = [{ path: cart, last: run(), results: [on(qa, seller, run())] }, ...lab.tests.slice(1)];
    expect(rows({ tests })[0].cells.map((c) => c.state)).toEqual(["passed", "untested"]);
    expect(rows({ tests })[0].state).toBe("untested");
    expect(rows({ tests }, alone)[0].state).toBe("untested");
  });

  it("shows a run from the Library only in its own environment", () => {
    const other = columnsOf({ tests: [], environments: [qa, clean], profiles: [] });
    expect(rows({}, other)[0].cells.map((c) => c.state)).toEqual(["passed", "untested"]);
    expect(rows({})[0].cells.map((c) => c.state)).toEqual(["untested", "untested"]);
    expect(rows({ tests: [{ path: cart, last: run() }, ...lab.tests.slice(1)] }, alone)[0].state).toBe("untested");
    const runs = [{ environment: clean, matrix: null, test: cart, row: cart, queue: [], step: 1, startedAt: 60 }];
    expect(rows({ runs }, other)[0].cells.map((c) => c.state)).toEqual(["passed", "running"]);
  });

  it("does not call a stopped test failed after its file changes", () => {
    const stopped = run({ ok: false, passed: 0, skipped: 1, revisionMatches: false, steps: [step(0, { kind: "interrupted", status: "skip", reason: "Stopped by user" })] });
    const [row] = rows({ tests: [{ path: cart, last: stopped, results: [on(qa, seller, stopped)] }, ...lab.tests.slice(1)] }, [both[0]]);
    expect([row.state, happened(row)]).toEqual(["blocked", "Stopped before it finished"]);
  });

  it("says what a saved combination lost", () => {
    const plan = { file: "plans/release.toml", tests: ["suites/checkout.toml"], environments: [qa], profiles: ["profiles/gone.toml"] };
    expect(savedPick(lab, plan)).toEqual({ pick: { tests: plan.tests, environments: [qa], profiles: [] }, gone: ["Gone"] });
  });

  it("does not keep an old pass when the device could not start this time", () => {
    const error = "Pixel_8 closed while it was starting: no space";
    const tests = [{ path: cart, last: null, results: [on(qa, seller, run({ startedAt: 10 })), on(qa, manager, run({ startedAt: 60 }))] }];
    const queue = { startedAt: 50, tests: [cart], done: true, columns: both.map((c) => ({ ...c, state: "done" as const, total: 1, error })) };
    const cells = (changed: Partial<NonNullable<Lab["queue"]>>) => rows({ tests, queue: { ...queue, ...changed } })[0].cells;
    const [missed, ran] = cells({});
    expect([missed.state, explain(missed.run!).line, ran.state]).toEqual(["blocked", `Could not start: ${error}`, "passed"]);
    expect(cells({ tests: [pay] })[0].state).toBe("passed");
    const columns = both.map((c) => ({ ...c, state: "waiting" as const, total: 1 }));
    expect(cells({ columns, error: "No emulator is running" }).map((c) => c.state)).toEqual(["blocked", "passed"]);
    expect(cells({ columns, stopped: true })[0].state).toBe("passed");
  });

  it("shows the name you gave to an environment or a profile", () => {
    const renamed = { ...lab, environments: [{ file: qa, app: "shop", name: "Shop without stock" }, lab.environments![1]], profiles: [{ file: seller, name: "Ana" }] };
    expect([columnTitle(renamed, both[0]), columnTitle(renamed, both[1])]).toEqual(["Shop without stock, Ana", "Shop without stock, Manager MX"]);
  });

  it("names the variant that failed", () => {
    const [row] = rows({}, alone, OTHER);
    expect([row.state, row.cells[0].variant, happened(row)]).toEqual(["failed", "big-one", "Big one: Failed"]);
  });

  it("follows a queue: done, running and waiting", () => {
    const queue = { startedAt: 50, tests: ["suites/checkout.toml"], columns: [
      { ...both[0], state: "running" as const, total: 2 }, { ...both[1], state: "waiting" as const, total: 2 },
    ] };
    const active = { column: both[0], matrix: null, test: pay, row: pay, queue: [], step: 1, startedAt: 60, total: 2, results: [{ scenario: cart, row: cart, ok: true, error: null }] };
    const tests = [{ path: cart, last: run(), results: [on(qa, seller, run()), on(qa, manager, run({ startedAt: 20 }))] }, ...lab.tests.slice(1)];
    const live = { tests, queue, runs: [active] };
    expect(rows(live).map((r) => r.cells.map((c) => c.state))).toEqual([["passed", "waiting"], ["running", "waiting"]]);
    expect(progress({ ...lab, ...live })).toEqual({ done: 1, total: 4 });
    expect(progress({ ...lab, queue: { ...queue, done: true } })).toBeNull();
  });
});

describe("what happened", () => {
  const reason = (kind: string, target: string, text: string) => explain(bad({ steps: [step(1, { kind, target, status: "fail", reason: text })] })).line;

  it("says it in plain words", () => {
    expect(reason("await", "visible id=btn_pay", 'no element matched selector id="btn_pay"')).toBe("“btn_pay” never appeared");
    expect(reason("assert", "hidden id=spinner", 'an element matching id="spinner" was still visible')).toBe("“spinner” stayed on the screen");
    expect(reason("assert", 'id=title equals "Paid"', 'element matched id="title" but its text was "Failed" (wanted to equal "Paid")')).toBe("Showed “Failed” instead of “Paid”");
    expect(reason("prepare", "before the test", "no data")).toBe("Could not start: no data");
    expect(explain(bad({ guard: ["POST /orders"] })).line).toBe("Blocked POST /orders");
  });

  it("says when the app could not sign in, and what the sign-in was waiting for", () => {
    const run = bad({ signIn: ".argent/e2e/sign-in.yaml", failureClass: "setup", steps: [step(1, { kind: "await", target: "visible id=home", status: "fail", reason: "no element matched id=home" })] });
    expect(explain(run).line).toBe("Could not sign in: “home” never appeared");
    expect(resultText(run)).toBe("Sign-in failed at step 1 of 1");
  });

  it("points at the last request that failed before the problem, and its mock", () => {
    const steps = [
      step(1, { requests: ["GET /cart 200", "POST /pay 500"], mocks: { "POST /pay 500": "m1" } }),
      step(2, { kind: "await", status: "fail", reason: "no element matched x" }),
      step(3, { requests: ["GET /later 404"] }),
    ];
    expect(explain(bad({ steps })).request).toEqual({ line: "POST /pay 500", mock: "m1" });
    expect(explain(bad({ steps: steps.slice(1) })).request).toBeNull();
  });

  it("takes the expected screen from a run that passed", () => {
    const wrong = bad({ steps: [step(4, { status: "fail" })] });
    const right = run({ steps: [step(2, { shot: "/a.png" }), step(5, { shot: "/b.png" }), step(9, { shot: "/c.png" })] });
    const [row] = rows({ tests: [{ path: cart, last: wrong, results: [on(qa, seller, wrong), on(qa, manager, right)] }, ...lab.tests.slice(1)] });
    expect(expected(row, wrong, wrong.steps![0])?.path).toBe("/b.png");
    expect(expected({ ...row, holders: [{ last: wrong }] }, wrong, wrong.steps![0])).toBeUndefined();
    expect(expected(row, { ...wrong, signIn }, wrong.steps![0])).toBeUndefined();
  });

  it("reads the steps as actions", () => {
    expect([step(1), step(2, { kind: "assert", target: "hidden id=spinner" }), step(3, { kind: "tool", tool: "gesture-swipe", target: undefined }), step(4, { kind: "launch", target: undefined })].map(stepLine))
      .toEqual(["Tap “btn_1”", "Check “spinner” is gone", "Gesture swipe", "Open the app"]);
  });
});
