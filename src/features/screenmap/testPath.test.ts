import { describe, expect, it } from "vitest";
import { element, map, status } from "./fixtures";
import { addCheck, checkError, extendPath, matchesSearch, nextScreens, suggestedName, testError, testPath, trimPath } from "./testPath";

describe("screen map tests", () => {
  it("offers read-only IDs for checks and search without inferring a tap", () => {
    const screen = { ...map.screens[0], elements: [], readOnlyIds: ["order_status"] };
    const path = testPath({ ...status, map: { ...map, screens: [screen] } }, "HOME");
    expect(path[0].check).toEqual({ visible: "order_status", tap: null, equals: "" });
    expect(matchesSearch(screen, "STATUS")).toBe(true);
    expect(addCheck(path, "recheck")[0].check.tap).toBe("");
    expect(checkError({ ...path[0].check, tap: "order_status" }, false, screen)).toContain("read-only");
    const other = { ...map.screens[1], elements: [element("order_status", 1)] };
    expect(testPath({ ...status, map: { ...map, screens: [screen, other] } }, "HOME")[0].check.visible).toBe("");
  });

  it("rechecks a button's text before another tap on the same screen", () => {
    const home = testPath(status, "HOME");
    home[0].check.equals = "View offers";
    const next = addCheck(home, "recheck");
    const id = home[0].check.visible;
    expect(next[0].check).toEqual({ visible: id, tap: id, equals: "View offers" });
    expect(next[1].check).toEqual({ visible: id, tap: null, equals: "" });
    expect(checkError(next[1].check, next[1].requiresText)).toContain("expected text");
    next[1].check.equals = "Add products";
    expect(checkError(next[1].check, next[1].requiresText)).toBeNull();
    expect(trimPath(next)).toEqual(home);
  });

  it("checks a change in place without inventing a transition or a tap target", () => {
    const home = testPath(status, "HOME");
    home[0].check.equals = "Choose a country";
    const repeated = addCheck(home, "tap");
    expect(repeated[0].check).toEqual({ ...home[0].check, tap: "" });
    expect(checkError(repeated[0].check)).toContain("tap");
    expect(repeated[1].check).toEqual({ visible: "", tap: null, equals: "" });
    expect(repeated[1].screen).toBe(home[0].screen);
    expect(trimPath(repeated)).toEqual(home);
    repeated[0].check.tap = { text: "Brasil" };
    repeated[1].check = { visible: "title", equals: "Selecione seu país", tap: null };
    expect(checkError(repeated[0].check)).toBeNull();
    const more = addCheck(repeated, "check");
    expect(more[1].check.tap).toBeNull();
    expect(trimPath(more)).toEqual(repeated);
    for (const text of [" ", "line\nbreak", "{{var:x}}"]) {
      expect(checkError({ ...home[0].check, tap: { text } })).toContain("text");
    }
  });

  it("extends a path through recorded taps and automatic returns, skipping unvisited branches", () => {
    const graph = { ...map, transitions: [...map.transitions, { from: "DETAIL", to: "HOME", count: 1, declared: false, via: [] }] };
    const home = testPath(status, "HOME");
    home[0].check.equals = "Search";
    const options = nextScreens(graph, "HOME");
    expect(options.map((o) => o.screen.name)).toEqual(["DETAIL"]);
    const detail = extendPath(graph, home, options[0]);
    expect(detail[0].check).toMatchObject({ tap: "btn_next", equals: "Search" });
    expect(trimPath(detail)).toEqual(home);
    const loop = extendPath(graph, detail, nextScreens(graph, "DETAIL")[0]);
    expect(loop.map((s) => s.screen.name)).toEqual(["HOME", "DETAIL", "HOME"]);
    expect(loop[1].check.tap).toBeNull();
    expect(trimPath(loop)).toEqual(detail);
  });

  it("keeps the recorded order and never invents a target for a missing landmark", () => {
    const path = testPath(status, "DETAIL");
    expect(path.map((s) => s.screen.name)).toEqual(["HOME", "DETAIL"]);
    expect(path[0].check).toEqual({ visible: "btn_next", tap: "btn_next", equals: "" });
    expect(checkError(path[0].check)).toBeNull();
    expect(checkError(path[1].check)).toContain("visible");
    expect(testPath(status, "HOME")[0].check.tap).toBeNull();
    expect(testPath(status, "SETTINGS")).toEqual([]);
    expect(testPath({ ...status, arrivals: {} }, "DETAIL")).toEqual([]);
  });

  it("waits through automatic transitions and avoids shared IDs, descriptions and captured text", () => {
    const screens = [
      map.screens[0],
      {
        ...map.screens[1],
        elements: [
          element("btn_next", 9),
          { ...element("private", 8), kind: "text" as const },
          { ...element("label", 5), kind: "desc" as const },
          element("cart", 0),
        ],
      },
    ];
    const data = { ...status, map: { ...map, screens } };
    const path = testPath({ ...data, arrivals: { DETAIL: { from: "HOME", tap: null } } }, "DETAIL");
    expect(path[0].check).toEqual({ visible: "btn_help", tap: null, equals: "" });
    expect(path[1].check.visible).toBe("cart");
    const [start] = testPath({ ...data, arrivals: { DETAIL: { from: "HOME", tap: "unknown" } } }, "DETAIL");
    expect(checkError(start.check)).toContain("tap");
    expect(checkError({ ...start.check, tap: "next", equals: "{{var:x}}" })).toContain("fixed");
  });

  it("suggests available file names and validates the package and folders", () => {
    expect(suggestedName("OrderDetail", ["check-order-detail"])).toBe("check-order-detail-2");
    expect(testError("cart/check", "com.example.app", [])).toBeNull();
    expect(testError("cart/check", "", [])).toContain("package");
    expect(testError("one", map.app, ["one"])).toContain("exists");
    for (const name of ["", "a/b.yaml", "../cart", "suite.config", "a//x"]) expect(testError(name, map.app, [])).toBeTruthy();
  });

  it("finds screens by name, navigator and element", () => {
    for (const text of ["Home", "Navigator", " BTN_NEXT "]) expect(matchesSearch(map.screens[0], text)).toBe(true);
    expect(matchesSearch(map.screens[1], "btn_next")).toBe(false);
  });
});
