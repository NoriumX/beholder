import { expect, it, vi } from "vitest";
import { inspect, preview } from "./preview.mjs";
import { sharedCheckout } from "./shared.mjs";

const env = { ADB_SERVER_SOCKET: "tcp:127.0.0.1:41234", ANDROID_ADB_SERVER_PORT: "41234" };
const left = "emulator-5600", right = "emulator-5602";
const config = {
  port: 41234, devices: { [left]: "First", [right]: "Second" }, transports: { [left]: "5", [right]: "6" },
  instances: { [left]: "12345678-1234-4123-8123-123456789abc", [right]: "12345678-1234-4123-8123-123456789def" },
};

function privateAdb() {
  const mappings = new Map();
  const run = vi.fn(async (flag, id, cmd, action, key, value) => {
    if (flag === "devices") return "List of devices attached\nemulator-5600 device transport_id:5\nemulator-5602 device transport_id:6";
    if (flag === "-s" && cmd === "emu") return (key === "name" ? config.devices[id] : config.instances[id]) + "\nOK";
    if (flag !== "-t" || !["5", "6"].includes(id)) throw new Error();
    if (cmd === "get-serialno") return id === "5" ? left : right;
    if (cmd !== "reverse") throw new Error();
    if (action === "--no-rebind") mappings.set(key, value);
    else if (action === "--remove") mappings.delete(key);
    else if (action === "--list") return Array.from(mappings, ([k, v]) => `host ${k} ${v}`).join("\n");
    else throw new Error();
  });
  return { mappings, run };
}

it("pins the private inventory, transports and boot identities before opening any tunnel", async () => {
  const { run } = privateAdb();
  const fleet = await inspect(config, env, run);
  expect(fleet.serials).toEqual([left, right]);
  expect(fleet.pin).toMatch(/^[a-f0-9]{64}$/);
  await expect(inspect({ ...config, port: 5037 }, env, run)).rejects.toThrow();
  await expect(inspect({ ...config, devices: { [left]: "Other", [right]: "Second" } }, env, run)).rejects.toThrow();
  await expect(inspect({ ...config, instances: { ...config.instances, [right]: "b".repeat(36) } }, env, run)).rejects.toThrow();
  await expect(inspect({ ...config, transports: { ...config.transports, [left]: "9" } }, env, run)).rejects.toThrow();
  expect(run.mock.calls.some((args) => args.includes("reverse"))).toBe(false);
});

it("refuses a different manifest port before contacting ADB", async () => {
  const { run } = privateAdb();
  for (const changed of [{ ...config, port: 5037 }, { ...config, port: 41235 }]) {
    await expect(inspect(changed, env, run)).rejects.toThrow();
  }
  expect(run).not.toHaveBeenCalled();
});

it("cancels only owned mappings and keeps private process output out of the report", async () => {
  const { run, mappings } = privateAdb();
  const controller = new AbortController();
  const backend = await sharedCheckout();
  const messages = [];
  try {
    const result = await preview(config, left, backend, controller.signal, (m) => messages.push(m), run, async (_id, _program, _signal, advance) => {
      expect(mappings.size).toBe(3);
      mappings.set([...mappings.keys()][0], "tcp:1001");
      advance(1);
      controller.abort();
      throw new Error("private process output");
    });
    expect(result.passed).toBe(false);
    expect(messages.at(-1)).toEqual({ serial: left, phase: "Finished", status: "stopped", step: 1 });
    expect(JSON.stringify(messages)).not.toContain("private process output");
    expect([...mappings.values()]).toEqual(["tcp:1001"]);
    expect(backend.state().sessions).toBe(0);
  } finally {
    await backend.close();
  }
});

it("rejects a successful client exit without matching checkout receipts", async () => {
  const { run, mappings } = privateAdb();
  const backend = await sharedCheckout();
  const messages = [];
  try {
    await preview(config, right, backend, new AbortController().signal, (m) => messages.push(m), run,
      async (_, _input, _signal, advance) => advance(3));
    expect(messages.at(-1)).toMatchObject({ status: "failed", step: 3 });
    expect(mappings.size).toBe(0);
    expect(backend.state().sessions).toBe(0);
  } finally {
    await backend.close();
  }
});
