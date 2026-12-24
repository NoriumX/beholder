import { randomUUID } from "node:crypto";
import { once } from "node:events";
import { expect, it } from "vitest";
import { receiver } from "./receiver.mjs";

const path = "/.well-known/beholder-lab/simulate";
const body = JSON.stringify({ orderId: "demo-42" });
const headers = (run) => ({ "x-beholder-lab-run": run });

it("binds the stored order to its receipt and never confirms a stop during commit", async ({ onTestFinished }) => {
  const committing = Promise.withResolvers(), finish = Promise.withResolvers();
  const rows = new Map();
  const server = await receiver(async (_, run, { orderId, receiptId, commit }) => {
    commit();
    committing.resolve();
    await finish.promise;
    rows.set(run, { orderId, receiptId });
  }, "orders", (id) => rows.get(id) ?? null);
  onTestFinished(() => server.close());
  const url = server.routes.routes[0].target + path;
  const run = randomUUID();
  const get = (suffix) => fetch(url + suffix, { headers: headers(run) });
  expect((await get("/delivery")).status).toBe(403);
  await get("");
  expect((await (await get("/delivery")).json()).delivery).toBeNull();
  const post = fetch(url, { method: "POST", headers: headers(run), body });
  await committing.promise;
  expect((await fetch(url + "/cancel", { method: "POST", headers: headers(run) })).status).toBe(409);
  finish.resolve();
  const receiptId = (await post).headers.get("x-beholder-lab-receipt");
  expect(receiptId).toBeTruthy();
  expect(await (await get("/delivery")).json()).toMatchObject({ runId: run, delivery: { orderId: "demo-42", receiptId } });
});

it("keeps named receivers independent even with identical run and order IDs", async ({ onTestFinished }) => {
  const run = randomUUID();
  const servers = await Promise.all(["east", "west"].map((name) => receiver(undefined, name)));
  for (const server of servers) onTestFinished(() => server.close());
  const [east, west] = servers.map(({ routes }) => routes.routes[0].target + path);
  const state = async (url) => (await fetch(url, { headers: headers(run) })).json();
  const submit = (url) => fetch(url, { method: "POST", headers: headers(run), body });
  expect(east).not.toBe(west);
  expect(await state(east)).toMatchObject({ environment: "east", accepted: 0 });
  expect(await state(west)).toMatchObject({ environment: "west", accepted: 0 });
  expect((await submit(east)).status).toBe(200);
  expect(await state(west)).toMatchObject({ pending: 0, accepted: 0, receiptId: null });
  expect((await submit(west)).status).toBe(200);
  expect((await state(west)).receiptId).not.toEqual((await state(east)).receiptId);
});

it.for(["first", "second"])("cancels only the %s queued delivery and never retracts a receipt", async (position, { onTestFinished }) => {
  const started = [Promise.withResolvers(), Promise.withResolvers()];
  const finish = Promise.withResolvers();
  const a = randomUUID(), b = randomUUID();
  const server = await receiver(async (signal, id) => {
    started[id === a ? 0 : 1].resolve();
    if (id === a) await once(signal, "abort");
    else await finish.promise;
  });
  onTestFinished(() => server.close());
  const url = server.routes.routes[0].target + path;
  const state = async (run) => (await fetch(url, { headers: headers(run) })).json();
  const submit = (run) => fetch(url, { method: "POST", headers: headers(run), body });
  const stop = (run) => fetch(url + "/cancel", { method: "POST", headers: headers(run) });
  expect((await stop(a)).status).toBe(403);
  const order = position === "first" ? [a, b] : [b, a];
  const deliveries = new Map();
  for (const id of order) {
    expect(await state(id)).toMatchObject({ canCancel: true, cancelled: false });
    deliveries.set(id, submit(id));
    await started[id === a ? 0 : 1].promise;
  }
  for (const id of [a, b]) expect(await state(id)).toMatchObject({ pending: 1, accepted: 0 });
  expect((await stop(a)).status).toBe(200);
  expect((await deliveries.get(a)).status).toBe(409);
  expect((await submit(a)).status).toBe(409);
  expect(await state(a)).toMatchObject({ cancelled: true, pending: 0, accepted: 0, receiptId: null });
  expect(await state(b)).toMatchObject({ cancelled: false, pending: 1, accepted: 0 });
  finish.resolve();
  const reply = await deliveries.get(b);
  expect(reply.status).toBe(200);
  expect((await stop(b)).status).toBe(409);
  expect(await state(b)).toMatchObject({
    cancelled: false, pending: 0, accepted: 1, receiptId: reply.headers.get("x-beholder-lab-receipt"),
  });
});

it("keeps the same synthetic order and outstanding work isolated by run", async ({ onTestFinished }) => {
  const slow = Promise.withResolvers();
  const started = Promise.withResolvers();
  let first = true;
  const server = await receiver(() => {
    if (first) {
      first = false;
      started.resolve();
      return slow.promise;
    }
  });
  onTestFinished(() => server.close());
  const url = server.routes.routes[0].target + path;
  const state = async (run) => (await fetch(url, { headers: headers(run) })).json();
  const submit = (run) => fetch(url, { method: "POST", headers: headers(run), body });
  const a = randomUUID(), b = randomUUID();
  for (const id of [a, b]) expect(await state(id)).toMatchObject({ runId: id, pending: 0, accepted: 0, receiptId: null });
  const pending = submit(a);
  await started.promise;
  expect(await state(a)).toMatchObject({ pending: 1, accepted: 0 });
  expect((await submit(a)).status).toBe(409);
  const fast = await submit(b);
  expect(fast.status).toBe(200);
  expect(await state(b)).toMatchObject({ pending: 0, accepted: 1, receiptId: fast.headers.get("x-beholder-lab-receipt") });
  slow.resolve();
  const late = await pending;
  expect(late.headers.get("x-beholder-lab-run")).toBe(a);
  expect(late.headers.get("x-beholder-lab-receipt")).not.toEqual(fast.headers.get("x-beholder-lab-receipt"));
  expect((await submit(b)).status).toBe(409);
  expect(await state(a)).toMatchObject({ pending: 0, accepted: 1, receiptId: late.headers.get("x-beholder-lab-receipt") });
});

it("refuses unscoped writes, extra fields, unsimulated endpoints and reused IDs", async ({ onTestFinished }) => {
  const server = await receiver();
  onTestFinished(() => server.close());
  const base = server.routes.routes[0].target;
  const run = randomUUID();
  const request = { method: "POST", headers: headers(run), body };
  expect((await fetch(base + path, { method: "POST", body })).status).toBe(403);
  expect((await fetch(base + path, request)).status).toBe(403);
  await fetch(base + path, { headers: headers(run) });
  expect((await fetch(base + "/cart/submit", request)).status).toBe(403);
  for (const payload of ["{}", '{"orderId":"demo-42","total":1}', '{"orderId":"other"}', "x".repeat(257)]) {
    expect((await fetch(base + path, { ...request, body: payload })).status).toBe(400);
  }
  expect((await fetch(base + path, request)).status).toBe(200);
  expect((await fetch(base + path, request)).status).toBe(409);
});
