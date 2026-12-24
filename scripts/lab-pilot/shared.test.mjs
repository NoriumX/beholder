import { afterEach, expect, it, vi } from "vitest";
import { MessageChannel } from "node:worker_threads";
import { once } from "node:events";
import { randomUUID } from "node:crypto";
import { checkoutService, variants } from "./service.mjs";
import { sharedCheckout, verifyResponse } from "./shared.mjs";

const active = [];
afterEach(async () => {
  for (const service of active.splice(0).reverse()) await service.close();
});

async function start(shared, variant) {
  const gateway = await checkoutService(variant, false, shared);
  active.push(gateway);
  const get = (url, options) => fetch(`http://127.0.0.1:${gateway.port}/${url}`, options);
  expect(await (await get("session")).text()).toBe(gateway.scope + ",ok");
  return {
    ...gateway, get,
    async read(action, path) {
      gateway.arm(action);
      const response = await get(path + "/" + gateway.scope);
      return [response.status, await response.text()];
    },
  };
}

it("serves different catalog responses and recovery on one backend", async () => {
  const shared = await sharedCheckout({ firstBatch: 4 });
  active.push(shared);
  const runs = await Promise.all(variants.map((variant) => start(shared, variant)));
  const [control, empty, server, loss] = runs;
  expect(await Promise.all(runs.map((run) => run.read("lookup", "catalog")))).toEqual([
    [200, "042 / 100"], [200, "empty"], [500, "unavailable"], [200, "042 / 100"],
  ]);
  await expect(loss.read("payment", "payment")).rejects.toThrow();
  expect(await Promise.all([control.read("payment", "payment"), server.read("retry", "catalog"),
    loss.read("recover", "payment")])).toEqual([[200, "ok"], [200, "042 / 100"], [200, "ok"]]);
  expect(empty.state().events).toHaveLength(1);
  expect(runs.every((run) => !run.state().pending && !run.state().rejected)).toBe(true);
  expect(runs.map((run) => run.verifyReceipts())).toEqual([2, 1, 2, 2]);
  expect(shared.state()).toEqual({ sessions: 4, tickets: 0, queued: 0, peakQueued: 4, received: 7, unmatched: 0, refused: 0 });
});

it("refuses crossed routes and direct access without poisoning the other session", async () => {
  const shared = await sharedCheckout();
  active.push(shared);
  const a = await start(shared, "control");
  const b = await start(shared, "empty");
  a.arm("lookup");
  const path = "catalog/" + b.scope;
  expect((await a.get(path)).status).toBe(404);
  for (const method of ["GET", "POST"]) {
    const response = await fetch(`http://127.0.0.1:${shared.port}/${path}`, { method });
    expect(response.status).toBe(403);
  }
  expect(a.state().events).toEqual([]);
  expect(() => a.verifyReceipts()).toThrow();
  expect(shared.state().refused).toBe(2);
  expect(await b.read("lookup", "catalog")).toEqual([200, "empty"]);
});

it("accepts out-of-order deliveries and rejects crossed or repeated messages", async () => {
  const channel = new MessageChannel();
  const shared = await sharedCheckout({ channel, firstBatch: 2 });
  active.push(shared);
  const pending = [];
  const send = channel.port1.postMessage.bind(channel.port1);
  vi.spyOn(channel.port1, "postMessage").mockImplementation((message) => pending.push(message));
  const a = shared.open(randomUUID(), "empty");
  const b = shared.open(randomUUID(), "server");
  const results = Promise.all([a.request("catalog"), b.request("catalog")]);
  await vi.waitFor(() => expect(pending).toHaveLength(2));
  const [first, second] = pending;
  send(null);
  send({ ...first, scope: second.scope });
  send({ ...second, path: "payment" });
  send(second);
  send(second);
  send(first);
  const [empty, error] = await results;
  expect(empty.body).toBe("empty");
  expect(error.status).toBe(500);
  expect(shared.state()).toMatchObject({ queued: 0, received: 2, unmatched: 4 });
  expect(() => a.verify([error])).toThrow();
  expect(() => b.verify([])).toThrow();
  expect(a.verify([empty])).toBe(1);
  expect(b.verify([error])).toBe(1);
});

it("revokes queued work and ignores a late receipt after a scope is reopened", async () => {
  const channel = new MessageChannel();
  const shared = await sharedCheckout({ channel });
  active.push(shared);
  const scope = randomUUID();
  const a = shared.open(scope, "server");
  const { promise, resolve } = Promise.withResolvers();
  vi.spyOn(channel.port1, "postMessage").mockImplementationOnce(resolve);
  const rejected = expect(a.request("catalog")).rejects.toThrow();
  const late = await promise;
  await expect(a.request("catalog")).rejects.toThrow("busy");
  a.close();
  await rejected;
  const b = shared.open(scope, "control");
  const delivered = once(channel.port2, "message");
  channel.port1.postMessage(late);
  await delivered;
  expect(b.verify([])).toBe(0);
  expect((await b.request("catalog")).status).toBe(200);
  expect(shared.state()).toMatchObject({ queued: 0, tickets: 0, received: 1, unmatched: 1 });
});

it("rejects missing, foreign, stale and modified responses even with the same HTTP status", () => {
  const receipt = { id: randomUUID(), scope: randomUUID(), event: { path: "payment", status: 200, body: "ok" } };
  expect(() => verifyResponse(null, 200, receipt)).toThrow();
  expect(() => verifyResponse(receipt, 500, receipt)).toThrow();
  for (const change of [{ scope: randomUUID() }, { id: randomUUID() }, { event: { ...receipt.event, body: "empty" } }]) {
    expect(() => verifyResponse(receipt, 200, { ...receipt, ...change })).toThrow();
  }
});
