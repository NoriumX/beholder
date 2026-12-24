import { describe, expect, it } from "vitest";
import type { Screen, ScreenMap, Transition } from "./types";
import { edgeLabel, layoutScreenMap, NODE_HEIGHT, NODE_WIDTH } from "./layout";

function screen(name: string, visits = 1): Screen {
  return { name, navigator: null, visits, firstSeen: visits > 0 ? 1 : 0, lastSeen: visits > 0 ? 1 : 0, elements: [] };
}

function link(from: string, to: string, count = 1, via: Transition["via"] = []): Transition {
  return { from, to, count, declared: count === 0, via };
}

function map(screens: Screen[], transitions: Transition[]): ScreenMap {
  return { version: 2, app: "com.test", generatedAt: 1, screens, transitions, sessions: [] };
}

function overlapping(nodes: { x: number; y: number }[]): boolean {
  return nodes.some((a, i) =>
    nodes.slice(i + 1).some((b) => Math.abs(a.x - b.x) < NODE_WIDTH && Math.abs(a.y - b.y) < NODE_HEIGHT),
  );
}

describe("layoutScreenMap", () => {
  it("places each screen once, to the right of the screen that leads to it", () => {
    const layout = layoutScreenMap(
      map([screen("B"), screen("A"), screen("C")], [link("A", "B"), link("B", "C")]),
    );
    const x = Object.fromEntries(layout.nodes.map((n) => [n.screen.name, n.x]));
    expect(layout.nodes).toHaveLength(3);
    expect(x.A).toBeLessThan(x.B);
    expect(x.B).toBeLessThan(x.C);
    expect(layout.edges).toHaveLength(2);
  });

  it("handles cycles and screens without transitions without overlaps", () => {
    const layout = layoutScreenMap(
      map(
        [screen("A"), screen("B"), screen("C", 0), screen("D", 0), screen("E", 0)],
        [link("A", "B"), link("B", "A"), link("A", "C", 0)],
      ),
    );
    expect(layout.nodes).toHaveLength(5);
    expect(overlapping(layout.nodes)).toBe(false);
    expect(layout.edges).toHaveLength(2);
    for (const node of layout.nodes) {
      expect(node.x + NODE_WIDTH).toBeLessThanOrEqual(layout.width);
      expect(node.y + NODE_HEIGHT).toBeLessThanOrEqual(layout.height);
    }
  });

  it("skips transitions that point at unknown screens", () => {
    expect(layoutScreenMap(map([screen("A")], [link("A", "GONE")])).edges).toEqual([]);
  });

  it("draws a screen pair visited both ways as one two-way edge", () => {
    const layout = layoutScreenMap(
      map(
        [screen("Home", 2), screen("MY_ROUTE", 2)],
        [link("Home", "MY_ROUTE", 1), link("MY_ROUTE", "Home", 2, [{ element: "btn_back", count: 2 }])],
      ),
    );
    expect(layout.nodes.map((n) => n.screen.name)).toEqual(["Home", "MY_ROUTE"]);
    expect(layout.edges).toHaveLength(1);
    expect(layout.edges[0].transition.from).toBe("Home");
    expect(layout.edges[0].back?.from).toBe("MY_ROUTE");
    expect(layout.edges[0].label).toBe("auto");
    expect(layout.edges[0].backLabel).toBe("btn_back");
    expect(layout.edges[0].seen).toBe(true);
  });

  it("anchors the label between the two nodes of a forward edge", () => {
    const layout = layoutScreenMap(map([screen("A"), screen("B")], [link("A", "B", 1, [{ element: "go", count: 1 }])]));
    const [edge] = layout.edges;
    const a = layout.nodes.find((n) => n.screen.name === "A")!;
    const b = layout.nodes.find((n) => n.screen.name === "B")!;
    expect(edge.anchor.x).toBeGreaterThan(a.x + NODE_WIDTH);
    expect(edge.anchor.x).toBeLessThan(b.x);
    expect(edge.start).toEqual({ x: a.x + NODE_WIDTH, y: a.y + NODE_HEIGHT / 2 });
    expect(edge.end).toEqual({ x: b.x, y: b.y + NODE_HEIGHT / 2 });
    expect(edge.label).toBe("go");
  });

  it("anchors the label of a backward edge below the nodes", () => {
    const layout = layoutScreenMap(map([screen("A"), screen("B")], [link("A", "B"), link("B", "A")]));
    expect(layout.edges).toHaveLength(1);
    const [edge] = layout.edges;
    expect(Number.isFinite(edge.anchor.x) && Number.isFinite(edge.anchor.y)).toBe(true);
    expect(layout.edges[0].back).not.toBeNull();
  });

  it("marks unseen transitions", () => {
    const layout = layoutScreenMap(map([screen("A"), screen("B", 0)], [link("A", "B", 0)]));
    expect(layout.edges[0].seen).toBe(false);
    expect(layout.edges[0].label).toBe("not seen");
  });
});

describe("edgeLabel", () => {
  it("uses the via element with the highest count", () => {
    expect(
      edgeLabel(
        link("A", "B", 6, [
          { element: "btn_a", count: 2 },
          { element: "btn_b", count: 4 },
        ]),
      ),
    ).toBe("btn_b");
  });

  it("falls back to auto when seen without a via", () => {
    expect(edgeLabel(link("A", "B", 3))).toBe("auto");
  });

  it("says not seen when the count is zero, even with a via", () => {
    expect(edgeLabel(link("A", "B", 0))).toBe("not seen");
    expect(edgeLabel(link("A", "B", 0, [{ element: "x", count: 1 }]))).toBe("not seen");
  });
});
