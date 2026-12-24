import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync, statSync } from "node:fs";
import { join } from "node:path";

export const digest = (bytes) => createHash("sha256").update(bytes).digest("hex");

function prefix(plan) {
  const length = plan.steps.findIndex((s) => s.action.tap === "save") + 1;
  assert(length, "This scenario has no draft to restore.");
  return plan.steps.slice(0, length);
}

function read(path) {
  const file = statSync(path);
  assert(file.isFile() && file.size <= 1024 * 1024, "Expected a local checkout record.");
  return readFileSync(path);
}

export function validateDraft(record, bytes, source, destination) {
  assert.equal(record.version, 1);
  assert.equal(record.traceSha256, digest(bytes), "The original trace changed.");
  const trace = JSON.parse(bytes);
  assert(trace.version === 1 && trace.complete === true);
  assert.deepEqual(trace.plan, source);
  assert.deepEqual(trace.initial, source.before);
  assert.equal(trace.attempts.length, source.steps.length);
  const steps = prefix(source);
  assert.deepEqual(steps, prefix(destination), "Different steps before payment.");
  const events = [];
  for (const [i, { action, expect }] of steps.entries()) {
    const attempt = trace.attempts[i];
    assert.deepEqual(attempt.action, action);
    assert.equal(attempt.ack, "confirmed");
    assert.equal(attempt.observations.length, 1);
    assert.deepEqual(attempt.observations[0].facts, expect);
    if (expect["http.count"]) events.push({ path: expect["http.path"], status: expect["http.status"], body: expect["http.body"] });
  }
  assert.deepEqual(record.service, { ready: true, pending: 0, rejected: 0, offline: false, dropped: 0, events }, "Service history does not match the saved trace.");
  const saved = steps.at(-1).expect;
  assert.deepEqual(record.device, Object.fromEntries(Object.keys(source.before).map((k) => [k, saved[k]])), "Saved draft does not match the original trace.");
  return trace;
}

export async function loadDraft(dir, source, destination, plan, replay) {
  const from = plan(source);
  const to = plan(destination);
  const record = JSON.parse(read(join(dir, source + ".draft.json")));
  const bytes = read(join(dir, source + ".json"));
  assert.equal(record.context.fixture, "checkout-v1/" + source);
  const trace = validateDraft(record, bytes, from, to);
  const [decision] = await replay(["replay", "-"], trace);
  assert.equal(decision.verdict, "pass", "Only a passing source can be restored.");
  return { ...record, source, context: { ...record.context, fixture: "checkout-v1/" + destination } };
}

export async function verifyDraft(row, saved) {
  const { service, dev, context } = row;
  await dev.verify();
  assert.deepEqual({ ...await dev.context(), fixture: context.fixture }, saved.context, "Checkout context changed.");
  const observed = await dev.observe(service.scope);
  assert.deepEqual(observed, saved.device, "Screen or SQLite draft changed.");
  assert.deepEqual(service.state(), saved.service, "Service state changed.");
}
