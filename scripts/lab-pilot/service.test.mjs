import { afterEach, expect, it } from "vitest";
import { checkoutService, variants } from "./service.mjs";

const active = new Set();
afterEach(async () => {
  await Promise.all([...active].map((s) => s.close()));
  active.clear();
});

async function request(s, path, method = "GET") {
  const res = await fetch(`http://127.0.0.1:${s.port}/${path}`, { method });
  return [res.status, await res.text()];
}

async function start(variant) {
  const s = await checkoutService(variant);
  active.add(s);
  expect(await request(s, "session")).toEqual([200, s.scope + ",ok"]);
  return s;
}

it("keeps concurrent faults, counters, ports and shutdown independent", async () => {
  const services = await Promise.all(variants.map(start));
  const [control, empty, server, loss] = services;
  expect(new Set(services.map((s) => s.port)).size).toBe(4);
  expect(new Set(services.map((s) => s.scope)).size).toBe(4);
  async function lookup(s) {
    s.arm("lookup");
    return request(s, "catalog/" + s.scope);
  }
  expect(await Promise.all(services.map(lookup))).toEqual([
    [200, "042 / 100"], [200, "empty"], [500, "unavailable"], [200, "042 / 100"],
  ]);
  await empty.close();
  active.delete(empty);
  loss.arm("payment");
  await expect(request(loss, "payment/" + loss.scope)).rejects.toThrow();
  expect(loss.state().dropped).toBeGreaterThan(0);
  control.arm("payment");
  expect(await request(control, "payment/" + control.scope)).toEqual([200, "ok"]);
  expect(await lookup(server)).toEqual([200, "042 / 100"]);
  loss.arm("recover");
  expect(await request(loss, "payment/" + loss.scope)).toEqual([200, "ok"]);
  expect(services.map((s) => s.state().events.length)).toEqual([2, 1, 2, 2]);
  expect(services.every((s) => s.state().rejected === 0)).toBe(true);
});

it("rejects crossed scopes, repeated sessions, unarmed requests and writes", async () => {
  const [a, b] = await Promise.all([start("control"), start("empty")]);
  a.arm("lookup");
  expect((await request(a, "catalog/" + b.scope))[0]).toBe(404);
  expect((await request(a, "session"))[0]).toBe(404);
  expect((await request(a, "catalog/" + a.scope, "POST"))[0]).toBe(405);
  expect((await request(a, "payment/" + a.scope))[0]).toBe(404);
  expect(a.state()).toMatchObject({ rejected: 4, events: [] });
  expect(() => a.arm("save")).toThrow();
  expect(b.state()).toMatchObject({ rejected: 0, events: [] });
});
