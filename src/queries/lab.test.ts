import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "../lib/tauri";
import type { Lab } from "../features/lab/types";
import { readLab } from "./lab";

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

  it("reads the folder directly on first load or with no active runs", async () => {
    await readLab();
    await readLab({ ...lab, running: null, runs: [] });
    expect(call.mock.calls).toEqual([["lab_read"], ["lab_read"]]);
  });
});
