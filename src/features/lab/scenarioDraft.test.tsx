import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { invoke } from "../../lib/tauri";
import type { Lab } from "./types";
import { PlanCanvas } from "./ScenarioAssistant";
import { catalogPath } from "./catalog";
import { matchingScenarios, recordedAction, reviewedScenario } from "./scenarioDraft";

async function shop() {
  const lab = await invoke<Lab>("lab_read");
  return lab.catalog!.find((m) => m.file === "catalog/shop.toml")!;
}

describe("structured scenario review", () => {
  it("shows and saves the exact ordered actions and explicit test values", async () => {
    const module = await shop();
    const draft = { path: catalogPath(module, ["open", "total", "review"])!, values: { amount: "$50.00" } };
    const [source] = matchingScenarios(module, draft.path);
    const plan = reviewedScenario(module, draft, "New cart", source.feature, source.requires, draft.values, source);
    expect(plan).toEqual({ id: "new-cart", name: "New cart", mode: "navigate", actions: source.actions,
      requires: source.requires, feature: source.feature, values: source.values });
    const html = renderToStaticMarkup(<PlanCanvas draft={draft} values={draft.values} />);
    expect(html.match(/marker-end=/g)).toHaveLength(2);
    expect(html).toContain("Inspect step 3");
  });

  it("preserves explicit values and refuses to save an empty path", async () => {
    const module = await shop();
    const draft = { path: catalogPath(module, ["total"])!, values: { amount: "one, two and three" } };
    expect(reviewedScenario(module, draft, "Cart", "Cart", "Ready", draft.values).values).toEqual(draft.values);
    expect(() => reviewedScenario(module, { path: [], values: {} }, "Cart", "Cart", "Ready", {})).toThrow("Resolve");
  });

  it("never infers a tap from an action name or part of it", async () => {
    const module = await shop();
    const action = { ...module.actions[0], id: "checkout", name: "Open cart and pay" };
    const catalog = { ...module, actions: [action] };
    expect(catalogPath(catalog, ["Open cart"])).toBeUndefined();
    expect(catalogPath(catalog, [action.name])).toBeUndefined();
    expect(catalogPath(catalog, [action.id])).toEqual([action]);
  });

  it("keeps the synthetic delivery checks and strips prior evidence when saving a new draft", async () => {
    const module = { ...await shop(), actions: [
      { id: "choose", name: "Choose delivery", from: "review", to: "delivery",
        steps: [{ visible: "submit", tap: true }, { visible: "delivery_status", equals: "Pickup selected" }] },
      { id: "verify", name: "Verify draft", from: "delivery", to: "confirmation",
        steps: [{ visible: "continue_order", tap: true }, { visible: "confirmation_status", equals: "Draft verified" }] },
    ], scenarios: [{ id: "guided", name: "Review the draft", mode: "navigate" as const,
      feature: "Checkout", requires: "Start from clean install", actions: ["choose", "verify"], values: {}, last: null,
      expect: { within_ms: 25000, screens: ["Order review", "Delivery", "Confirmation"],
        sqlite: { database: "probe.db", table: "stages", before: "missing" as const, after: 3 } } }] };
    const draft = { path: catalogPath(module, ["choose", "verify"])!, values: {} };
    const [template] = matchingScenarios(module, draft.path);
    const next = reviewedScenario(module, draft, "Check delivery", template.feature, template.requires, {}, template);
    expect(next).toMatchObject({ mode: "navigate", actions: ["choose", "verify"], expect: template.expect });
    expect(next).not.toHaveProperty("last");
  });

  it("requires choices for ambiguous actions, expectations and starting conditions", async () => {
    const module = await shop();
    const other = { ...module.actions[1], id: "other" };
    const options = { ...module, actions: [...module.actions, other] };
    const chosen = catalogPath(options, ["open", "other"]);
    expect(chosen?.map((a) => a.id)).toEqual(["open", "other"]);
    const several = { ...other, steps: [...other.steps, { visible: "tax", equals_var: "tax" }] };
    const draft = { path: catalogPath(module, ["total", "review"])!, values: {} };
    expect(() => reviewedScenario({ ...module, actions: [several] }, { path: [several], values: {} },
      "Cart", "Cart", "Ready", { amount: "25" })).toThrow("test values");
    const source = { ...module.scenarios[0], expect: { within_ms: 1234 } };
    const duplicate = { ...module, scenarios: [source, { ...source, id: "second" }] };
    expect(() => reviewedScenario(duplicate, draft, "Test", "Cart", "Ready", {}, source)).toThrow("test values");
    expect(() => reviewedScenario(duplicate, draft, "Test", "Cart", "Ready", { amount: "42" })).toThrow("Choose");
    const result = reviewedScenario(duplicate, draft, "Test", "Cart", "Ready", { amount: "42", extra: "discard" }, source);
    expect(result.expect).toEqual(source.expect);
    expect(result.values).toEqual({ amount: "42" });
    expect(result).not.toHaveProperty("last");
  });

  it("requires a reviewed pre-tap target for each miss without altering the original evidence", async () => {
    const module = await shop();
    module.inspect_only = ["submit"];
    const trace = { epoch: 1, since: 0, serial: "test", app: module.app, taps: [null, "next", null],
      tapCandidates: [["open", "submit"], [], ["review"]], candidates: ["title"], finalCandidates: ["title"] };
    const record = (first: string, last: string) => recordedAction(module, trace, "Cart", "Start", "Cart", "title",
      { 0: first, 1: "overwrite", 2: last });
    expect(record("open", "review").steps.map((s) => s.visible)).toEqual(["open", "next", "review", "title"]);
    for (const id of ["review", "submit", "title", "", "invented"]) expect(() => record(id, "review")).toThrow();
    expect(() => record("open", "open")).toThrow();
    expect(trace.taps).toEqual([null, "next", null]);
  });

  it("guards navigation and requires identified taps plus an observed final check on the right app", async () => {
    const module = await shop();
    const trace = { epoch: 1, since: 0, serial: "test", app: module.app, taps: ["open_cart"],
      candidates: ["open_cart", "cart_title"], finalCandidates: ["cart_title"] };
    const record = (data: typeof trace | { taps: null[] }, id = "cart_title") =>
      recordedAction(module, { ...trace, ...data }, "Open", "Catalog", "Cart", id);
    expect(record(trace)).toMatchObject({ id: "open-2", steps: [{ visible: "open_cart", tap: true }, { visible: "cart_title" }] });
    expect(() => record({ ...trace, app: "other" })).toThrow();
    expect(() => record(trace, "invented")).toThrow();
    expect(() => record(trace, "open_cart")).toThrow();
    expect(() => record({ ...trace, taps: module.inspect_only })).toThrow();
    expect(() => record({ taps: [null] })).toThrow();
    expect(() => reviewedScenario({ ...module, block: [] }, { path: catalogPath(module, ["open"])!, values: {} }, "Open", "Cart", "Start", {})).toThrow("blocked");
  });
});
