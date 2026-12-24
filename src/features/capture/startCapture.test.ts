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

const { startCapture, stopCapture } = await import("./startCapture");
const { useTraffic } = await import("../../store/traffic");
const { queryClient } = await import("../../lib/query");
const { deviceSessionsKey } = await import("../../queries/deviceSessions");

beforeEach(() => {
  calls.length = 0;
  failCommand = null;
  queryClient.setQueryData(deviceSessionsKey, []);
  useTraffic.setState({ targetSerial: null, targetKind: null, targetPackage: null });
});

describe("startCapture", () => {
  it("sends the chosen app for the phone target", async () => {
    useTraffic.getState().setTarget("R5CT91", "S23", "device");
    useTraffic.getState().setTargetPackage("com.x.app");
    expect(await startCapture("R5CT91")).toBe(4321);
    expect(calls[0]?.args.package).toBe("com.x.app");
  });

  it("sends no app for another serial", async () => {
    useTraffic.getState().setTarget("R5CT91", "S23", "device");
    useTraffic.getState().setTargetPackage("com.x.app");
    await startCapture("OTHER", "capture_restart");
    expect(calls[0]?.command).toBe("capture_restart");
    expect(calls[0]?.args.package).toBeNull();
  });

  it("forgets the chosen app when the target changes", () => {
    useTraffic.getState().setTarget("R5CT91", "S23", "device");
    useTraffic.getState().setTargetPackage("com.x.app");
    useTraffic.getState().setTarget("R5CT91", "S23", "device");
    expect(useTraffic.getState().targetPackage).toBe("com.x.app");
    useTraffic.getState().setTarget("emulator-5554", "A", "emulator");
    expect(useTraffic.getState().targetPackage).toBeNull();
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
