import { createHash, randomBytes, randomUUID } from "node:crypto";
import { afterEach, expect, it, vi } from "vitest";
import { syntheticIdentity } from "./identity.mjs";
import { checkoutService } from "./service.mjs";

const callback = "http://127.0.0.1:49000/callback";
const active = new Set();

afterEach(async () => {
  vi.restoreAllMocks();
  await Promise.all([...active].map((s) => s.close()));
  active.clear();
});

async function client() {
  const identity = await syntheticIdentity(callback);
  active.add(identity);
  const origin = `http://127.0.0.1:${identity.port}`;
  const verifier = randomBytes(32).toString("base64url");
  const state = randomUUID();
  const binding = { client_id: identity.clientId, redirect_uri: callback };
  function authorize(fields = {}, extra = "") {
    const params = new URLSearchParams({
      ...binding, response_type: "code", state, scope: "lab.preview",
      code_challenge_method: "S256", code_challenge: createHash("sha256").update(verifier).digest("base64url"),
      ...fields,
    });
    return fetch(`${origin}/authorize?${params}${extra}`, { redirect: "manual" });
  }
  return {
    identity, authorize,
    async code() {
      const res = await authorize();
      expect(res.status).toBe(302);
      expect(res.headers.get("cache-control")).toBe("no-store");
      const url = new URL(res.headers.get("location"));
      expect(url.origin + url.pathname).toBe(callback);
      expect(url.searchParams.get("state")).toBe(state);
      return url.searchParams.get("code");
    },
    exchange(code, fields = {}) {
      const body = new URLSearchParams({ ...binding, grant_type: "authorization_code", code, code_verifier: verifier, ...fields });
      return fetch(origin + "/token", { method: "POST", body });
    },
    profile(token) {
      return fetch(origin + "/userinfo", { headers: { Authorization: `Bearer ${token}` } });
    },
  };
}

it("keeps parallel authorizations independent and redeems each code once", async () => {
  const [a, b] = await Promise.all([client(), client()]);
  const [first, second] = await Promise.all([a.code(), b.code()]);
  expect((await b.exchange(first)).status).toBe(400);
  expect((await a.exchange(first, { code_verifier: randomBytes(32).toString("base64url") })).status).toBe(400);
  const results = await Promise.all([a.exchange(first), a.exchange(first)]);
  expect(results.map((r) => r.status).sort()).toEqual([200, 400]);
  const one = results.find((r) => r.ok);
  const left = (await one.json()).access_token;
  const right = (await (await b.exchange(second)).json()).access_token;
  expect((await b.profile(left)).status).toBe(401);
  const profiles = await Promise.all([a.profile(left), b.profile(right)]);
  expect(profiles.map((r) => r.status)).toEqual([200, 200]);
  const accounts = await Promise.all(profiles.map((r) => r.json()));
  expect(accounts.every(({ sub }) => typeof sub === "string" && sub.length > 0)).toBe(true);
  expect(accounts[0].sub === accounts[1].sub).toBe(false);
  active.delete(a.identity);
  await a.identity.close();
  expect(a.identity.accepts(`Bearer ${left}`)).toBe(false);
  expect((await b.profile(right)).status).toBe(200);
});

it("rejects external callbacks, ambiguous requests, widened scopes and unbound codes", async () => {
  for (const value of ["https://example.test/callback", "http://127.0.0.1:49000/callback?next=x", "http://127.0.0.1/callback"]) {
    await expect(syntheticIdentity(value)).rejects.toThrow("loopback");
  }
  const c = await client();
  for (const fields of [{ redirect_uri: callback + "/other" }, { client_id: randomUUID() }, { scope: "submit" },
    { state: "" }, { code_challenge_method: "plain" }, { response_type: "token" }]) {
    expect((await c.authorize(fields)).status).toBe(400);
  }
  expect((await c.authorize({}, "&scope=lab.preview")).status).toBe(400);
  const code = await c.code();
  expect((await c.authorize()).status).toBe(409);
  expect((await c.exchange(code, { redirect_uri: callback + "/other" })).status).toBe(400);
  expect((await c.exchange(code, { client_id: randomUUID() })).status).toBe(400);
  expect((await c.exchange(code, { grant_type: "password" })).status).toBe(400);
});

it("expires pending codes and active sessions independently", async () => {
  const c = await client();
  const start = Date.now();
  const clock = vi.spyOn(Date, "now").mockReturnValue(start);
  const first = await c.code();
  clock.mockReturnValue(start + 60000);
  expect((await c.exchange(first)).status).toBe(400);
  const response = await c.exchange(await c.code());
  const { access_token, expires_in } = await response.json();
  expect((await c.profile(access_token)).status).toBe(200);
  clock.mockReturnValue(start + 60000 + expires_in * 1000);
  expect((await c.profile(access_token)).status).toBe(401);
});

it("requires the run's identity for each checkout read without consuming another run's step", async () => {
  await expect(checkoutService("control", false, undefined, null)).rejects.toThrow("Invalid checkout identity");
  async function open() {
    const c = await client();
    const service = await checkoutService("control", false, undefined, c.identity);
    active.add(service);
    const exchange = await c.exchange(await c.code());
    const token = (await exchange.json()).access_token;
    function read(path, bearer) {
      const headers = bearer ? { Authorization: `Bearer ${bearer}` } : {};
      return fetch(`http://127.0.0.1:${service.port}/${path}`, { headers });
    }
    return { service, read, token, identity: c.identity };
  }
  const [a, b] = await Promise.all([open(), open()]);
  expect((await a.read("session")).status).toBe(401);
  expect((await b.read("session", a.token)).status).toBe(401);
  await Promise.all([a, b].map(async ({ service, read, token }) => {
    expect((await read("session", token)).status).toBe(200);
    service.arm("lookup");
    expect((await read("catalog/" + service.scope)).status).toBe(401);
    expect((await read("catalog/" + service.scope, token)).status).toBe(200);
    service.arm("payment");
  }));
  active.delete(a.identity);
  await a.identity.close();
  expect((await a.read("payment/" + a.service.scope, a.token)).status).toBe(401);
  expect((await b.read("payment/" + b.service.scope, a.token)).status).toBe(401);
  expect((await b.read("payment/" + b.service.scope, b.token)).status).toBe(200);
  expect(a.service.state().events.map((e) => e.path)).toEqual(["catalog"]);
  expect(b.service.state().events.map((e) => e.path)).toEqual(["catalog", "payment"]);
});
