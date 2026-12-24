import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "../lib/tauri";
import type { Lab } from "../features/lab/types";
import { readLab, stopTarget } from "./lab";

vi.mock("../lib/tauri", () => ({ invoke: vi.fn() }));

const call = vi.mocked(invoke);
const running = { matrix: null, serial: "emulator-5554", row: "first", step: 1, startedAt: 1, queue: [], results: [] };
const lab: Lab = { dir: "lab", tests: [], matrices: [], problems: [], running, runs: [running] };

beforeEach(() => call.mockReset());

describe("Lab refresh", () => {
  it("only requests in-memory progress during an ongoing scenario", async () => {
    const next = { ...running, step: 2 };
    call.mockResolvedValueOnce({ dir: "lab", running: next, runs: [next] });
    const updated = await readLab(lab);
    expect(call.mock.calls).toEqual([["lab_progress"]]);
    expect(updated?.running?.step).toBe(2);
    expect(updated?.tests).toBe(lab.tests);
  });

  it.each([
    { ...lab, runs: [] },
    { ...lab, runs: [{ ...running, done: true }] },
    { ...lab, runs: [{ ...running, startedAt: 2 }] },
    { ...lab, runs: [{ ...running, results: [{ ok: true }] }] },
    { ...lab, dir: "other" },
    null,
  ])("reloads the catalog when the run set, results or folder changes", async (progress) => {
    call.mockResolvedValueOnce(progress).mockResolvedValueOnce(lab);
    expect(await readLab(lab)).toBe(lab);
    expect(call.mock.calls).toEqual([["lab_progress"], ["lab_read"]]);
  });

  it("keeps following a queue between two waves of emulators", async () => {
    const column = { environment: "environments/qa.toml", profile: "", total: 2 };
    const queue = { startedAt: 5, tests: ["a.yaml"], columns: [{ ...column, state: "starting" as const }] };
    const waiting: Lab = { ...lab, running: null, runs: [], queue };
    call.mockResolvedValueOnce({ dir: "lab", running: null, runs: [], queue });
    expect((await readLab(waiting))?.tests).toBe(lab.tests);
    const moved = { ...queue, columns: [{ ...column, state: "done" as const }] };
    call.mockResolvedValueOnce({ dir: "lab", running: null, runs: [], queue: moved }).mockResolvedValueOnce(lab);
    expect(await readLab(waiting)).toBe(lab);
    expect(call.mock.calls).toEqual([["lab_progress"], ["lab_progress"], ["lab_read"]]);
  });

  it("reads the folder directly on first load or with no active runs", async () => {
    await readLab();
    await readLab({ ...lab, running: null, runs: [] });
    expect(call.mock.calls).toEqual([["lab_read"], ["lab_read"]]);
  });
});

describe("Stop a Lab run", () => {
  it("targets the same run before and after the emulator connects", () => {
    const boot = { ...running, serial: "", device: "", runId: 17 };
    expect(stopTarget(boot)).toEqual({ runId: 17 });
    expect(stopTarget({ ...boot, device: "emulator-5556", startedAt: 5 })).toEqual(stopTarget(boot));
  });

  it("never turns a missing serial into Stop all", () => {
    expect(stopTarget(running)).toEqual({ serial: running.serial });
    expect(stopTarget({ ...running, serial: "" })).toBeNull();
  });
});
