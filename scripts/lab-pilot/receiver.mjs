import { randomUUID } from "node:crypto";
import { setImmediate } from "node:timers/promises";
import { listen } from "./service.mjs";

const inventory = "/.well-known/beholder-lab";
const simulation = inventory + "/simulate";
const runHeader = "x-beholder-lab-run";
const receiptHeader = "x-beholder-lab-receipt";
const endpoint = { service: "cart", path: "/cart/submit" };

async function synthetic(req) {
  let body = "";
  for await (const chunk of req) {
    if (body.length + chunk.length > 256) return false;
    body += chunk.toString("utf8");
  }
  return /^\s*\{\s*"orderId"\s*:\s*"(demo-[0-9]{1,8})"\s*\}\s*$/.exec(body)?.[1];
}

export async function receiver(deliver = () => setImmediate(), environment = "checkout-preview", readDelivery, { port, restored, beforeStatus } = {}) {
  const fixture = { version: 2, environment, fixture: "draft-v1", ready: true };
  const runs = new Map();
  if (restored) {
    runs.set(restored.run, { pending: null, receiptId: restored.receiptId, controller: new AbortController() });
  }
  const server = await listen(async (req, res) => {
    res.setHeader("Connection", "close");
    res.setHeader("Cache-Control", "no-store");
    if (req.method === "GET" && req.url === "/health") return res.writeHead(204).end();
    const runId = req.headers[runHeader];
    if (!/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/.test(runId)) return res.writeHead(403).end();
    if (restored && restored.run !== runId) return res.writeHead(403).end();
    const run = runs.get(runId);
    res.setHeader("Content-Type", "application/json");
    if (restored && req.method === "GET" && req.url === simulation + "/status") {
      beforeStatus?.();
      res.setHeader(receiptHeader, restored.receiptId);
      res.setHeader(runHeader, runId);
      return res.end(JSON.stringify({ orderId: restored.orderId, committed: true }));
    }
    if (req.method === "GET" && req.url === simulation + "/delivery" && run && readDelivery) {
      try {
        const delivery = await readDelivery(runId);
        return res.end(JSON.stringify({ ...fixture, ...endpoint, runId, delivery }));
      } catch {
        return res.writeHead(503).end();
      }
    }
    if (req.method === "GET" && [inventory, simulation].includes(req.url)) {
      const state = { ...fixture, runId, pending: Number(!!run?.pending) };
      if (req.url === inventory) return res.end(JSON.stringify(state));
      if (!run) {
        if (runs.size >= 1024) return res.writeHead(503).end();
        runs.set(runId, { pending: null, receiptId: null, controller: new AbortController() });
      }
      return res.end(JSON.stringify({
        ...state, ...endpoint, accepted: Number(!!run?.receiptId), receiptId: run?.receiptId ?? null,
        canCancel: true, cancelled: run?.controller.signal.aborted ?? false,
      }));
    }
    if (req.method === "POST" && req.url === simulation + "/cancel" && run) {
      if (run.committing || run.receiptId) return res.writeHead(409).end();
      run.controller.abort();
      await run.pending;
      if (run.failed) return res.writeHead(503).end();
      return res.end(JSON.stringify({ runId, cancelled: true }));
    }
    if (req.method !== "POST" || req.url !== simulation || !run) return res.writeHead(403).end();
    const signal = run.controller.signal;
    if (run.pending || run.receiptId || signal.aborted || run.failed) return res.writeHead(409).end();
    const done = Promise.withResolvers();
    run.pending = done.promise;
    try {
      const orderId = await synthetic(req);
      if (!orderId) return res.writeHead(400).end();
      const receiptId = randomUUID();
      const commit = () => {
        signal.throwIfAborted();
        run.committing = true;
      };
      if (!signal.aborted) await deliver(signal, runId, { orderId, receiptId, commit });
      if (signal.aborted) return res.writeHead(409).end();
      run.receiptId = receiptId;
      res.setHeader(receiptHeader, run.receiptId);
      res.setHeader(runHeader, runId);
      res.end('{"simulated":true}');
    } catch (error) {
      if (signal.aborted && (error === signal.reason || error?.name === "AbortError")) res.writeHead(409).end();
      else {
        run.failed = true;
        res.destroy();
      }
    } finally {
      run.pending = null;
      done.resolve();
    }
  }, port);
  return {
    ...server,
    routes: { version: 1, name: fixture.environment, routes: [
      { id: endpoint.service, match: { pathPrefix: "/cart" }, health: "/health", target: "http://127.0.0.1:" + server.port },
    ] },
  };
}

if (import.meta.main) {
  const server = await receiver(undefined, process.argv[2]);
  console.log(JSON.stringify(server.routes));
}
