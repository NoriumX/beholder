import { describe, expect, it } from "vitest";
import type { HttpExchange } from "../../store/types";
import {
  addressOf, answerOf, canRepeat, describeMock, deviceChoices, emptyJson, filtersFor, formFrom, formOf, isMocked, joinPath, kindOf, mockFor, mockFrom, mockId, pasted, pathChoices, prettyJson, problemOf,
  realAnswer, rivals, sectionsOf, splitPath,
} from "./mocks";
import type { Mock, MockEntry } from "./types";

const ORDERS = '{"orders":[{"id":9007199254740993,"tags":["a","]"]}],"total":1.50}';

function exchange(patch: { method?: string; host?: string; path?: string; status?: number | null; text?: string; sent?: string; truncated?: boolean; binary?: boolean; mock?: string } = {}): HttpExchange {
  const { method = "GET", host = "api.example.test", path = "/v1/orders", status = 200, text = ORDERS } = patch;
  const body = (value: string) => ({ mime: "application/json", size: value.length, truncated: patch.truncated ?? false, text: value, is_binary: patch.binary ?? false });
  return {
    id: 1,
    request: {
      method, host, path: path.split("?")[0], url: `https://${host}${path}`, headers: [], body: patch.sent ? body(patch.sent) : null, started_at: 1,
      routed: patch.mock ? { route_id: `mock:${patch.mock}`, target: "mock" } : null,
    },
    response: status === null ? null : { status, headers: [], body: body(text), ended_at: 2 },
    error: null,
    timing: { ttfb_ms: null, download_ms: null, total_ms: null },
    protocol: "HTTP/1.1",
  };
}

function made(ex: HttpExchange, patch: Partial<ReturnType<typeof formFrom>> = {}): Mock {
  const form = { ...formFrom(ex), ...patch };
  return mockFrom(form, null, mockId(form.method, splitPath(form.path).path, []));
}

describe("mock from a request", () => {
  it("starts from the real answer without losing any digit", () => {
    const mock = made(exchange({ path: "/v1/orders?page=2" }));
    expect(mock).toMatchObject({ id: "v1-orders", method: "GET", path: "/v1/orders", query: {}, host: "api.example.test", status: 200, enabled: true, then: [] });
    expect(mock.json).toContain("9007199254740993");
    expect(mock.json).toContain("1.50");
    expect(JSON.parse(mock.json)).toEqual(JSON.parse(ORDERS));
  });

  it("says why the JSON starts empty", () => {
    expect(answerOf(exchange())).toMatchObject({ note: null });
    for (const [patch, words] of [
      [{ status: null }, "no answer"],
      [{ text: "" }, "no content"],
      [{ truncated: true }, "too long"],
      [{ text: "<html>" }, "not JSON"],
      [{ binary: true }, "not JSON"],
    ] as const) {
      expect(answerOf(exchange(patch))).toMatchObject({ json: null, note: expect.stringContaining(words) });
      expect(formFrom(exchange(patch)).json).toBe("{}");
    }
  });

  it("does not keep a status that carries no content", () => {
    expect([204, 304, 101, 404].map((status) => formFrom(exchange({ status })).status)).toEqual(["200", "200", "200", "404"]);
  });

  it("tells GraphQL operations apart", () => {
    const orders = exchange({ method: "POST", path: "/graphql", sent: '{"operationName":"GetOrders","query":"..."}' });
    const profile = exchange({ method: "POST", path: "/graphql", sent: '{"operationName":"GetProfile","query":"..."}' });
    const mock = made(orders);
    expect(mock.body_contains).toBe('"GetOrders"');
    expect(mockFor([mock], orders)).toBe(mock);
    expect(mockFor([mock], profile)).toBeNull();
  });
});

