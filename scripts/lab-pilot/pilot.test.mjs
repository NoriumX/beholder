import assert from "node:assert/strict";
import { test } from "vitest";
import { pilot, runSelection } from "./pilot.mjs";

const env = { BEHOLDER_SERIAL: "emulator-5554", BEHOLDER_APK_SHA256: "a".repeat(64) };

function harness() {
  const calls = [];
  const output = [];
  const exec = (cmd, args) => {
    if (cmd === "adb") {
      assert.deepEqual(args.slice(0, 2), ["-s", env.BEHOLDER_SERIAL]);
      if (args[3] === "pm") return "package:/data/app/example/base.apk";
      calls.push("verify");
      return env.BEHOLDER_APK_SHA256;
    }
    calls.push(args[0]);
    if (args[0] === "replay") return '{"verdict":"pass"}';
    assert.deepEqual(args.slice(2), ["--serial", env.BEHOLDER_SERIAL, "--app", "dev.beholder.probe"]);
    const tap = args[1].endsWith("cart-reset.yaml") ? "one" : "two";
    return JSON.stringify({ trace: { version: 1, complete: true, evidence: "local", attempts: [{ ack: "confirmed", action: { tap } }] } }) + '\n{"verdict":"pass"}';
  };
  return { exec, calls, output };
}

test("pins the installed build before each run and keeps observations out of the report", () => {
  const { exec, calls, output } = harness();
  pilot(env, exec, (line) => output.push(line));
  assert.deepEqual(calls, ["verify", "live", "verify", "replay", "verify", "live", "verify", "replay"]);
  assert.equal(output.length, 2);
  assert.ok(output.every((line) => !line.includes("evidence")));
});

test("records selected, failed and untested cases without device or trace data", () => {
  const { exec, output, calls } = harness();
  const log = (line) => output.push(JSON.parse(line));
  const commit = "c".repeat(40);
  runSelection({ ...env, GITHUB_SHA: commit, BEHOLDER_PILOT_SCOPE: "reset" }, exec, log);
  assert.equal(output[0].commit, commit);
  assert.equal(output[0].expectedApk, env.BEHOLDER_APK_SHA256);
  assert.deepEqual(output[0].cases.map((c) => [c.selected, c.expected, c.status]), [
    [true, "pass", "pass"], [false, "pass", "untested"],
  ]);
  assert.deepEqual(calls, ["verify", "live", "verify", "replay"]);
  assert.throws(() => runSelection(env, () => { throw new Error("device detail"); }, log));
  assert.deepEqual(output[1].cases.map((c) => c.status), ["failed", "untested"]);
  assert.throws(() => runSelection({ ...env, BEHOLDER_PILOT_SCOPE: "skip-reset" }, exec, log));
  assert.equal(output[2].cases.some((c) => c.selected), false);
  assert.doesNotMatch(JSON.stringify(output), /emulator-|evidence|device detail/);
});

test("never acts on a missing serial, physical device or different build", () => {
  const { exec, calls } = harness();
  for (const serial of ["", "device", "192.0.2.1:5555"]) {
    assert.throws(() => pilot({ ...env, BEHOLDER_SERIAL: serial }, exec));
  }
  assert.throws(() => pilot({ ...env, BEHOLDER_APK_SHA256: "b".repeat(64) }, exec), /trusted build/);
  assert.deepEqual(calls, ["verify"]);
});

test("stops the pilot when live and replay disagree", () => {
  const { exec, calls } = harness();
  assert.throws(() => pilot(env, (cmd, args) => args[0] === "replay" ? '{"verdict":"fail"}' : exec(cmd, args)), /disagreed/);
  assert.deepEqual(calls, ["verify", "live", "verify"]);
});

test("discards evidence if the build changed while sending input", () => {
  const { exec, calls, output } = harness();
  assert.throws(() => pilot(env, (cmd, args) => {
    if (cmd === "adb" && args[3] === "sha256sum" && calls.includes("live")) return "b".repeat(64);
    return exec(cmd, args);
  }, (line) => output.push(line)), /trusted build/);
  assert.deepEqual(calls, ["verify", "live"]);
  assert.deepEqual(output, []);
});

test("rejects extra output, an empty trace and conflicting diagnostics", () => {
  for (const live of [
    '{"trace":{"version":1,"complete":true,"attempts":[]}}\n{"verdict":"pass"}\n{"verdict":"fail"}',
    '{}\n{"verdict":"pass"}',
    '{"trace":{"version":1,"complete":true,"attempts":[]},"diagnostic":"Interrupted"}\n{"verdict":"pass"}',
    '{"trace":{"version":1,"complete":true,"attempts":[{"ack":"confirmed","action":{"tap":"other"}}]}}\n{"verdict":"pass"}',
  ]) {
    const { exec, output } = harness();
    assert.throws(() => pilot(env, (cmd, args) => args[0] === "live" ? live : exec(cmd, args), (line) => output.push(line)), /live evidence/);
    assert.deepEqual(output, []);
  }
});
