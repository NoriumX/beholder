import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { lstatSync, readFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { createInterface } from "node:readline";
import { promisify } from "node:util";
import { privateFleet } from "./checkout-device.mjs";
import { digest } from "./draft.mjs";
import { syntheticIdentity } from "./identity.mjs";
import { checkoutService, listen } from "./service.mjs";
import { sharedCheckout } from "./shared.mjs";

const client = readFileSync(new URL("./preview.sh", import.meta.url), "utf8");
const steps = ["ready", "identity", "catalog", "payment"];

async function adb(...args) {
  const { stdout } = await promisify(execFile)("adb", args, { timeout: 5000 });
  return stdout.trim();
}

export async function inspect(config, env, run = adb) {
  const serials = privateFleet(config, env, undefined, 2);
  const ids = serials.map((s) => config.instances[s]);
  assert(ids.every((id) => typeof id === "string" && /^[a-f0-9-]{36}$/i.test(id)) && ids[0] !== ids[1]);
  privateFleet(config, env, await run("devices", "-l"), 2);
  for (const s of serials) {
    const avd = (field) => run("-s", s, "emu", "avd", field);
    assert.deepEqual((await avd("name")).split(/\r?\n/), [config.devices[s], "OK"]);
    assert.deepEqual((await avd("id")).split(/\r?\n/), [config.instances[s], "OK"]);
    assert.equal(await run("-t", config.transports[s], "get-serialno"), s);
  }
  return { serials, pin: digest(JSON.stringify(config)) };
}

function launch(transport, program, signal, advance) {
  return new Promise((resolve, reject) => {
    const child = spawn("adb", ["-t", transport, "shell", "-T", "sh", "-s"], {
      signal, timeout: 30000, stdio: ["pipe", "pipe", "ignore"],
    });
    child.once("error", reject);
    child.stdin.on("error", reject);
    child.stdin.end(program);
    const lines = createInterface({ input: child.stdout });
    let index = 0;
    lines.on("line", (line) => {
      if (steps[index] !== line) {
        reject(new Error("Unexpected preview response."));
        child.kill();
      } else {
        index++;
        if (index < steps.length) advance(index);
      }
    });
    child.once("close", (code) => {
      if (code === 0 && index === steps.length) resolve();
      else reject(new Error("Incomplete device response."));
    });
  });
}

export async function preview(config, serial, backend, signal, notify, run = adb, drive = launch) {
  const transport = config.transports[serial];
  const reverse = (...args) => run("-t", transport, "reverse", ...args);
  const state = randomUUID();
  const ports = [];
  let identity, checkout, callback, start, end;
  let step = 0;
  let stage = 0;
  const progress = (count) => {
    step = count;
    notify({ serial, phase: "Preview", step });
  };
  const result = { serial, phase: "Finished", status: "failed" };
  try {
    progress(0);
    callback = await listen((req, res) => {
      res.setHeader("Connection", "close");
      try {
        assert(req.method === "GET" && req.headers.host === "127.0.0.1:" + callback.port);
        if (stage === 0 && /^\/callback\?code=[a-zA-Z0-9_-]{43}&state=[a-f0-9-]{36}$/.test(req.url) && req.url.endsWith("&state=" + state)) {
          start = Date.now();
        } else if (stage === 1 && req.url === "/lookup" && checkout.state().ready) {
          checkout.arm("lookup");
        } else if (stage === 2 && req.url === "/preview" && checkout.state().events.length === 1) {
          checkout.arm("payment");
        } else {
          return res.writeHead(409).end();
        }
        stage++;
        res.writeHead(204).end();
      } catch {
        res.writeHead(400).end();
      }
    });
    identity = await syntheticIdentity("http://127.0.0.1:" + callback.port + "/callback");
    checkout = await checkoutService("control", false, backend, identity);
    for (const port of [callback.port, identity.port, checkout.port]) {
      signal.throwIfAborted();
      const key = "tcp:" + port;
      await reverse("--no-rebind", key, key);
      ports.push(key);
    }
    const input = `provider=${identity.port} service=${checkout.port} client=${identity.clientId} state=${state} cb=${callback.port}\n`;
    await drive(transport, input + client, signal, progress);
    end = Date.now();
    assert(step === 3 && stage === 3 && start && end >= start);
    assert.deepEqual(checkout.state().events.map((e) => [e.path, e.status]), [["catalog", 200], ["payment", 200]]);
    assert.equal(checkout.verifyReceipts(), 2);
    Object.assign(result, { status: "passed", step: 4, receipts: 2, elapsedMs: end - start });
  } catch {
    result.step = step;
    result.error = ["Check the private device and loopback tunnels.", "Sign-in or code replay check failed.",
      "Session or catalog check failed.", "Payment preview or receipt check failed."][step];
  } finally {
    const cleanup = await Promise.allSettled([
      callback?.close(), checkout?.close(), identity?.close(),
      ...ports.map(async (key) => {
        assert.equal(await run("-t", transport, "get-serialno"), serial);
        const lines = (await reverse("--list")).split(/\r?\n/);
        if (lines.some((line) => line.trim().endsWith(" " + key + " " + key))) await reverse("--remove", key);
      }),
    ]);
    if (signal.aborted) {
      result.status = "stopped";
      delete result.error;
    }
    if (cleanup.some((item) => item.status === "rejected")) {
      result.status = "failed";
      result.error = "Check the device. A temporary connection could not be cleared.";
    }
    notify(result);
  }
  return { start, end, passed: result.status === "passed" };
}

async function main([mode, root, selection]) {
  const file = process.env.BEHOLDER_LAB_FLEET;
  if (!file || !isAbsolute(file)) throw new Error();
  const stat = lstatSync(file);
  assert(stat.isFile() && stat.size <= 65536);
  const config = JSON.parse(readFileSync(file, "utf8"));
  const fleet = await inspect(config, process.env);
  const notify = (message) => console.log(JSON.stringify(message));
  if (mode === "fleet") return notify(fleet);
  assert(mode === "run" && isAbsolute(root));
  assert.deepEqual(JSON.parse(selection), fleet);
  const backend = await sharedCheckout();
  const jobs = new Map(fleet.serials.map((s) => [s, new AbortController()]));
  const input = createInterface({ input: process.stdin });
  input.on("close", () => jobs.forEach((job) => job.abort()));
  input.on("line", (line) => {
    try { jobs.get(JSON.parse(line).serial)?.abort(); } catch { input.close(); }
  });
  try {
    const rows = await Promise.all(fleet.serials.map((s) => preview(config, s, backend, jobs.get(s).signal, notify)));
    const overlapMs = rows.every((r) => r.passed)
      ? Math.max(0, Math.min(...rows.map((r) => r.end)) - Math.max(...rows.map((r) => r.start))) : 0;
    notify({ phase: "Summary", kind: "synthetic-preview", overlapMs, shared: backend.state(), out: join(root, "preview-" + randomUUID()) });
  } finally {
    input.close();
    process.stdin.unref();
    await backend.close();
  }
}

if (import.meta.main) main(process.argv.slice(2)).catch(() => {
  console.error("Check the fleet file and private ADB port in [lab.preview] or the launch environment. Refresh both device identities after a restart.");
  process.exitCode = 1;
});
