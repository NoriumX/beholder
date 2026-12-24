import { describe, expect, it } from "vitest";
import { actionMode, catalogId, compatibleActions, inspectionGroups, makeScenario, parameters, proposeActions, type CatalogAction, type CatalogModule } from "./catalog";

const next: CatalogAction = {
  id: "next", name: "Next", from: "Cart", to: "Review",
  steps: [{ visible: "quantity", equals_var: "count" }, { visible: "next", tap: true }, { visible: "review" }],
};
const check: CatalogAction = {
  id: "total", name: "Check total", from: "Review", to: "Review",
  steps: [{ visible: "quantity", equals_var: "count" }, { visible: "total", equals_var: "price" }],
};
const module: CatalogModule = {
  name: "Shop", file: "catalog/shop.toml", app: "com.example.shop", revision: "1",
  block: [], inspect_only: [], cockpit: null, scenarios: [], actions: [next, check],
};

describe("action composition", () => {
  it("proposes only a complete reachable sequence without changing the existing draft", () => {
    const path = [next];
    expect(proposeActions(module, "Next, then check total.", [])).toEqual([next, check]);
    expect(proposeActions(module, "Check total → total", path)).toEqual([next, check, check]);
    expect(() => proposeActions(module, "Check total then Next", path)).toThrow("No reachable action");
    expect(() => proposeActions(module, "do not tap Next", [])).toThrow("No reachable action");
    expect(() => proposeActions(module, "Next → ", [])).toThrow("each step");
    expect(() => proposeActions({ ...module, actions: [next, { ...check, name: "Next" }] }, "Next", [])).toThrow("More than one");
    expect(path).toEqual([next]);
  });

  it("offers only reachable actions including repeated checks", () => {
    expect(compatibleActions(module, [])).toEqual([next, check]);
    expect(compatibleActions(module, [next, check])).toEqual([check]);
    expect(actionMode([check])).toBe("inspect");
    expect(actionMode([next, check])).toBe("navigate");
    expect(actionMode([{ ...check, steps: [{ visible: "search", type_var: "sku" }] }])).toBe("navigate");
  });

  it("deduplicates named inputs and discards unused values after undo", () => {
    expect(parameters([next, check])).toEqual(["count", "price"]);
    const s = makeScenario(module, [next], "Draft", "Cart", "Ready", { count: "5", price: "20" });
    expect(s.values).toEqual({ count: "5" });
    expect(s.actions).toEqual(["next"]);
    expect(catalogId("Révisão", ["revisao"], "case")).toEqual("revisao-2");
  });

  it("limits a feature or module run to checks on the selected screen", () => {
    const draft = makeScenario(module, [check], "Draft", "Cart", "Review", { count: "2", price: "10" });
    const other = { ...check, id: "other", from: "Home", to: "Home" };
    const same = { ...draft, id: "minimum" };
    const extra = { ...draft, id: "credit", feature: "Credit" };
    const navigate = makeScenario(module, [next], "Open", "Cart", "Cart", { count: "2" });
    const data = { ...module, actions: [...module.actions, other], scenarios: [draft, same, extra, navigate, { ...draft, id: "home", actions: ["other"] }] };
    expect(inspectionGroups(data, draft)).toEqual({ screen: "Review", feature: [same], available: [same, extra] });
    expect(inspectionGroups(data, navigate).available).toEqual([]);
  });
});
