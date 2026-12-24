import { afterEach, expect, it, vi } from "vitest";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { choices, inspectState, verifySelection } from "./states.mjs";
import { checkout } from "./parallel.mjs";
import { digest } from "./draft.mjs";

const ids = ["emulator-5630", "emulator-5632", "emulator-5634", "emulator-5636"];
const builds = { build: "a".repeat(64), bundle: "b".repeat(64), helper: "c".repeat(64) };
const config = { ...builds, port: 61234,
  devices: Object.fromEntries(ids.map((s, i) => [s, "Private" + i])),
  transports: Object.fromEntries(ids.map((s, i) => [s, String(i + 1)])),
};
let dir;
afterEach(() => {
  vi.unstubAllEnvs();
  if (dir) rmSync(dir, { recursive: true, force: true });
  dir = undefined;
});

function fixture() {
  dir = mkdtempSync(join(tmpdir(), "bh-state-"));
  const plan = checkout("control");
  const trace = { version: 1, complete: true, plan, initial: plan.before,
    attempts: plan.steps.map(({ action, expect }) => ({ action, ack: "confirmed", observations: [{ facts: expect }] })) };
  const record = { version: 1, traceSha256: digest(JSON.stringify(trace)),
    context: { ...builds, fixture: "checkout-v1/control", locale: "en-US", layout: "720x1600" },
    service: { ready: true, offline: false, pending: 0, rejected: 0, dropped: 0, events: [{ path: "catalog", status: 200, body: "042 / 100" }] },
    device: { screen: "Saved 042 / 100", next: "payment", "draft.rows": 1, "draft.item": "042", "draft.price": 100 } };
  writeFileSync(join(dir, "control.json"), JSON.stringify(trace));
  writeFileSync(join(dir, "control.draft.json"), JSON.stringify(record));
  return { ...record, source: "control" };
}

it("opens a verified draft without a live fleet or optional screenshots", async () => {
  fixture();
  const state = await inspectState(dir, "control", null, () => [{ verdict: "pass" }]);
  expect(state.choices).toEqual([]);
  expect(state.steps.map((s) => s.action)).toEqual(["lookup", "save", "payment"]);
  expect(state.steps[1]).toMatchObject({ rows: 1, png: undefined });
  await expect(inspectState(dir, "control", null, () => [{ verdict: "fail" }])).rejects.toThrow("passing");
});

it("blocks previews from a different run and paths outside the checkout cases", async () => {
  const { context } = fixture();
  writeFileSync(join(dir, "control.review.json"), JSON.stringify({ ...context, version: 1, trace: {}, frames: [] }));
  await expect(inspectState(dir, "control", null, () => [{ verdict: "pass" }])).rejects.toThrow("another trace");
  await expect(inspectState(dir, "../control", null)).rejects.toThrow();
  await expect(inspectState(dir, "empty", null)).rejects.toThrow();
});

it("binds confirmation to the original state, continuation, device and transport", () => {
  const record = fixture();
  vi.stubEnv("ADB_SERVER_SOCKET", "tcp:127.0.0.1:61234");
  vi.stubEnv("ANDROID_ADB_SERVER_PORT", "61234");
  vi.stubEnv("BEHOLDER_ENGINE", "local");
  vi.stubEnv("ARGENT_HOME_DIR", "private");
  const list = choices(record, config);
  expect(list.map((c) => c.variant)).toEqual(["control", "loss"]);
  expect(choices({ ...record, source: "server" }, config).map((c) => c.variant)).toEqual(["server"]);
  const option = list[1];
  verifySelection(record, config, option);
  expect(() => verifySelection(record, config, { ...option, variant: "control" })).toThrow("changed");
  expect(() => verifySelection(record, config, { ...option, serial: ids[0] })).toThrow("changed");
  expect(() => verifySelection(record, { ...config, transports: { ...config.transports, [ids[3]]: "15" } }, option)).toThrow("changed");
  expect(() => verifySelection({ ...record, traceSha256: "d".repeat(64) }, config, option)).toThrow("changed");
  expect(choices(record, { ...config, helper: "d".repeat(64) })).toEqual([]);
});
