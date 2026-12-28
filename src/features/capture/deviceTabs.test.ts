import { describe, expect, it } from "vitest";
import type { DeviceSession } from "../../queries/deviceSessions";
import type { AvdInfo, Device } from "../../store/types";
import { deviceTabs, isConnected, isFrom, keepOrder, nextTarget, sameDevice, type Target } from "./deviceTabs";

const emulator = (serial: string): Device => ({ serial, state: "Online", is_emulator: true, model: "sdk gphone64" });
const phone: Device = { serial: "R5CT91", state: "Online", is_emulator: false, model: "SM S911B" };
const avd = (name: string, serial: string | null): AvdInfo => ({
  name, serial, running: serial != null, device: null, image_tag: "google_apis", abi: "arm64-v8a", api_level: 35, beholder_ready: true,
});
const session = (serial: string, device: string, patch: Partial<DeviceSession> = {}): DeviceSession => ({
  serial, device, port: 8080, package: null, started_at: 1, main: true, capturing: true, testing: false, test: null, mapping: false, ...patch,
});
const nothing: Target = { serial: null, avd: null, name: null, kind: null, chosenAt: 0 };
const pixel: Target = { serial: "emulator-5554", avd: "Pixel_9", name: "Pixel_9", kind: "emulator", chosenAt: 0 };

function tabs(patch: Partial<Parameters<typeof deviceTabs>[0]> = {}) {
  return deviceTabs({ devices: [], avds: [], sessions: [], target: nothing, booting: null, readAt: 10, ...patch });
}

describe("deviceTabs", () => {
  it("opens one tab per connected device, each with its own capture", () => {
    const out = tabs({
      devices: [emulator("emulator-5554"), phone, { ...phone, serial: "R5CT92", state: "Offline" }],
      avds: [avd("Pixel_9", "emulator-5554"), avd("Pixel_10", null)],
      sessions: [session("R5CT91", "R5CT91")],
    });
    expect(out.map((t) => [t.id, t.name, t.session?.capturing ?? false])).toEqual([
      ["Pixel_9", "Pixel 9", false],
      ["R5CT91", "SM S911B", true],
    ]);
  });

  it("keeps the tab of a capture whose device left adb", () => {
    expect(tabs({ sessions: [session("emulator-5554", "Pixel_9")] })).toMatchObject([{ id: "Pixel_9", avd: "Pixel_9", kind: "emulator" }]);
  });

  it("does not give a new emulator the capture of the one that used its port", () => {
    const out = tabs({
      devices: [emulator("emulator-5554")],
      avds: [avd("Pixel_10", "emulator-5554")],
      sessions: [session("emulator-5554", "Pixel_9")],
    });
    expect(out.map((t) => [t.id, t.session?.device ?? null])).toEqual([["Pixel_10", null], ["Pixel_9", "Pixel_9"]]);
  });

  it("does not point a closed emulator at the port another one took", () => {
    const reused = { devices: [emulator("emulator-5554")], avds: [avd("Pixel_10", "emulator-5554")] };
    const captured = tabs({ ...reused, sessions: [session("emulator-5554", "Pixel_9")], target: pixel });
    expect(captured.map((t) => [t.id, t.serial])).toEqual([["Pixel_10", "emulator-5554"], ["Pixel_9", null]]);
    expect(nextTarget(captured, pixel)).toMatchObject({ id: "Pixel_9", serial: null });
    const chosen = tabs({ ...reused, target: { ...pixel, chosenAt: 20 } });
    expect(chosen.map((t) => [t.id, t.serial])).toEqual([["Pixel_10", "emulator-5554"], ["Pixel_9", null]]);
  });

  it("shows the chosen emulator while it starts and drops it once it is closed", () => {
    expect(tabs({ target: { ...pixel, serial: null } }).map((t) => [t.id, t.serial])).toEqual([["Pixel_9", null]]);
    expect(tabs({ target: { ...pixel, chosenAt: 20 } })).toHaveLength(1);
    expect(tabs({ target: pixel })).toEqual([]);
  });

  it("shows an emulator that starts behind the chosen one, once", () => {
    const starting = { avds: [avd("Pixel_9", "emulator-5554")], target: pixel, booting: "Pixel_10" };
    const before = tabs({ ...starting, devices: [emulator("emulator-5554")] });
    expect(before.map((t) => [t.id, t.serial])).toEqual([["Pixel_9", "emulator-5554"], ["Pixel_10", null]]);
    expect(nextTarget(before, pixel)).toBeNull();
    const after = tabs({
      ...starting,
      devices: [emulator("emulator-5554"), emulator("emulator-5556")],
      avds: [avd("Pixel_9", "emulator-5554"), avd("Pixel_10", "emulator-5556")],
    });
    expect(after.map((t) => [t.id, t.serial])).toEqual([["Pixel_9", "emulator-5554"], ["Pixel_10", "emulator-5556"]]);
  });
});

