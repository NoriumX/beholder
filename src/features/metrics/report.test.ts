import { describe, expect, it } from "vitest";
import { outside, segments } from "./charts";
import { clock, endpointName, narrow, percent, pickedVisit, type EndpointStat } from "./report";

const visits = [
  { screen: "HOME", from: 0, to: 4_000 },
  { screen: "CART", from: 4_000, to: 9_000 },
  { screen: "HOME", from: 9_000, to: 12_000 },
];

describe("endpointName", () => {
  it("adds the host or the method only to tell equal paths apart", () => {
    const of = (method: string, host: string, path: string) => ({ method, host, path }) as EndpointStat;
    const list = [of("GET", "a.dev", "/"), of("GET", "b.dev", "/"), of("GET", "a.dev", "/cart"), of("POST", "a.dev", "/cart"), of("GET", "a.dev", "/me")];
    expect(list.map((e) => endpointName(e, list))).toEqual(["a.dev/", "b.dev/", "GET /cart", "POST /cart", "/me"]);
  });
});

describe("narrow", () => {
  it("asks for one visit, and leaves the open one without an end", () => {
    expect(narrow(visits, { screen: "CART", from: 4_000 })).toEqual({ range: [4_000, 9_000] });
    expect(narrow(visits, { screen: "HOME", from: 9_000 })).toEqual({ range: [9_000, Number.MAX_SAFE_INTEGER] });
  });

  it("asks for every visit to a screen, or the whole session", () => {
    expect(narrow(visits, { screen: "HOME", from: null })).toEqual({ screen: "HOME" });
    expect(narrow(visits, null)).toEqual({});
    expect(narrow([], { screen: "HOME", from: 0 })).toEqual({});
  });

  it("follows a visit when the device clock correction moves it", () => {
    expect(pickedVisit(visits, { screen: "HOME", from: 8_960 })).toBe(visits[2]);
    expect(pickedVisit(visits, { screen: "HOME", from: 30 })).toBe(visits[0]);
  });
});

describe("chart shapes", () => {
  it("dims what is outside the picked ranges", () => {
    expect(outside([], 10)).toEqual([]);
    expect(outside([[2, 4], [6, 8]], 10)).toEqual([[0, 2], [4, 6], [8, 10]]);
    expect(outside([[6, Number.MAX_SAFE_INTEGER]], 10)).toEqual([[0, 6]]);
  });

  it("breaks a line where there is no data", () => {
    expect(segments([null, 3, 4, null, 0])).toEqual([{ from: 1, values: [3, 4] }, { from: 4, values: [0] }]);
  });
});

describe("numbers", () => {
  it("never rounds a small failure rate away", () => {
    expect([percent(0, 10), percent(1, 5_000), percent(4_999, 5_000), percent(1, 8), percent(5, 5)]).toEqual(["0%", "<0.1%", ">99.9%", "13%", "100%"]);
  });

  it("reads the session clock", () => {
    expect([clock(0), clock(61_400), clock(605_000)]).toEqual(["0:00", "1:01", "10:05"]);
  });
});
