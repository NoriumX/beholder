import { beforeEach, describe, expect, it, vi } from "vitest";

const calls: { command: string; args: Record<string, unknown> }[] = [];
let failCommand: string | null = null;
vi.mock("../../lib/tauri", () => ({
  invoke: (command: string, args: Record<string, unknown>) => {
    calls.push({ command, args });
    if (command === failCommand) return Promise.reject(new Error("adb offline"));
    return Promise.resolve(4321);
  },
}));

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {}, removeItem: () => {} });

const { captureTab, startCapture, stopCapture } = await import("./startCapture");
const { useTraffic } = await import("../../store/traffic");
const { useDeviceWizard } = await import("../devices/store");
const { queryClient } = await import("../../lib/query");
const { deviceSessionsKey } = await import("../../queries/deviceSessions");

beforeEach(() => {
  calls.length = 0;
  failCommand = null;
  queryClient.setQueryData(deviceSessionsKey, []);
  useTraffic.setState({ packages: {} });
});

describe("startCapture", () => {
  it("sends the app chosen for that phone and none for another device", async () => {
    useTraffic.getState().setPackage("R5CT91", "com.x.app");
    expect(await startCapture("R5CT91")).toBe(4321);
    await startCapture("OTHER", "capture_restart");
    expect(calls.map((c) => [c.command, c.args.package])).toEqual([
      ["capture_start", "com.x.app"],
      ["capture_restart", null],
    ]);
  });

  it("keeps the chosen app of a phone while another device is selected", () => {
    useTraffic.getState().setPackage("R5CT91", "com.x.app");
    useTraffic.getState().setTarget("emulator-5554", "A", "emulator");
    expect(useTraffic.getState().packages).toEqual({ R5CT91: "com.x.app" });
    useTraffic.getState().setPackage("R5CT91", null);
    expect(useTraffic.getState().packages).toEqual({});
  });
});

describe("captureTab", () => {
  it("shows the setup of a phone before its first capture and captures from then on", async () => {
    const phone = { serial: "R5CT99", kind: "device" as const };
    await captureTab(phone);
    expect(calls).toEqual([]);
    expect(useDeviceWizard.getState().serial).toBe("R5CT99");
    useDeviceWizard.getState().close();
    await captureTab(phone);
    expect(calls[0]?.command).toBe("capture_start");
    expect(useDeviceWizard.getState().serial).toBeNull();
  });

  it("captures an emulator right away", async () => {
    await captureTab({ serial: "emulator-5554", kind: "emulator" });
    expect(calls[0]?.command).toBe("capture_start");
  });
});

describe("the list of sessions", () => {
  const stale = () => queryClient.getQueryState(deviceSessionsKey)?.isInvalidated;

  it("is read again after a capture stops, and only that device stops", async () => {
    await stopCapture("R5CT91");
    expect(calls[0]).toEqual({ command: "capture_stop", args: { serial: "R5CT91" } });
    expect(stale()).toBe(true);
  });

  it("is read again when the stop fails, and the error is not hidden", async () => {
    failCommand = "capture_stop";
    await expect(stopCapture("R5CT91")).rejects.toThrow("adb offline");
    expect(stale()).toBe(true);
  });
});
