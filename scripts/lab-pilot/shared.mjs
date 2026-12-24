import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { MessageChannel } from "node:worker_threads";
import { listen, reply, variants } from "./service.mjs";

export function verifyResponse(receipt, status, response) {
  assert(receipt && status === receipt.event.status, "Missing checkout receipt or wrong status.");
  assert.deepEqual(response, receipt, "Response does not match the checkout receipt.");
  return response.event;
}

export async function sharedCheckout({ firstBatch = 1, channel } = {}) {
  assert(Number.isInteger(firstBatch) && firstBatch >= 1 && firstBatch <= variants.length);
  const sessions = new Map();
  const tickets = new Map();
  const queue = new Map();
  let peakQueued = 0;
  let received = 0;
  let unmatched = 0;
  let refused = 0;
  let closed = false;
  const server = await listen((req, res) => {
    res.setHeader("Connection", "close");
    const id = req.headers["x-lab-request"];
    const job = tickets.get(id);
    if (!job || req.method !== "GET" || req.url !== `/${job.message.path}/${job.message.scope}`) {
      refused++;
      res.writeHead(403).end();
      return;
    }
    tickets.delete(id);
    job.res = res;
    queue.set(id, job);
    peakQueued = Math.max(peakQueued, queue.size);
    if (queue.size < firstBatch) return;
    if (firstBatch > 1) releaseBatch();
    else sender.postMessage(job.message);
  });
  const { port1: sender, port2: receiver } = channel ?? new MessageChannel();
  receiver.on("message", (message) => {
    const { id, scope, path } = message ?? {};
    const job = queue.get(id);
    const run = sessions.get(scope);
    if (!job || job.message.scope !== scope || job.message.path !== path || run?.active !== id || job.res.destroyed) {
      unmatched++;
      return;
    }
    queue.delete(id);
    const event = reply(run.variant, path, !run.receipts.length);
    job.receipt = { id, scope, event };
    run.receipts.push(job.receipt);
    received++;
    job.res.writeHead(event.status).end(JSON.stringify(job.receipt));
  });

  function cancel(id) {
    tickets.delete(id);
    queue.get(id)?.res.destroy();
    queue.delete(id);
  }

  function releaseBatch() {
    if (firstBatch === 1) return;
    firstBatch = 1;
    for (const queued of queue.values()) sender.postMessage(queued.message);
  }

  return {
    port: server.port,
    releaseBatch,
    state: () => ({ sessions: sessions.size, tickets: tickets.size, queued: queue.size, peakQueued, received, unmatched, refused }),
    open(scope, variant) {
      assert(!closed && variants.includes(variant) && /^[a-f0-9-]{36}$/.test(scope) && !sessions.has(scope));
      const run = { variant, receipts: [] };
      sessions.set(scope, run);
      return {
        async request(path) {
          assert(sessions.get(scope) === run && !run.active, "Checkout session closed or busy.");
          assert(path === "catalog" || path === "payment", "Unknown checkout route.");
          const id = randomUUID();
          const job = { message: { id, scope, path } };
          run.active = id;
          tickets.set(id, job);
          try {
            const response = await fetch(`http://127.0.0.1:${server.port}/${path}/${scope}`, {
              headers: { "x-lab-request": id }, redirect: "error", signal: AbortSignal.timeout(5000),
            });
            const data = await response.json();
            assert(sessions.get(scope) === run, "Checkout session expired.");
            return verifyResponse(job.receipt, response.status, data);
          } finally {
            cancel(id);
            run.active = undefined;
          }
        },
        verify(events) {
          assert(sessions.get(scope) === run && !run.active, "Checkout session closed or busy.");
          assert.deepEqual(run.receipts.map((receipt) => receipt.event), events, "Checkout receipt history changed.");
          return run.receipts.length;
        },
        close() {
          if (sessions.get(scope) !== run) return;
          cancel(run.active);
          sessions.delete(scope);
        },
      };
    },
    close() {
      closed = true;
      tickets.clear();
      queue.clear();
      sessions.clear();
      sender.close();
      receiver.close();
      return server.close();
    },
  };
}
