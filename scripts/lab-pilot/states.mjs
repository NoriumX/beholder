import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { existsSync, lstatSync, readFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { createInterface } from "node:readline";
import { engine, targets } from "./checkout-device.mjs";
import { digest, loadDraft } from "./draft.mjs";
import { checkout, parallel, restore } from "./parallel.mjs";
import { variants } from "./service.mjs";

const cases = variants.filter((v) => v !== "empty");

function read(path, limit) {
  const stat = lstatSync(path);
  assert(stat.isFile() && stat.size <= limit, "Invalid checkout file or size.");
  return readFileSync(path);
}

function session() {
  const file = process.env.BEHOLDER_LAB_FLEET;
  if (!file) return null;
  assert(isAbsolute(file), "Use an absolute path to the private fleet manifest.");
  const config = JSON.parse(read(file, 65536));
  targets(config, process.env);
  return config;
}

export function choices(saved, config) {
  if (!config || ["build", "helper", "bundle"].some((k) => config[k] !== saved.context[k])) return [];
  const serials = targets(config, process.env);
  return cases.filter((name) => (name === "server") === (saved.source === "server")).map((variant) => {
    const serial = serials[variants.indexOf(variant)];
    const pin = digest(JSON.stringify([saved, config, variant]));
    return { variant, serial, avd: config.devices[serial], transport: config.transports[serial], pin };
  });
}

export function fleet(config) {
  assert(config, "Start Lab with a dedicated checkout fleet.");
  return { pin: digest(JSON.stringify(config)), serials: targets(config, process.env) };
}

async function runFleet(root, selection) {
  const config = session();
  const plan = fleet(config);
  assert.deepEqual(selection, plan, "The checkout fleet changed. Reopen the device list.");
  const stopped = new Set();
  const waiting = new Map();
  const notify = (message) => console.log(JSON.stringify(message));
  const lines = createInterface({ input: process.stdin });
  function stop(serial) {
    stopped.add(serial);
    waiting.get(serial)?.reject(new Error("Capture stopped."));
  }
  lines.on("close", () => plan.serials.forEach(stop));
  lines.on("line", (line) => {
    try {
      const { serial, port, error } = JSON.parse(line);
      if (error) waiting.get(serial)?.reject(new Error(error));
      else if (!port) stop(serial);
      else waiting.get(serial)?.resolve(port);
    } catch {
      plan.serials.forEach(stop);
    }
  });
  const out = join(root, "checkout-" + randomUUID());
  const report = await parallel(config, out, false, true, {
    stopped: (serial) => stopped.has(serial),
    notify,
    async capture(serial, { port, scope }) {
      assert(!stopped.has(serial));
      const ready = Promise.withResolvers();
      waiting.set(serial, ready);
      notify({ serial, phase: "Capture", port, scope });
      try {
        return await ready.promise;
      } finally {
        waiting.delete(serial);
      }
    },
  });
  notify({ ...report, out, phase: "Summary" });
}

function pictures(dir, saved, trace) {
  const path = join(dir, saved.source + ".review.json");
  if (!existsSync(path)) return new Map();
  const packet = JSON.parse(read(path, 12 << 20));
  assert.equal(packet.version, 1);
  for (const key of ["build", "fixture", "layout", "locale"]) assert.equal(packet[key], saved.context[key]);
  assert.deepEqual(packet.trace, trace, "The preview belongs to another trace.");
  const frames = new Map();
  for (const { state, step, png } of packet.frames) {
    assert(state === "after" && Number.isInteger(step) && step > 0 && step <= trace.attempts.length && !frames.has(step));
    assert(typeof png === "string" && png.length < 4 << 20 && /^iVBORw0KGgo[A-Za-z0-9+/]+=*$/.test(png));
    const header = Buffer.from(png.slice(0, 32), "base64");
    assert(header.length === 24 && header.toString("ascii", 12, 16) === "IHDR" && header.readUInt32BE(16) * header.readUInt32BE(20) <= 5000000);
    frames.set(step, png);
  }
  return frames;
}

export async function inspectState(dir, source, config, replay = engine) {
  assert(cases.includes(source));
  const saved = await loadDraft(dir, source, source, checkout, replay);
  const { context, traceSha256, device, service } = saved;
  for (const key of ["build", "bundle", "helper"]) assert.match(context[key], /^[a-f0-9]{64}$/);
  for (const key of ["layout", "locale"]) assert(typeof context[key] === "string" && context[key].trim() && context[key].length <= 180);
  const bytes = read(join(dir, source + ".json"), 1 << 20);
  assert.equal(digest(bytes), traceSha256, "Trace changed while opening.");
  const trace = JSON.parse(bytes);
  const frames = pictures(dir, saved, trace);
  const steps = trace.attempts.map(({ action, observations }, i) => {
    const facts = observations.at(-1).facts;
    return { action: action.tap, screen: facts.screen, rows: facts["draft.rows"], status: facts["http.status"],
      interrupted: facts["service.interrupted"], png: frames.get(i + 1) };
  });
  return { source, traceSha256, build: context.build, locale: context.locale, layout: context.layout,
    item: device["draft.item"], price: device["draft.price"], catalog: service.events.map((e) => e.status),
    steps, choices: choices(saved, config) };
}

export async function inspectFolder(dir) {
  const drafts = [], issues = [];
  let config;
  try {
    config = session();
  } catch {
    issues.push("The private fleet does not match this session. Reopen Lab with its original ADB and Argent settings.");
  }
  for (const source of cases) {
    if (!existsSync(join(dir, source + ".draft.json"))) continue;
    try {
      drafts.push(await inspectState(dir, source, config));
    } catch (error) {
      issues.push(`${source} · ${error.message.split("\n")[0].slice(0, 160)}`);
    }
  }
  if (!drafts.length && !issues.length) issues.push("Choose a checkout run folder containing a saved draft and its trace.");
  return { drafts, issues };
}

export function verifySelection(saved, config, selection) {
  const choice = choices(saved, config).find((c) => c.variant === selection.variant);
  assert(choice && choice.pin === selection.pin && choice.serial === selection.serial,
    "The saved state or target changed. Reopen the run folder.");
}

export async function runState(dir, selection, root, stopped) {
  const { source, variant } = selection;
  assert(cases.includes(source) && cases.includes(variant), "Unknown checkout scenario.");
  const config = session();
  assert(config, "Start Lab with a dedicated checkout fleet.");
  const out = join(root, "restore-" + randomUUID());
  const check = (parent) => {
    assert(!stopped(), "Restore stopped before the next action.");
    if (parent) verifySelection({ ...parent, context: { ...parent.context, fixture: "checkout-v1/" + source } }, config, selection);
  };
  const summary = await restore(config, out, dir, source, variant, check);
  const result = await inspectState(out, variant, config);
  return { out, parent: summary.parentSha256, result, elapsedMs: summary.result.elapsedMs };
}

if (import.meta.main) {
  const [action, dir, args, root] = process.argv.slice(2);
  try {
    assert(process.env.BEHOLDER_ENGINE, "Set BEHOLDER_ENGINE to the local bh-engine executable.");
    assert(isAbsolute(dir), "Select a local run folder.");
    if (action === "fleet") console.log(JSON.stringify(fleet(session())));
    else if (action === "parallel") await runFleet(dir, JSON.parse(args));
    else if (action === "inspect") console.log(JSON.stringify(await inspectFolder(dir)));
    else {
      assert(action === "restore" && isAbsolute(root));
      let stopped = false;
      process.stdin.on("data", () => { stopped = true; });
      process.stdin.on("end", () => { stopped = true; });
      console.log(JSON.stringify(await runState(dir, JSON.parse(args), root, () => stopped)));
    }
  } catch (error) {
    console.error(error.message.slice(0, 4096));
    process.exitCode = 1;
  } finally {
    process.stdin.destroy();
  }
}
