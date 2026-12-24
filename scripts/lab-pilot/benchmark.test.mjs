import assert from "node:assert/strict";
import { test } from "vitest";
import { compare } from "./benchmark.mjs";

const events = [{ mode: "warmup", start: 0, end: 100 }, { mode: "serial", start: 100, end: 500 },
  { mode: "parallel", start: 600, end: 800 }];
const profile = { apk: "private", testRevision: "1", layout: "phone", driver: "local" };
const job = (device, at) => ({ device, test: "case-" + device, ok: true, at, ms: 200, runContext: profile });
const history = [job("a", 100), job("b", 300), job("b", 600), job("a", 600)];
const samples = Array.from({ length: 9 }, (_, i) => [100 * i, {
  runner: ["app", i / 8, 240], ...(i > 6 ? { other: ["device", (i - 6) / 8, 180] } : {}),
}]);

test("measures CPU time and simultaneous resident memory inside each window", () => {
  const result = compare(events, history, samples);
  assert.equal(result.checks, 4);
  assert.deepEqual(result.medians.serial, { seconds: 0.4, cpuSeconds: 0.5, cpuPercent: 125, meanMiB: 240, peakMiB: 240 });
  assert.deepEqual(result.medians.parallel, { seconds: 0.2, cpuSeconds: 0.5, cpuPercent: 250, meanMiB: 420, peakMiB: 420 });
  assert.equal(result.rounds[1].overlapMs, 200);
  assert.ok(!JSON.stringify(result).includes("private"));
});

test("rejects missing samples, failed jobs, mismatched devices or revisions and mislabeled runs", () => {
  assert.throws(() => compare(events, history, samples.slice(0, -1)), /Incomplete sampling/);
  assert.throws(() => compare(events, history, samples.filter(([t]) => t !== 200 && t !== 300)), /gap/);
  assert.throws(() => compare(events, history.slice(1), samples), /Incomplete lab/);
  for (const change of [{ ok: false }, { device: "other" }, { runContext: { ...profile, testRevision: "2" } }]) {
    assert.throws(() => compare(events, history.with(3, { ...history[3], ...change }), samples));
  }
  assert.throws(() => compare(events.with(1, { ...events[1], mode: "parallel" }), history, samples), /overlap/);
});

test("matches startup and service revisions and reports request counts without identifiers", () => {
  const measured = events.map((event) => ({ ...event, startup: "cold-app", serviceRevision: "internal-v1", requests: 4 }));
  const result = compare(measured, history, samples);
  assert.equal(result.startup, "cold-app");
  assert.equal(result.requests, 8);
  assert.ok(!JSON.stringify(result).includes("internal-v1"));
  for (const change of [{ startup: "warm" }, { serviceRevision: "v2" }, { requests: 0 }, { requests: 3.5 }, { serviceRevision: "" }]) {
    assert.throws(() => compare(measured.with(2, { ...measured[2], ...change }), history, samples));
  }
  assert.throws(() => compare(measured.with(1, events[1]), history, samples));
  assert.throws(() => compare(measured.with(2, events[2]), history, samples));
});
