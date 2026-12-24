import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { Device } from "../store/types";

const reads: Device[][] = [];
const invoke = vi.hoisted(() => vi.fn());
vi.mock("../lib/tauri", () => ({ invoke }));

const { readDevices } = await import("./devices");

const device = (serial: string, state: Device["state"] = "Online") => ({ serial, state }) as Device;
const pixel = device("emulator-5554");
const phone = device("R5CT91");

beforeEach(() => {
  vi.useFakeTimers();
  reads.length = 0;
  invoke.mockReset().mockImplementation(async () => reads.shift());
});
afterEach(() => {
  vi.useRealTimers();
});

async function read(before: Device[] | undefined, ...answers: Device[][]) {
  reads.push(...answers);
  const result = readDevices(before);
  await vi.runAllTimersAsync();
  return result;
}

it("does not lose a device because of one missed adb read", async () => {
  expect(await read([pixel, phone], [phone], [pixel, phone])).toEqual([pixel, phone]);
  expect(await read([pixel], [device("emulator-5554", "Offline")], [pixel])).toEqual([pixel]);
});

it("drops a device that two reads in a row do not see", async () => {
  expect(await read([pixel, phone], [phone], [phone])).toEqual([phone]);
  expect(invoke).toHaveBeenCalledTimes(2);
});

it("reads once when nothing left", async () => {
  expect(await read([phone], [pixel, phone])).toEqual([pixel, phone]);
  expect(await read(undefined, [phone])).toEqual([phone]);
  expect(invoke).toHaveBeenCalledTimes(2);
});