it("keeps each tab in its place when adb lists the devices in another order", () => {
  const seen: string[] = [];
  const list = (...devices: Device[]) => keepOrder(tabs({ devices }), seen).map((t) => t.id);
  expect(list(emulator("emulator-5556"), phone)).toEqual(["emulator-5556", "R5CT91"]);
  expect(list(emulator("emulator-5554"), phone, emulator("emulator-5556"))).toEqual(["emulator-5556", "R5CT91", "emulator-5554"]);
  expect(list(phone, emulator("emulator-5556"))).toEqual(["emulator-5556", "R5CT91"]);
});

it("tells apart two emulators that used the same port", () => {
  const on = (name: string) => tabs({ devices: [emulator("emulator-5554")], avds: [avd(name, "emulator-5554")] })[0]!;
  expect(sameDevice(on("Pixel_9"), on("Pixel_9"))).toBe(true);
  expect(sameDevice(on("Pixel_9"), on("Pixel_10"))).toBe(false);
  expect(sameDevice(null, on("Pixel_9"))).toBe(false);
  expect(sameDevice(null, null)).toBe(true);
});

it("reaches a remembered device only while it keeps its port", () => {
  const on = (name: string, serial: string) => tabs({ devices: [emulator(serial)], avds: [avd(name, serial)], sessions: [session("emulator-5554", "Pixel_9")] });
  const remembered = on("Pixel_9", "emulator-5554")[0]!;
  expect(isConnected(on("Pixel_9", "emulator-5554"), remembered)).toBe(true);
  expect(isConnected(on("Pixel_9", "emulator-5556"), remembered)).toBe(false);
  expect(isConnected(on("Pixel_10", "emulator-5554"), remembered)).toBe(false);
  expect(isConnected([], remembered)).toBe(false);
});

it("tells the logs of an emulator from those of the next one on its port", () => {
  const [pixel9] = tabs({ devices: [emulator("emulator-5554")], avds: [avd("Pixel_9", "emulator-5554")] });
  const [unnamed] = tabs({ devices: [emulator("emulator-5554")] });
  const [r5] = tabs({ devices: [phone] });
  expect(isFrom(pixel9!, "emulator-5554", "Pixel_9")).toBe(true);
  expect(isFrom(pixel9!, "emulator-5554", null)).toBe(true);
  expect(isFrom(pixel9!, "emulator-5554", "Pixel_10")).toBe(false);
  expect(isFrom(pixel9!, "emulator-5556", "Pixel_9")).toBe(false);
  expect(isFrom(unnamed!, "emulator-5554", "Pixel_9")).toBe(true);
  expect(isFrom(r5!, phone.serial, phone.serial)).toBe(true);
});

describe("nextTarget", () => {
  const open = tabs({
    devices: [emulator("emulator-5554"), phone],
    avds: [avd("Pixel_9", "emulator-5554")],
    sessions: [session("R5CT91", "R5CT91")],
  });

  it("keeps the chosen device and learns its serial once it has started", () => {
    expect(nextTarget(open, pixel)).toBeNull();
    expect(nextTarget(open, { ...pixel, serial: null })?.serial).toBe("emulator-5554");
  });

  it("goes to the device being captured when nothing is chosen or the chosen one left", () => {
    expect(nextTarget(open, nothing)?.id).toBe("R5CT91");
    expect(nextTarget(open, { ...pixel, avd: "Gone", serial: "emulator-5560" })?.id).toBe("R5CT91");
  });

  it("keeps the chosen emulator when its name could not be read this time", () => {
    const unnamed = tabs({ devices: [phone, emulator("emulator-5554")], avds: [avd("Pixel_9", null)], target: pixel });
    expect(unnamed.map((t) => t.id)).toEqual(["R5CT91", "Pixel_9"]);
    expect(nextTarget(unnamed, pixel)).toBeNull();
  });

  it("keeps the last device when none is connected", () => {
    expect(nextTarget([], pixel)).toBeNull();
  });
});
