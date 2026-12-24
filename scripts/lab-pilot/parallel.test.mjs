import { expect, it, vi } from "vitest";
import { batch, checkout, confirmed, isolatedBatch, verifyShared } from "./parallel.mjs";
import { sharedCheckout } from "./shared.mjs";
import { device, targets } from "./checkout-device.mjs";

const rows = ["control", "empty", "server", "loss"].map((variant) => ({ variant }));
const ids = rows.map((_, i) => "emulator-" + (5640 + 2 * i));
const digest = "a".repeat(64);
const fleet = {
  devices: Object.fromEntries(ids.map((s, i) => [s, "Private" + i])),
  transports: Object.fromEntries(ids.map((s, i) => [s, String(i + 1)])),
  build: digest, bundle: digest, helper: digest, port: 64512,
};
const env = { ADB_SERVER_SOCKET: "tcp:127.0.0.1:64512", ANDROID_ADB_SERVER_PORT: "64512",
  ARGENT_HOME_DIR: "private", BEHOLDER_ENGINE: "local" };
const inventory = "List of devices attached\n" + ids.map((s, i) => s + " device model:probe transport_id:" + (i + 1)).join("\n");

it("rejects a shared ADB server, a different device pool or a reused transport", () => {
  expect(targets(fleet, env, inventory)).toEqual(ids);
  expect(() => targets({ ...fleet, port: 5037 }, env, inventory)).toThrow();
  expect(() => targets(fleet, { ...env, ADB_SERVER_SOCKET: undefined }, inventory)).toThrow();
  expect(() => targets(fleet, env, inventory + "\nemulator-5600 device transport_id:5")).toThrow();
  expect(() => targets(fleet, env, inventory.replace("id:4", "id:6"))).toThrow();
  expect(() => targets({ ...fleet, transports: { ...fleet.transports, [ids[1]]: "1" } }, env, inventory)).toThrow();
  expect(() => targets({ ...fleet, helper: undefined }, env, inventory)).toThrow();
});

it("waits for every preparation and cleans up all rows on failure without sending input", async () => {
  const run = vi.fn();
  const cleanup = vi.fn();
  await expect(batch(rows, async ({ variant }) => {
    if (variant === "empty") throw new Error("not ready");
    await Promise.resolve();
    expect(cleanup).not.toHaveBeenCalled();
  }, run, cleanup)).rejects.toThrow("empty: not ready");
  expect(run).not.toHaveBeenCalled();
  expect(cleanup).toHaveBeenCalledTimes(4);
});

it("requires overlap and lets all in-flight tasks finish before teardown", async () => {
  let done = 0;
  const cleanup = vi.fn(() => expect(done).toBe(4));
  await expect(batch(rows, () => {}, async (_, i) => {
    await Promise.resolve();
    done++;
    return { start: i * 10, firstEnd: i * 10 + 10 };
  }, cleanup)).rejects.toThrow("overlap");
  expect(cleanup).toHaveBeenCalledTimes(4);
});

it.each(["stop", "setup", "cleanup"])("keeps three captures running after one %s", async (failure) => {
  const backend = await sharedCheckout({ firstBatch: 4 });
  const finished = [];
  const cases = rows.map(({ variant }, i) => ({
    serial: ids[i], variant, stopped: () => !i && failure === "stop",
    check() { if (this.stopped()) throw Error("Cancelled"); },
    service: { state: () => ({ events: [] }) },
  }));
  try {
    const report = await isolatedBatch(cases, backend, async (row, i) => {
      if (!i && failure === "setup") throw Error("Unavailable");
      row.scope = backend.open(crypto.randomUUID(), row.variant);
    }, async (row) => {
      const event = await row.scope.request("catalog");
      return { start: 5, firstEnd: 10, receipts: row.scope.verify([event]) };
    }, async (row) => {
      row.scope?.close();
      if (row.serial === ids[0] && failure === "cleanup") throw Error("Port changed");
    }, (event) => { if (event.phase === "Finished") finished.push(event.serial); });
    expect(finished.sort()).toEqual(ids);
    expect(report.results.map((r) => r.status)).toEqual([failure === "stop" ? "stopped" : "failed", "passed", "passed", "passed"]);
    expect(report.results.slice(1).map((r) => r.receipts)).toEqual([1, 1, 1]);
    expect(report.shared).toMatchObject({ sessions: 0, queued: 0, tickets: 0 });
  } finally {
    await backend.close();
  }
});

it("requires every shared receipt, actual backend overlap and a clean shutdown", () => {
  const results = rows.map(({ variant }, i) => ({ variant, exchanges: i + 1, receipts: i + 1 }));
  const states = results.map(({ exchanges }) => ({ pending: 0, rejected: 0, events: Array(exchanges) }));
  const runs = states.map((s) => ({ service: { state: () => s } }));
  const state = { sessions: 0, tickets: 0, queued: 0, peakQueued: 4, received: 10, unmatched: 0, refused: 0 };
  expect(verifyShared(runs, results, state)).toEqual(state);
  for (const key of Object.keys(state)) {
    expect(() => verifyShared(runs, results, { ...state, [key]: state[key] + 1 })).toThrow();
  }
  expect(() => verifyShared(runs, results, { ...state, peakQueued: 3 })).toThrow();
  results[0].receipts++;
  results[1].receipts--;
  expect(() => verifyShared(runs, results, state)).toThrow();
  results[0].receipts--;
  results[1].receipts++;
  states[0].rejected++;
  expect(() => verifyShared(runs, results, state)).toThrow();
});

