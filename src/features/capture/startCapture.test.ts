import { beforeEach, describe, expect, it, vi } from "vitest";
import type { DeviceSession } from "../../queries/deviceSessions";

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

const { captureOpened, captureTab, openEmulator, restartTab, startCapture, stopCapture, stopTab } = await import("./startCapture");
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

describe("a captured emulator that is no longer on its port", () => {
  const session = { serial: "emulator-5554" } as DeviceSession;

  it("stops the capture where it was opened and frees the device from its proxy", async () => {
    await stopTab({ serial: "emulator-5556", session });
    expect(calls).toEqual([
      { command: "capture_stop", args: { serial: "emulator-5554" } },
      { command: "clear_stale_proxies", args: undefined },
    ]);
  });

  it("restarts on the port the emulator uses now", async () => {
    await restartTab({ serial: "emulator-5556", session });
    expect(calls.map((c) => [c.command, c.args?.serial])).toEqual([
      ["capture_stop", "emulator-5554"],
      ["clear_stale_proxies", undefined],
      ["capture_start", "emulator-5556"],
    ]);
    calls.length = 0;
    await restartTab({ serial: "emulator-5554", session });
    expect(calls.map((c) => c.command)).toEqual(["capture_restart"]);
  });

  it("lets go of a closed emulator once its capture ends", async () => {
    useTraffic.getState().setTarget(null, "Pixel_9", "emulator");
    await stopTab({ serial: null, session });
    expect(calls.map((c) => c.command)).toEqual(["capture_stop"]);
    expect(useTraffic.getState().targetAvd).toBeNull();
  });
});

describe("opening an emulator", () => {
  const running = (serial: string, device: string) =>
    queryClient.setQueryData(deviceSessionsKey, [{ serial, device, capturing: true } as DeviceSession]);
  const target = () => [useTraffic.getState().targetSerial, useTraffic.getState().targetAvd];

  beforeEach(() => {
    useTraffic.getState().setOnboarding(null);
    useTraffic.getState().setTarget("emulator-5554", "Pixel_9", "emulator");
    useTraffic.getState().setAllDevices(true);
  });

  it("chooses and captures it when nothing else is being captured", async () => {
    openEmulator("Pixel_10", false);
    expect(target()).toEqual([null, "Pixel_10"]);
    expect(useTraffic.getState().allDevices).toBe(false);
    expect(await captureOpened("emulator-5556", "Pixel_10")).toBe(4321);
  });

  it("leaves the chosen device and its capture alone while another one is captured", async () => {
    running("emulator-5554", "Pixel_9");
    openEmulator("Pixel_10", false);
    expect(target()).toEqual(["emulator-5554", "Pixel_9"]);
    expect(useTraffic.getState().allDevices).toBe(true);
    expect(useTraffic.getState().onboarding).toEqual({ avdName: "Pixel_10", createdNew: false });
    expect(await captureOpened("emulator-5556", "Pixel_10")).toBeNull();
    expect(calls).toEqual([]);
  });

  it("does not count the capture it had before it was closed", async () => {
    running("emulator-5554", "Pixel_10");
    openEmulator("Pixel_10", false);
    expect(target()).toEqual([null, "Pixel_10"]);
    expect(await captureOpened("emulator-5556", "Pixel_10")).toBe(4321);
  });
});
