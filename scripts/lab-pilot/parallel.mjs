import assert from "node:assert/strict";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { device, engine, targets } from "./checkout-device.mjs";
import { checkoutService, variants } from "./service.mjs";
import { sharedCheckout } from "./shared.mjs";
import { digest, loadDraft, verifyDraft } from "./draft.mjs";
import { pack } from "./pack.mjs";

const before = { screen: "Ready", next: "lookup", "draft.rows": 0, "draft.item": "", "draft.price": 0 };
const forbidden = "A forbidden state was observed";
const now = () => Math.floor(performance.now());
const deadlineMs = 20000;

export function checkout(variant) {
  assert(variants.includes(variant));
  const steps = [];
  function step(tap, screen, next, saved, path = "", status = 0, body = "") {
    steps.push({ action: { tap }, expect: {
      screen, next, "draft.rows": Number(saved), "draft.item": saved ? "042" : "", "draft.price": saved ? 100 : 0,
      "http.path": path, "http.status": status, "http.body": body, "http.count": Number(!!path),
      "service.interrupted": next === "recover", unexpected: 0,
    } });
  }
  if (variant === "empty") step("lookup", "Empty catalog", "", false, "catalog", 200, "empty");
  else {
    if (variant === "server") {
      step("lookup", "Service unavailable", "retry", false, "catalog", 500, "unavailable");
      steps[0].reject = { screen: "Empty catalog", "http.status": 500 };
    }
    step(steps.length ? "retry" : "lookup", "Item 042 / 100", "save", false, "catalog", 200, "042 / 100");
    step("save", "Saved 042 / 100", "payment", true);
    if (variant === "loss") step("payment", "Offline - draft saved", "recover", true);
    step(variant === "loss" ? "recover" : "payment", "Payment 042 / 100", "", true, "payment", 200, "ok");
  }
  return { name: "Draft checkout / " + variant, mode: "regression", before, steps, expect: { screen: steps.at(-1).expect.screen }, deadlineMs };
}

export function confirmed([run, decision], tap, defect) {
  const trace = run.trace;
  assert(run.diagnostic === null && trace.version === 1 && trace.complete === true, run.diagnostic ?? "Incomplete input.");
  assert.equal(trace.attempts.length, 1);
  assert.deepEqual(trace.attempts[0].action, { tap });
  assert.equal(trace.attempts[0].ack, "confirmed");
  assert.equal(decision.verdict, defect ? "fail" : "pass", decision.reason);
  if (defect) assert.equal(decision.reason, forbidden);
}

async function prepare(row) {
  const { dev, variant, defect } = row;
  row.check?.();
  const service = row.service = await checkoutService(variant, defect, row.backend);
  row.port = row.capture ? await row.capture(service) : service.port;
  row.check?.();
  await dev.bind(row.port, !!row.capture);
  row.bound = true;
  row.check?.();
  row.context = { ...await dev.launch({ port: row.port, state: service.state }), fixture: "checkout-v1/" + variant };
  if (row.parent) assert.deepEqual(row.context, row.parent.context, "Checkout context changed.");
  const initial = await dev.observe(service.scope);
  assert.deepEqual(initial, before);
  assert.deepEqual(service.state(), { ready: true, rejected: 0, pending: 0, dropped: 0, offline: false, events: [] });
  row.trace = { version: 1, plan: checkout(variant), initial, attempts: [], complete: false };
}

export function writeNew(path, data) {
  writeFileSync(path, typeof data === "string" ? data : JSON.stringify(data), { flag: "wx", mode: 0o600 });
}

