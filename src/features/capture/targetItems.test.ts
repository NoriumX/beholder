import { describe, expect, it } from "vitest";
import type { AvdInfo, Device } from "../../store/types";
import { buildTargetItems, type TargetItemsInput } from "./targetItems";

const avd = (name: string, running: boolean): AvdInfo => ({
  name,
  device: null,
  image_tag: "google_apis",
  abi: "arm64-v8a",
  api_level: 35,
  beholder_ready: true,
  running,
  serial: running ? "emulator-5554" : null,
});

const phone = (patch: Partial<Device> = {}): Device => ({
  serial: "R5CT91",
  state: "Online",
  is_emulator: false,
  model: "SM S911B",
  ...patch,
});

function build(patch: Partial<TargetItemsInput> = {}) {
  const picked: string[] = [];
  const items = buildTargetItems({
    avds: [],
    devices: [],
    targetSerial: null,
    adbError: null,
    onOpenAvd: (a) => picked.push(`avd:${a.name}`),
    onCreate: () => picked.push("create"),
    onSetup: (serial) => picked.push(`setup:${serial}`),
    ...patch,
  });
  return { items, picked };
}

const labels = (patch: Partial<TargetItemsInput>) => build(patch).items.map((i) => i.label);

describe("buildTargetItems", () => {
  it("offers only the emulators that are not open, because the open ones are tabs", () => {
    const { items, picked } = build({ avds: [avd("Pixel_9", true), avd("Pixel_10_QA", false)], devices: [phone()] });
    expect(items.map((i) => i.label)).toEqual(["Pixel 10 QA · API 35", "Create emulator"]);
    items[0]?.onSelect();
    expect(picked).toEqual(["avd:Pixel_10_QA"]);
  });

  it("says why a phone has no tab", () => {
    const { items } = build({
      devices: [phone({ state: "Unauthorized", model: null }), phone({ serial: "R5CT92", state: "Offline" })],
    });
    expect(items.map((i) => [i.label, Boolean(i.disabled)])).toEqual([
      ["R5CT91 · accept the USB debugging prompt on the phone", true],
      ["SM S911B · offline, reconnect the cable", true],
      ["Create emulator", false],
    ]);
  });

  it("offers setup only for the chosen phone", () => {
    const { items, picked } = build({ devices: [phone()], targetSerial: "R5CT91" });
    items.find((i) => i.label === "Set up SM S911B")?.onSelect();
    expect(picked).toEqual(["setup:R5CT91"]);
    expect(labels({ devices: [phone()] })).toEqual(["Create emulator"]);
  });

  it("shows the adb error instead of targets", () => {
    expect(labels({ adbError: "adb not found", devices: [phone()] })).toEqual([
      "adb not found",
      "Create emulator",
    ]);
  });
});
