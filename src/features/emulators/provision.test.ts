import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "../../lib/tauri";
import { clearBatch, emulatorNames, provision, useEmulatorBatch } from "./provision";

vi.mock("../../lib/tauri", () => ({ invoke: vi.fn() }));

const call = vi.mocked(invoke);
const image = { pkg: "system-images;android-36;default;arm64-v8a", installed: true, api: 36, abi: "arm64-v8a", tag: "default" };
const create = { image, profile: "pixel_7" };

beforeEach(() => {
  clearBatch();
  call.mockReset().mockImplementation(async (cmd, args) => cmd === "resolve_serial_for_avd" ? `serial-${args?.name}` : undefined);
});

describe("emulator provisioning", () => {
  it("previews unique names without changing a single explicit name", () => {
    expect(emulatorNames(" Lab ", 3, ["LAB_1", "Lab_3"])).toEqual(["Lab_2", "Lab_4", "Lab_5"]);
    expect(emulatorNames("Lab", 1, ["Lab"])).toEqual(["Lab"]);
    for (const count of [0, 1.5, 5]) expect(emulatorNames("Lab", count, [])).toEqual([]);
    for (const name of ["", ".hidden", "-f", "Lab/1", "My Lab"]) expect(emulatorNames(name, 2, [])).toEqual([]);
  });

  it("downloads once and keeps at most two jobs in flight through Android boot", async () => {
    let unblock!: () => void;
    const waiting = new Promise<void>((resolve) => { unblock = resolve; });
    call.mockImplementation(async (cmd, args) => {
      if (cmd === "emulator_launch_slots") return 2;
      if (cmd === "resolve_serial_for_avd") return `serial-${args?.name}`;
      if (cmd === "wait_booted") await waiting;
    });
    const ready = provision({ names: ["A", "B", "C"], create: { ...create, image: { ...image, installed: false } } });
    await vi.waitFor(() => expect(call.mock.calls.filter(([cmd]) => cmd === "wait_booted")).toHaveLength(2));
    expect(call.mock.calls.slice(0, 4).map(([cmd]) => cmd)).toEqual(["install_image", "emulator_launch_slots", "create_avd", "create_avd"]);
    expect(useEmulatorBatch.getState().jobs.map((job) => job.phase)).toEqual(["Booting", "Booting", "Queued"]);
    expect(await provision({ names: ["D"], create })).toEqual([]);
    unblock();
    expect(await ready).toEqual(["serial-A", "serial-B", "serial-C"]);
    expect(call.mock.calls.filter(([cmd]) => cmd === "install_image")).toHaveLength(1);
  });

  it("checks capacity once per batch and boots one at a time on limited hosts", async () => {
    call.mockResolvedValueOnce(1);
    expect(await provision({ names: ["A", "B"] })).toEqual(["serial-A", "serial-B"]);
    expect(call.mock.calls.map(([cmd]) => cmd)).toEqual([
      "emulator_launch_slots", "launch_avd", "resolve_serial_for_avd", "wait_booted",
      "launch_avd", "resolve_serial_for_avd", "wait_booted",
    ]);
  });

  it("keeps successes and the original error without launching a failed creation", async () => {
    call.mockResolvedValueOnce(2).mockRejectedValueOnce(new Error("avdmanager: already exists"));
    expect(await provision({ names: ["A", "B"], create })).toEqual(["serial-B"]);
    expect(useEmulatorBatch.getState().jobs[0]).toMatchObject({ phase: "Failed", error: "avdmanager: already exists" });
    expect(call).not.toHaveBeenCalledWith("launch_avd", { name: "A" });
  });

  it("does not start any jobs on a failed download", async () => {
    call.mockRejectedValueOnce(new Error("SDK unavailable"));
    expect(await provision({ names: ["A", "B"], create: { ...create, image: { ...image, installed: false } } })).toEqual([]);
    expect(call).toHaveBeenCalledTimes(1);
    expect(useEmulatorBatch.getState()).toMatchObject({ error: "SDK unavailable", busy: false, jobs: [] });
  });

  it("hands single capture setup to onboarding and reuses stopped emulators without creating", async () => {
    const onboard = vi.fn();
    await provision({ names: ["A"], create, onboard });
    expect(onboard).toHaveBeenCalledWith("A");
    expect(call.mock.calls.map(([cmd]) => cmd)).toEqual(["create_avd", "launch_avd"]);
    call.mockClear();
    expect(await provision({ names: ["A"] })).toEqual(["serial-A"]);
    expect(call.mock.calls.map(([cmd]) => cmd)).toEqual(["launch_avd", "resolve_serial_for_avd", "wait_booted"]);
  });
});