async function play(row, out) {
  const { variant, dev, service, trace, defect, context } = row;
  const frames = [];
  const start = now();
  let last = trace.initial;
  let firstStart, firstEnd, draft;
  let offset = 0;
  for (const { action, expect, reject } of trace.plan.steps) {
    const { tap } = action;
    assert.equal(last.next, tap);
    if (tap === "payment" && row.parent) await verifyDraft(row, row.parent);
    row.check?.();
    service.arm(tap);
    const live = { name: tap, mode: "regression", before: { "text.status": last.screen },
      steps: [{ tap, ...(reject && { reject: { "text.status": reject.screen } }) }],
      expect: { "text.status": expect.screen }, deadlineMs };
    const atMs = now() - start;
    const { started, output } = await dev.tap(row.port, live, row.check);
    row.check?.();
    confirmed(output, tap, defect);
    firstStart ??= started;
    firstEnd ??= now();
    const observed = await dev.observe(service.scope);
    const { events, rejected, pending, dropped, offline } = service.state();
    assert.equal(pending, 0);
    const event = events[offset];
    const facts = { ...observed, "http.path": event?.path ?? "", "http.status": event?.status ?? 0,
      "http.body": event?.body ?? "", "http.count": events.length - offset,
      "service.interrupted": offline && dropped > 0, unexpected: rejected };
    trace.attempts.push({ atMs, action, ack: "confirmed", observations: [{ atMs: now() - start, facts }] });
    frames.push(await dev.frame());
    assert.deepEqual(facts, defect ? { ...expect, screen: "Empty catalog", next: "" } : expect);
    if (tap === "save") draft = { version: 1, context, device: observed, service: service.state() };
    offset = events.length;
    last = observed;
    if (defect) break;
  }
  await dev.verify(!!row.capture);
  row.check?.();
  const state = service.state();
  assert.equal(state.rejected + state.pending, 0);
  assert.equal(state.events.length, offset);
  const receipts = service.verifyReceipts();
  trace.complete = true;
  const [decision] = await engine(["replay", "-"], trace);
  row.check?.();
  assert.equal(decision.verdict, defect ? "fail" : "pass", decision.reason);
  if (defect) assert.equal(decision.reason, forbidden);
  writeNew(join(out, variant + ".json"), trace);
  if (draft) writeNew(join(out, variant + ".draft.json"), { ...draft, traceSha256: digest(JSON.stringify(trace)) });
  const pictures = frames.map((_, i) => `${i + 1}=${i}`);
  writeNew(join(out, variant + ".review.json"), pack(trace, context, pictures, (i) => frames[i]));
  return { variant, start: firstStart, firstEnd, elapsedMs: now() - start, decision, inputs: trace.attempts.length,
    exchanges: offset, receipts, dropped: state.dropped, drafts: last["draft.rows"], rejected: state.rejected };
}

async function together(rows, action) {
  const results = await Promise.allSettled(rows.map(action));
  const errors = results.flatMap((r, i) => r.status === "rejected" ? [rows[i].variant + ": " + r.reason.message] : []);
  if (errors.length) throw new Error(errors.join("\n"));
  return results.map((r) => r.value);
}

export async function batch(rows, setup, run, cleanup) {
  try {
    await together(rows, setup);
    const results = await together(rows, run);
    const overlapMs = Math.min(...results.map((r) => r.firstEnd)) - Math.max(...results.map((r) => r.start));
    assert(overlapMs > 0, "First action intervals did not overlap.");
    return { overlapMs, results };
  } finally {
    await together(rows, cleanup);
  }
}

async function release({ service, dev, bound, port }) {
  try {
    if (bound) await dev.unbind(port);
  } finally {
    await service?.close();
  }
}

