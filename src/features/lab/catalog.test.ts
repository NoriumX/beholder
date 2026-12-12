import { describe, expect, it } from "vitest";
import { actionMode, catalogId, compatibleActions, makeScenario, parameters, type CatalogAction, type CatalogModule } from "./catalog";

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
});