it("requires a single confirmed action even for an expected regression", () => {
  const attempt = { action: { tap: "lookup" }, ack: "confirmed" };
  const run = { diagnostic: null, trace: { version: 1, complete: true, attempts: [attempt] } };
  const fail = { verdict: "fail", reason: "A forbidden state was observed" };
  confirmed([run, fail], "lookup", true);
  expect(() => confirmed([run, fail], "lookup", false)).toThrow();
  expect(() => confirmed([run, { ...fail, reason: "Timeout" }], "lookup", true)).toThrow();
  attempt.ack = "unknown";
  expect(() => confirmed([run, fail], "lookup", true)).toThrow();
});

it("stops at preview and distinguishes an empty response from a hidden error", () => {
  expect(rows.map(({ variant }) => checkout(variant).steps.map((s) => s.action.tap))).toEqual([
    ["lookup", "save", "payment"], ["lookup"], ["lookup", "retry", "save", "payment"], ["lookup", "save", "payment", "recover"],
  ]);
  expect(checkout("server").steps[0].reject).toEqual({ screen: "Empty catalog", "http.status": 500 });
  expect(checkout("empty").steps[0].expect["http.status"]).toBe(200);
  expect(checkout("loss").steps[2].expect).toMatchObject({ "service.interrupted": true, "draft.rows": 1, "http.count": 0 });
});

it("never replaces a mapping or removes one that changed owners", async () => {
  for (const [key, value] of Object.entries(env)) vi.stubEnv(key, value);
  try {
    const commands = [];
    const dev = device(fleet, ids[0], async (_, args) => {
      commands.push(args.join(" "));
      if (args[0] === "devices") return inventory;
      if (args.includes("get-serialno")) return ids[0];
      if (args.includes("emu")) return "Private0\nOK";
      if (args.includes("--list")) return "host-1 tcp:18792 tcp:60002";
    });
    await dev.bind(60001);
    expect(commands).toContain("-t 1 reverse --no-rebind tcp:18792 tcp:60001");
    await expect(dev.unbind(60001)).rejects.toThrow("different mapping");
    expect(commands.some((cmd) => cmd.includes("--remove"))).toBe(false);
    await dev.unbind(60002);
    expect(commands).toContain("-t 1 reverse --remove tcp:18792");
  } finally {
    vi.unstubAllEnvs();
  }
});

it.each(["owned", "preexisting", "replaced", "tap"])("limits screen cleanup to the current serial and session (%s)", async (ownership) => {
  for (const [key, value] of Object.entries(env)) vi.stubEnv(key, value);
  try {
    const stopped = [];
    const screen = "host-1 localabstract:screen-sharing-agent-45670 tcp:45670";
    let active = ownership === "preexisting" ? screen : "";
    const dev = device(fleet, ids[0], async (file, args) => {
      if (file === env.BEHOLDER_ENGINE) {
        active = screen;
        throw Error("Stopped during input");
      }
      if (file === "argent") {
        if (args[1] === "describe") {
          active = screen;
          throw Error("Interrupted");
        }
        stopped.push(args);
        active = "";
        return;
      }
      if (args[0] === "devices") return inventory;
      if (args.includes("get-serialno")) return ids[0];
      if (args.includes("emu")) return "Private0\nOK";
      if (args.includes("--list")) return "host-1 tcp:18792 tcp:60001\n" + active;
      if (args.includes("pm")) return "package:/data/app/test/base.apk";
      if (args.includes("sha256sum")) return digest;
      if (args.includes("dumpsys")) return "mCurrentFocus=dev.beholder.probe/.MainActivity";
      if (args.includes("pidof")) return "99";
      if (args.includes("run-as")) return "99 0 " + digest;
      if (args.includes("/proc/99/stat")) return "(app) " + Array(20).fill(0).join(" ");
    });
    await dev.bind(60001, true);
    if (ownership === "tap") await expect(dev.tap(60001, {})).rejects.toThrow("Stopped during input");
    else await expect(dev.observe("draft")).rejects.toThrow("Interrupted");
    if (ownership === "replaced") {
      active = screen.replaceAll("45670", "45671");
      await expect(dev.unbind(60001)).rejects.toThrow("changed owners");
    } else await dev.unbind(60001);
    expect(stopped).toEqual(["owned", "tap"].includes(ownership) ? [["run", "stop-all-simulator-servers", "--devices", ids[0], "--json"]] : []);
  } finally {
    vi.unstubAllEnvs();
  }
});