describe("what the app gets", () => {
  it("empties the lists and keeps the rest", () => {
    expect(JSON.parse(emptyJson(ORDERS))).toEqual({ orders: [], total: 1.5 });
    expect(emptyJson('[{"id":1},[2]]')).toBe("[]");
    expect(emptyJson('{"id":1}')).toBe("{}");
    expect(emptyJson("not json")).toBe("{}");
    expect(prettyJson('{"a":{},"b":[],"c":"x, {y}"}')).toBe('{\n  "a": {},\n  "b": [],\n  "c": "x, {y}"\n}');
  });

  it("builds each choice and reads it back", () => {
    const real = prettyJson(ORDERS);
    for (const [patch, words] of [
      [{ kind: "own" }, "Your answer"],
      [{ kind: "own", status: "201" }, "Your answer, 201"],
      [{ kind: "empty" }, "Empty"],
      [{ kind: "error", errorStatus: "503" }, "Error 503, then works"],
      [{ kind: "error", once: false }, "Error 500"],
      [{ kind: "offline" }, "No connection"],
    ] as const) {
      const mock = made(exchange(), patch);
      expect(kindOf(mock)).toBe(patch.kind);
      expect(describeMock(mock)).toBe(words);
      const again = formOf(mock, real);
      expect(again).toMatchObject(patch);
      expect(mockFrom(again, mock, mock.id)).toEqual(mock);
    }
    expect(made(exchange(), { kind: "error" }).then).toEqual([{ status: 200, json: real, lost: false, base: false }]);
  });

  it("keeps the later answers that an agent wrote", () => {
    const then = [{ status: 202, json: "{}", lost: false, base: false }, { status: 200, json: "[1]", lost: false, base: false }];
    const mock = { ...made(exchange()), then };
    expect(describeMock(mock)).toBe("Your answer, 3 answers in order");
    expect(mockFrom({ ...formOf(mock, null), json: "[]" }, mock, mock.id).then).toEqual(then);
    expect(mockFrom({ ...formOf(mock, null), kind: "empty" }, mock, mock.id).then).toEqual([]);
  });

  it("offers to start again only after a sequence moved", () => {
    const mock = made(exchange(), { kind: "error" });
    expect([0, 1].map((hits) => canRepeat({ ...mock, hits }))).toEqual([false, true]);
    expect(canRepeat({ ...mock, enabled: false, hits: 1 })).toBe(false);
    expect(canRepeat({ ...made(exchange()), hits: 3 })).toBe(false);
  });
});

describe("when it answers", () => {
  it("offers only the choices that change something", () => {
    expect(pathChoices("/v1/orders")).toEqual([]);
    expect(pathChoices("/v1/orders?page=2").map((c) => c.path)).toEqual(["/v1/orders", "/v1/orders?page=2"]);
    expect(pathChoices("/v1/clients/7110312371/orders")).toEqual([
      { label: "Only this one", path: "/v1/clients/7110312371/orders" },
      { label: "Any id", path: "/v1/clients/*/orders" },
    ]);
  });

  it("reads the parameters and the port from a captured request", () => {
    expect(addressOf(exchange({ host: "api.example.test:8443", path: "/v1/orders?page=2" }).request)).toEqual({ host: "api.example.test", path: "/v1/orders?page=2" });
    expect(made(exchange({ host: "api.example.test:8443" })).host).toBe("api.example.test");
  });

  it("reads parameters from the path and writes them back", () => {
    const split = splitPath("/v1/orders?name=Ana%20Ruiz&note=a%26b");
    expect(split).toEqual({ path: "/v1/orders", query: { name: "Ana Ruiz", note: "a&b" } });
    expect(splitPath(joinPath(split))).toEqual(split);
  });

  it("takes a full URL", () => {
    expect(pasted("https://api.example.test/v1/orders?page=2")).toEqual({ path: "/v1/orders?page=2", host: "api.example.test" });
    expect(pasted("/v1/orders")).toEqual({ path: "/v1/orders" });
    expect(pasted("https://")).toEqual({ path: "https://" });
  });

  it("finds the mock of a request", () => {
    const any = { ...made(exchange()), id: "any", host: null, path: "/v1/clients/*" };
    const page = { ...made(exchange()), id: "page", query: { page: "2" } };
    const mocks = [any, page];
    expect(mockFor(mocks, exchange({ path: "/v1/clients/7" }))?.id).toBe("any");
    expect(mockFor(mocks, exchange({ path: "/v1/orders?page=2" }))?.id).toBe("page");
    expect(mockFor(mocks, exchange({ path: "/v1/orders?page=3" }))).toBeNull();
    expect(mockFor(mocks, exchange({ path: "/v1/orders?page=2", method: "POST" }))).toBeNull();
    expect(mockFor(mocks, exchange({ path: "/v1/orders?page=2", host: "other.test" }))).toBeNull();
    expect(mockFor(mocks, exchange({ path: "/gone", mock: "any" }))?.id).toBe("any");
    expect(mockFor([{ ...page, enabled: false }, { ...page, id: "live" }], exchange({ path: "/v1/orders?page=2" }))?.id).toBe("live");
    expect([exchange({ mock: "any" }), exchange()].map(isMocked)).toEqual([true, false]);
  });

  it("recovers the last good real answer", () => {
    const mock = made(exchange());
    const seen = [exchange({ text: '{"n":1}' }), exchange({ text: '{"n":2}' }), exchange({ text: '{"n":3}', status: 500 }), exchange({ text: '{"n":4}', mock: mock.id })];
    expect(JSON.parse(realAnswer(seen, mock) ?? "")).toEqual({ n: 2 });
    expect(realAnswer([exchange({ path: "/other" })], mock)).toBeNull();
  });

  it("notices another mock for the same request and device", () => {
    const mock = made(exchange());
    const other = { ...mock, id: "other" };
    expect(rivals(mock, other)).toBe(true);
    expect(rivals(mock, mock)).toBe(false);
    expect(rivals(mock, { ...other, path: "/V1/Orders" })).toBe(true);
    expect(rivals(mock, { ...other, query: { page: "2" } })).toBe(false);
    expect(rivals(mock, { ...other, body_contains: "7" })).toBe(false);
    expect(rivals(mock, { ...other, devices: ["a"] })).toBe(false);
    expect(rivals({ ...mock, devices: ["a", "b"] }, { ...other, devices: ["b"] })).toBe(true);
    expect(rivals({ ...mock, devices: ["a"] }, { ...other, devices: ["b"] })).toBe(false);
  });

  it("gives each mock its own short id", () => {
    expect(mockId("GET", "/", [])).toBe("root");
    expect(mockId("POST", "/V1/Orders/*", ["post-v1-orders"])).toBe("post-v1-orders-2");
    expect(mockId("GET", `/${"a-".repeat(80)}`, []).length).toBeLessThanOrEqual(56);
    expect(mockId("GET", `/${"a-".repeat(80)}`, [])).toMatch(/^[a-z0-9][a-z0-9-]*$/);
  });
});

