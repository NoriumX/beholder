import { describe, expect, it } from "vitest";
import { answerId, asKind, emptied, groupStates, isClean, joinPath, kindOf, problemOf, repliesOf, rowsOf, splitPath, stepsOf, summaryOf, withReplies, type Kind } from "./answers";
import type { Answer, DataFolder, DataState } from "./types";

const answer = (id: string, json: string, extra: Partial<Answer> = {}): Answer => ({
  id, method: "GET", path: `/v1/${id}`, query: {}, host: null, body_contains: null, status: 200, json, lost: false, then: [], enabled: true, ...extra,
});

const orders = answer("orders", '{"page":1,"orders":[{"id":7},{"id":8}]}');
const state = (changes: Answer[], extra: Partial<DataState> = {}): DataState => ({ name: "s", title: "S", about: "", group: "", changes, ...extra });
const folder: DataFolder = { dir: "/lab", exists: true, hosts: ["qa.test"], base: [orders, answer("credit", '{"debt":0}')], states: [], problems: [] };

describe("answers", () => {
  it("empties lists and keeps the fields around them", () => {
    expect(emptied({ page: 1, data: { orders: [1], total: 2 } })).toEqual({ page: 1, data: { orders: [], total: 2 } });
    expect(emptied([1])).toEqual([]);
    expect(emptied({ debt: 0 })).toEqual({});
    expect(emptied(3)).toBeNull();
  });

  it("recognizes each case after building it", () => {
    for (const kind of ["empty", "recover", "offline"] as Kind[]) {
      const changed = asKind(kind, orders, orders);
      expect(kindOf({ answer: changed, base: orders, changed: true })).toBe(kind);
    }
    expect(asKind("normal", asKind("offline", orders, orders), orders)).toEqual(orders);
    expect(kindOf({ answer: orders, base: orders, changed: false })).toBe("normal");
    expect(kindOf({ answer: { ...orders, status: 404 }, base: orders, changed: true })).toBe("custom");
    expect(asKind("custom", asKind("offline", orders, orders), orders).json).toBe(orders.json);
  });

  it("keeps the extra steps of an answer written by hand", () => {
    const byHand = { ...orders, status: 500, then: [{ status: 503, json: "{}", lost: false, base: false }, { status: 200, json: "", lost: false, base: true }] };
    expect(kindOf({ answer: byHand, base: orders, changed: true })).toBe("custom");
    expect(asKind("custom", byHand, orders)).toEqual(byHand);
    expect(stepsOf(byHand, orders).map((s) => [s.when, s.status, s.text])).toEqual([
      ["Request 1", 500, "2 items"],
      ["Request 2", 503, "empty object"],
      ["From request 3", 200, "2 items"],
    ]);
  });

  it("says what the app receives in a few words", () => {
    const say = (kind: Kind) => summaryOf(asKind(kind, orders, orders), orders);
    expect(say("normal")).toBe("2 items");
    expect(say("empty")).toBe("Empty list");
    expect(say("recover")).toBe("500, then 2 items");
    expect(say("offline")).toBe("No reply");
    expect(summaryOf({ ...orders, status: 404, json: "{}" }, orders)).toBe("404, empty object");
    expect(summaryOf(answer("a", ""), null)).toBe("No content");
    expect(summaryOf({ ...orders, enabled: false }, orders)).toBe("Turned off");
  });

  it("edits one step and leaves the others as they are", () => {
    const recover = asKind("recover", orders, orders);
    const replies = repliesOf(recover);
    expect(withReplies(recover, replies, orders)).toEqual(recover);
    expect(withReplies(recover, [{ ...replies[0], status: 503 }, replies[1]], orders)).toEqual({ ...recover, status: 503 });
    expect(withReplies(recover, [replies[1]], orders)).toEqual(orders);
  });

  it("explains what stops an answer from being saved", () => {
    expect(problemOf(orders)).toBeNull();
    expect(problemOf({ ...orders, path: "v1" })).toBe("The path must start with /.");
    expect(problemOf({ ...orders, status: 99 })).toBe("Use a status from 200 to 599.");
    expect(problemOf({ ...orders, status: Number.NaN })).toBe("Use a status from 200 to 599.");
    expect(problemOf({ ...orders, json: "{" })).toMatch(/^The JSON is not valid\. /);
    expect(problemOf({ ...orders, then: [{ status: 200, json: "{", lost: false, base: false }] })).toMatch(/not valid in request 2/);
    expect(problemOf({ ...orders, json: "{", lost: true })).toBeNull();
  });

  it("knows when an edit has nothing to save", () => {
    const offline = asKind("offline", orders, orders);
    expect(isClean(orders, { answer: orders, base: orders, changed: false })).toBe(true);
    expect(isClean(offline, { answer: orders, base: orders, changed: false })).toBe(false);
    expect(isClean(orders, { answer: offline, base: orders, changed: true })).toBe(false);
    expect(isClean(orders, { answer: orders, base: orders, changed: true })).toBe(false);
  });

  it("puts the changes of a state over the base and adds its own answers", () => {
    const rows = rowsOf(folder, state([asKind("offline", orders, orders), answer("flags", "{}")]));
    expect(rows.map((r) => [r.answer.id, r.changed, r.base !== null])).toEqual([["orders", true, true], ["credit", false, true], ["flags", true, false]]);
    expect(rowsOf(folder, null).every((r) => !r.changed)).toBe(true);
  });

  it("reads the query from the path and writes it back", () => {
    expect(splitPath(" /v1/orders?page=2&client=Ana%20Ruiz ")).toEqual({ path: "/v1/orders", query: { page: "2", client: "Ana Ruiz" } });
    expect(joinPath({ path: "/v1/orders", query: { page: "2" } })).toBe("/v1/orders?page=2");
    expect(joinPath({ path: "/v1/orders", query: {} })).toBe("/v1/orders");
    const query = { "a&b": "1+1=2 #5 100%" };
    expect(splitPath(joinPath({ path: "/x", query }))).toEqual({ path: "/x", query });
  });

  it("names answers with ids the files accept", () => {
    expect(answerId("GET", "/v1/Orders/*", [])).toBe("v1-orders");
    expect(answerId("POST", "/v1/orders", ["post-v1-orders", "post-v1-orders-2"])).toBe("post-v1-orders-3");
    expect(answerId("GET", "/", [])).toBe("root");
    expect(answerId("GET", `/${"long/".repeat(40)}`, [])).toMatch(/^[a-z0-9][a-z0-9-]{0,55}$/);
  });

  it("finds a state by its name or by a path it changes", () => {
    const states = [
      state([orders], { name: "b", title: "No orders", group: "Orders" }),
      state([], { name: "a", title: "Missions off" }),
      state([], { name: "c", title: "All orders late", group: "Orders" }),
    ];
    const names = (search: string) => groupStates(states, folder.base, search).map((g) => [g.group, ...g.states.map((s) => s.title)]);
    expect(names("")).toEqual([["Orders", "All orders late", "No orders"], ["Other", "Missions off"]]);
    expect(names("/v1/ORD")).toEqual([["Orders", "No orders"]]);
    expect(names("nothing")).toEqual([]);
  });
});
