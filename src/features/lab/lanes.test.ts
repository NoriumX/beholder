import { describe, expect, it } from "vitest";
import { rowsOf, suiteItems } from "./combos";
import { deviceColumns, deviceName, laneOf, preparing, runningLine, wantedDevices } from "./lanes";
import type { Lab, LabRun, LabRunning } from "./types";

const qa = "environments/qa.toml";
const [seller, manager] = ["profiles/seller.toml", "profiles/manager.toml"];
const columns = [{ environment: qa, profile: seller }, { environment: qa, profile: manager }];
const serials = ["emulator-5554", "emulator-5556", "emulator-5558"];
const avds = [{ name: "Pixel_8", serial: "emulator-5554" }, { name: "Pixel_9_2", serial: "emulator-5556" }, { name: "Pixel_90", serial: "emulator-5558" }];
const run = (ok: boolean, startedAt: number, device?: string) => ({ ok, passed: 1, failed: ok ? 0 : 1, errored: 0, skipped: 0, startedAt, durationMs: 5, device, steps: [] }) as LabRun;
const tests = ["a.yaml", "b.yaml", "c.yaml"];
const lab = {
  dir: "/lab", running: null, matrices: [], problems: [],
  environments: [{ file: qa, app: "dev.sample" }],
  profiles: [{ file: seller, avd: "Pixel_8" }, { file: manager, avd: "Pixel_9" }],
  suites: [{ file: "suites/s.toml", scenarios: tests }],
  tests: [
    { path: "a.yaml", last: null, results: [{ ...columns[0], last: run(true, 30, "emulator-5554") }] },
    { path: "b.yaml", last: null, results: [{ ...columns[0], last: run(false, 20, "emulator-5554") }] },
    { path: "c.yaml", last: null, results: [{ ...columns[0], last: run(false, 40, "emulator-5599") }] },
  ],
} as unknown as Lab;
const live = { runId: 1, column: columns[1], serial: "emulator-5554", matrix: null, test: "b.yaml", row: "", queue: [], step: 3, target: "visible id=total", startedAt: 100 } as LabRunning;
const rows = (data: Lab) => rowsOf(data, suiteItems(data, "suites/s.toml"), columns);

describe("the devices of the canvas", () => {
  it("pairs a profile with its own emulator and its copies, not with a similar name", () => {
    expect([...deviceColumns(lab, columns, serials, avds)]).toEqual([["emulator-5554", columns[0]], ["emulator-5556", columns[1]]]);
    expect([...deviceColumns(lab, columns, ["emulator-5558"], avds)]).toEqual([]);
  });

  it("gives a profile without an emulator the next free one", () => {
    const loose = { ...lab, profiles: [{ file: seller }, { file: manager, avd: "Pixel_8" }] };
    expect([...deviceColumns(loose, columns, serials, avds)]).toEqual([["emulator-5554", columns[1]], ["emulator-5556", columns[0]]]);
  });

  it("believes the run over the plan", () => {
    expect(deviceColumns({ ...lab, runs: [live] }, columns, serials, avds).get("emulator-5554")).toEqual(columns[1]);
    const queue = { startedAt: 1, tests: [], done: true, columns: [{ ...columns[1], serial: "emulator-5558", state: "done", total: 1 }] } as unknown as Lab["queue"];
    expect(deviceColumns({ ...lab, queue }, columns, serials, avds).get("emulator-5558")).toEqual(columns[1]);
  });

  it("shows the running devices first, then the ones of the profiles, and never an empty canvas", () => {
    expect(wantedDevices({ ...lab, runs: [{ ...live, serial: "emulator-5558" }] }, columns, serials, avds)).toEqual([{ serial: "emulator-5558", since: 99 }, { serial: "emulator-5554" }]);
    expect(wantedDevices(lab, columns, ["emulator-5558"], avds)).toEqual([{ serial: "emulator-5558" }]);
    expect(wantedDevices(lab, columns, [], avds)).toEqual([]);
  });

  it("names a device by its emulator, because a serial is only a port", () => {
    expect(deviceName("emulator-5554", avds)).toBe("Pixel 8");
    expect(deviceName("emulator-5599", avds, "Pixel 6")).toBe("Pixel 6");
  });
});

describe("what a device shows", () => {
  it("starts on its own failure and follows the test you opened", () => {
    expect(laneOf(lab, rows(lab), "emulator-5554", columns[0])).toMatchObject({ state: "failed", row: { id: "b.yaml" } });
    expect(laneOf(lab, rows(lab), "emulator-5554", columns[0], "a.yaml")).toMatchObject({ state: "passed", row: { id: "a.yaml" } });
    expect(laneOf(lab, rows(lab), "emulator-5556", columns[1])).toMatchObject({ state: "untested", run: null });
  });

  it("shows the running test, then waits for its turn", () => {
    const busy = { ...lab, runs: [live] };
    expect(laneOf(busy, rows(busy), "emulator-5554", columns[0])).toMatchObject({ state: "running", column: columns[1], row: { id: "b.yaml" }, run: null });
    const queue = { startedAt: 50, tests, done: false, columns: columns.map((c) => ({ ...c, state: "waiting", total: 3 })) } as unknown as Lab["queue"];
    const next = { ...lab, queue };
    expect(laneOf(next, rows(next), "emulator-5554", columns[0])).toMatchObject({ state: "waiting", run: null });
  });

  it("names the emulators that are starting", () => {
    const queue = { startedAt: 50, tests, columns: [{ ...columns[0], avd: "Pixel_8", state: "starting" as const, total: 3 }, { ...columns[1], avd: "Pixel_9", state: "waiting" as const, total: 3 }] };
    expect(preparing({ ...lab, queue })).toBe("Starting Pixel 8");
    expect(preparing({ ...lab, queue: { ...queue, done: true } })).toBe("Getting the devices ready");
    expect(preparing(lab)).toBe("Getting the devices ready");
  });

  it("says the step in plain words", () => {
    expect(runningLine(live)).toBe("Step 3, “total”");
    expect(runningLine({ ...live, step: 0, phase: "Booting Pixel_8" })).toBe("Booting Pixel_8");
  });
});