export async function isolatedBatch(rows, backend, setup, run, cleanup, notify) {
  const prepared = await Promise.allSettled(rows.map(setup));
  const results = await Promise.all(rows.map(async (row, index) => {
    const { serial, variant } = row;
    let result;
    try {
      if (prepared[index].status === "rejected") throw prepared[index].reason;
      row.check();
      notify({ serial, phase: "Running" });
      const report = await run(row);
      row.check();
      result = { ...report, status: "passed", events: row.service.state().events };
    } catch (error) {
      backend.releaseBatch();
      result = row.stopped() ? { status: "stopped" } : { status: "failed", error: error.message };
    }
    try {
      await cleanup(row);
    } catch (error) {
      result = { status: "failed", error: "Cleanup failed. " + error.message };
    }
    const finished = { serial, variant, ...result };
    notify({ ...finished, phase: "Finished" });
    return finished;
  }));
  const shared = backend.state();
  assert.equal(shared.sessions + shared.queued + shared.tickets + shared.unmatched + shared.refused, 0,
    "Shared checkout cleanup or isolation failed.");
  const passed = results.filter((r) => r.status === "passed");
  const overlapMs = passed.length < 2 ? 0 : Math.max(0, Math.min(...passed.map((r) => r.firstEnd)) - Math.max(...passed.map((r) => r.start)));
  if (passed.length === variants.length) {
    assert(overlapMs > 0, "First action intervals did not overlap.");
    verifyShared(rows, results, shared);
  }
  return { results, shared, overlapMs };
}

export function verifyShared(rows, results, state) {
  assert.equal(rows.length, variants.length);
  assert.deepEqual(results.map((r) => r.variant), variants);
  let received = 0;
  for (const [i, { service }] of rows.entries()) {
    const { events, rejected, pending } = service.state();
    assert.equal(rejected + pending, 0, "Unexpected traffic before teardown.");
    assert.equal(events.length, results[i].exchanges);
    assert.equal(results[i].receipts, events.length);
    received += events.length;
  }
  assert.deepEqual(state, { sessions: 0, tickets: 0, queued: 0, peakQueued: variants.length, received, unmatched: 0, refused: 0 },
    "Shared checkout isolation was not verified.");
  return state;
}

export async function parallel(config, out, seed = false, shared = false, lab) {
  const serials = targets(config, process.env);
  const rows = variants.map((variant, i) => ({ variant, dev: device(config, serials[i]), defect: seed && variant === "server" }));
  await together(rows, (row) => row.dev.verify());
  mkdirSync(out, { mode: 0o700 });
  const backend = shared ? await sharedCheckout({ firstBatch: variants.length }) : undefined;
  try {
    for (const row of rows) row.backend = backend;
    if (lab) rows.forEach((row, i) => {
      const serial = row.serial = serials[i];
      row.stopped = () => lab.stopped(serial);
      row.check = () => assert(!row.stopped(), "Checkout stopped.");
      row.capture = (service) => lab.capture(serial, service);
    });
    const result = lab
      ? await isolatedBatch(rows, backend, prepare, (row) => play(row, out), release, lab.notify)
      : await batch(rows, prepare, (row) => play(row, out), release);
    if (backend && !lab) result.shared = verifyShared(rows, result.results, backend.state());
    if (!lab) writeNew(join(out, "summary.json"), result);
    return result;
  } finally {
    await backend?.close();
  }
}

export async function restore(config, out, dir, source, variant, check) {
  const serials = targets(config, process.env);
  const parent = await loadDraft(dir, source, variant, checkout, engine);
  check?.(parent);
  const row = { parent, variant, check, dev: device(config, serials[variants.indexOf(variant)]) };
  await row.dev.verify();
  mkdirSync(out, { mode: 0o700 });
  let result;
  try {
    await prepare(row);
    result = await play(row, out);
  } finally {
    await release(row);
  }
  const summary = { source, parentSha256: parent.traceSha256, restored: "saved draft", result };
  writeNew(join(out, "summary.json"), summary);
  return summary;
}

if (import.meta.main) {
  try {
    const [file, out, ...flags] = process.argv.slice(2);
    const resume = flags[0] === "--restore";
    assert(file && out && (resume ? flags.length === 4 : new Set(flags).size === flags.length
      && flags.every((f) => ["--shared", "--seed-defect"].includes(f))),
      "Usage: parallel.mjs fleet.json new-directory [[--shared] [--seed-defect] | --restore source-directory source-case target-case]");
    const config = JSON.parse(readFileSync(file));
    const result = resume ? await restore(config, out, ...flags.slice(1))
      : await parallel(config, out, flags.includes("--seed-defect"), flags.includes("--shared"));
    console.log(JSON.stringify(result));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
