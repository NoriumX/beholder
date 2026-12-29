import { describe, expect, it } from "vitest";
import { ancestorIds, compactTree, countNodes, defaultExpanded, filterTree, findNode, nodeAt, nodeKind, shortClass, shortId, visibleRows, withIds } from "./tree";
import type { UiNode } from "./types";

function node(partial: Partial<UiNode>, children: UiNode[] = []): UiNode {
  return {
    class: "android.view.View",
    resourceId: "",
    text: "",
    contentDesc: "",
    package: "com.app",
    bounds: [0, 0, 10, 10],
    clickable: false,
    enabled: true,
    focused: false,
    checked: false,
    scrollable: false,
    ...partial,
    children,
  };
}

const roots = withIds([
  node({ class: "android.widget.FrameLayout" }, [
    node({ class: "android.widget.Button", resourceId: "com.app:id/login", text: "Sign in" }),
    node({ class: "android.widget.LinearLayout" }, [
      node({ class: "android.widget.TextView", text: "Welcome back" }),
      node({ class: "android.widget.ImageView", contentDesc: "Logo" }),
    ]),
  ]),
  node({ class: "android.widget.FrameLayout", package: "com.android.systemui" }),
]);

describe("withIds", () => {
  it("assigns path ids", () => {
    expect(roots[0].id).toBe("0");
    expect(roots[0].children[1].children[1].id).toBe("0.1.1");
    expect(roots[1].id).toBe("1");
  });
});

describe("filterTree", () => {
  it("returns everything for a blank query", () => {
    expect(filterTree(roots, "  ")).toBe(roots);
  });

  it("keeps matching nodes and their ancestors only", () => {
    const result = filterTree(roots, "welcome");
    expect(result).toHaveLength(1);
    expect(result[0].children).toHaveLength(1);
    expect(result[0].children[0].children.map((n) => n.id)).toEqual(["0.1.0"]);
  });

  it("matches resource id, content description and package case-insensitively", () => {
    expect(countNodes(filterTree(roots, "ID/LOGIN"))).toBe(2);
    expect(countNodes(filterTree(roots, "logo"))).toBe(3);
    expect(filterTree(roots, "systemui").map((n) => n.id)).toEqual(["1"]);
  });

  it("returns nothing when no node matches", () => {
    expect(filterTree(roots, "zzz")).toEqual([]);
  });

  it("drops non-matching descendants of a matching node", () => {
    const result = filterTree(roots, "linearlayout");
    expect(result[0].children[0].children).toEqual([]);
  });
});

describe("visibleRows", () => {
  it("hides the children of collapsed nodes", () => {
    const rows = visibleRows(roots, new Set(), false);
    expect(rows.map((r) => r.node.id)).toEqual(["0", "1"]);
  });

  it("shows children of expanded nodes with depth", () => {
    const rows = visibleRows(roots, new Set(["0"]), false);
    expect(rows.map((r) => [r.node.id, r.depth])).toEqual([
      ["0", 0],
      ["0.0", 1],
      ["0.1", 1],
      ["1", 0],
    ]);
  });

  it("opens everything when forced", () => {
    expect(visibleRows(roots, new Set(), true)).toHaveLength(6);
  });
});

describe("helpers", () => {
  it("expands the first levels by default", () => {
    expect([...defaultExpanded(roots)].sort()).toEqual(["0", "0.1"]);
    expect([...defaultExpanded(roots, 1)]).toEqual(["0"]);
  });

  it("finds nodes by id", () => {
    expect(findNode(roots, "0.1.0")?.text).toBe("Welcome back");
    expect(findNode(roots, "9")).toBeNull();
    expect(findNode(roots, null)).toBeNull();
  });

  it("shortens class names and resource ids", () => {
    expect(shortClass("android.widget.Button")).toBe("Button");
    expect(shortClass("Plain")).toBe("Plain");
    expect(shortId("com.app:id/login")).toBe("login");
    expect(shortId("login")).toBe("login");
  });
});

describe("screen picking", () => {
  const leaf = (bounds: [number, number, number, number], text: string): UiNode => ({
    class: "android.widget.TextView",
    resourceId: "",
    text,
    contentDesc: "",
    package: "app",
    bounds,
    clickable: false,
    enabled: true,
    focused: false,
    checked: false,
    scrollable: false,
    children: [],
  });
  const roots = withIds([{ ...leaf([0, 0, 1080, 2400], "root"), children: [leaf([0, 0, 1080, 200], "bar"), { ...leaf([0, 200, 1080, 2400], "body"), children: [leaf([100, 300, 400, 400], "button")] }] }]);

  it("picks the smallest node under the point", () => {
    expect(nodeAt(roots, 150, 350)?.text).toBe("button");
    expect(nodeAt(roots, 900, 900)?.text).toBe("body");
    expect(nodeAt(roots, 10, 10)?.text).toBe("bar");
    expect(nodeAt(roots, 5000, 10)).toBeNull();
  });

  it("lists the ancestors to expand for a node", () => {
    expect(ancestorIds("0.1.0")).toEqual(["0", "0.1"]);
    expect(ancestorIds("0")).toEqual([]);
  });
});

describe("compact tree", () => {
  it("lifts the children of empty wrappers and keeps nodes that say something", () => {
    const roots = withIds([
      node({ class: "android.widget.FrameLayout" }, [
        node({ class: "android.view.ViewGroup" }, [node({ class: "android.widget.TextView", text: "Hello" }), node({ class: "android.view.ViewGroup", clickable: true }, [node({ class: "android.widget.ImageView" })])]),
      ]),
    ]);
    const compact = compactTree(roots);
    expect(compact.map((n) => n.text || shortClass(n.class))).toEqual(["Hello", "ViewGroup"]);
    expect(compact[1].children).toEqual([]);
    expect(compact[0].id).toBe("0.0.0");
  });

  it("names the kind of each node", () => {
    const [text, button, input, list] = withIds([
      node({ class: "android.widget.TextView", text: "Hi" }),
      node({ class: "android.view.ViewGroup", clickable: true }),
      node({ class: "android.widget.EditText" }),
      node({ class: "androidx.recyclerview.widget.RecyclerView", scrollable: true }),
    ]);
    expect([text, button, input, list].map(nodeKind)).toEqual(["text", "button", "input", "list"]);
  });
});

it("finds actionable controls without names while respecting nested labels", async () => {
  const { unnamedControls } = await import("./tree");
  const nodes = withIds([node({ clickable: true, text: "  " }), node({ clickable: true }, [node({ text: "Next" })]),
    node({ clickable: true, enabled: false }), node({ clickable: true, contentDesc: "Go back" })]);
  expect(unnamedControls(nodes).map((n) => n.id)).toEqual(["0"]);
});