describe("what stops the save", () => {
  it("names the field to fix, only when it is used", () => {
    const form = formFrom(exchange());
    expect(problemOf(form)).toBeNull();
    expect(problemOf({ ...form, path: "orders" })?.field).toBe("path");
    expect(problemOf({ ...form, status: "99" })?.field).toBe("status");
    expect(problemOf({ ...form, json: "{" })?.field).toBe("json");
    expect(problemOf({ ...form, kind: "error", errorStatus: "200" })?.field).toBe("errorStatus");
    expect(problemOf({ ...form, kind: "error", once: false, json: "{", status: "" })).toBeNull();
    expect(problemOf({ ...form, kind: "offline", json: "{" })).toBeNull();
  });
});

describe("the table", () => {
  const entry = (id: string, patch: Partial<MockEntry> = {}): MockEntry => ({ ...made(exchange()), id, hits: 0, ...patch });
  const mocks = [
    entry("a", { host: "b.test", group: "No orders" }),
    entry("b", { host: null, devices: ["Pixel_9", "ABC"], enabled: false }),
    entry("c", { host: "a.test", devices: ["ABC"], status: 500 }),
  ];
  const seen = (by: Parameters<typeof sectionsOf>[1]) => sectionsOf(mocks, by, (id) => (id === "ABC" ? "Phone" : id)).map((s) => [s.label, s.mocks.map((m) => m.id).join()]);

  it("arranges the same mocks in four ways", () => {
    expect(seen("service")).toEqual([["a.test", "c"], ["b.test", "a"], ["Any server", "b"]]);
    expect(seen("group")).toEqual([["No orders", "a"], ["No group", "b,c"]]);
    expect(seen("device")).toEqual([["Phone", "b,c"], ["Pixel_9", "b"], ["All devices", "a"]]);
    expect(seen("none")).toEqual([["", "a,b,c"]]);
  });

  it("offers only the filters that narrow the table", () => {
    const names = (list: MockEntry[], device: Parameters<typeof filtersFor>[1] = null) => filtersFor(list, device).map((f) => `${f.label} ${f.count}`);
    expect(names(mocks)).toEqual(["On 2", "Off 1", "Errors 1"]);
    expect(names([mocks[0]])).toEqual([]);
    expect(names(mocks, { ids: ["Pixel_9", "emulator-5554"], label: "Pixel 9" })).toContain("For Pixel 9 2");
  });

  it("keeps a device that is no longer there", () => {
    const avds = [{ name: "Pixel_9", running: false }, { name: "Pixel_10", running: true }];
    const phones = [{ serial: "ABC", is_emulator: false, model: "SM S911B" }, { serial: "emulator-5554", is_emulator: true, model: null }];
    expect(deviceChoices(avds, phones, ["Old_AVD", "ABC", "Old_AVD"])).toEqual([
      { id: "Pixel_10", label: "Pixel 10", on: true },
      { id: "ABC", label: "SM S911B", on: true },
      { id: "Pixel_9", label: "Pixel 9", on: false },
      { id: "Old_AVD", label: "Old AVD", on: false },
    ]);
  });
});

it("preserves bounded delays when editing a one-time failure and a recovery", () => {
  const form = { ...formFrom(exchange()), kind: "error" as const, once: true, delay: "250" };
  const saved = mockFrom(form, null, "slow");
  saved.then[0].delay_ms = 10;
  expect(mockFrom(formOf(saved, null), saved, saved.id)).toMatchObject({ delay_ms: 250, then: [{ delay_ms: 10 }] });
  for (const delay of ["-1","60001","1.2"]) expect(problemOf({ ...form, delay })?.field).toBe("delay");
});
