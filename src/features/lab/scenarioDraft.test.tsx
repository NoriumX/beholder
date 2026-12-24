import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { invoke } from "../../lib/tauri";
import type { Lab } from "./types";
import { PlanCanvas } from "./ScenarioAssistant";
import { describeScenario, matchingScenarios, recordedAction, reviewedScenario } from "./scenarioDraft";

async function shop() {
  const lab = await invoke<Lab>("lab_read");
  return lab.catalog!.find((m) => m.file === "catalog/shop.toml")!;
}

describe("assisted scenario authoring", () => {
  it("turns natural descriptions into the same connected catalog plan in either language", async () => {
    const module = await shop();
    const text = "Quiero abrir el carrito, verificar que el total sea $50.00 y que el botón de pedido esté visible.";
    const draft = describeScenario(module, text);
    expect(draft.issue).toBeUndefined();
    expect(draft.path.map((a) => a.id)).toEqual(["open", "total", "review"]);
    const english = describeScenario(module, 'Please open the cart and check the total equals "$50.00", then check the order button.');
    expect(english.path).toEqual(draft.path);
    expect(english.values).toEqual({ amount: "$50.00" });
    const [source] = matchingScenarios(module, draft.path);
    const plan = reviewedScenario(module, draft, "New cart", source.feature, source.requires, draft.values, source);
    expect(plan).toEqual({ id: "new-cart", name: "New cart", mode: "navigate", actions: source.actions,
      requires: source.requires, feature: source.feature, values: source.values });
    const html = renderToStaticMarkup(<PlanCanvas draft={draft} values={draft.values} />);
    expect(html.match(/marker-end=/g)).toHaveLength(2);
    expect(html).toContain("Inspect step 3");
  });

  it("keeps quoted values intact and never saves an unresolved prefix", async () => {
    const module = await shop();
    const draft = describeScenario(module, 'Check the total is "one, two and three"');
    expect(draft.values).toEqual({ amount: "one, two and three" });
    expect(reviewedScenario(module, draft, "Cart", "Cart", "Ready", draft.values).mode).toBe("inspect");
    const missing = describeScenario(module, "Open cart and select shipping");
    expect(missing.issue?.record).toBe(true);
    expect(missing.path).toHaveLength(1);
    expect(() => reviewedScenario(module, missing, "Example", "Cart", "Ready", {})).toThrow("Resolve");
    expect(describeScenario(module, "Verify cart total then open cart").issue?.message).toContain("previous screen");
    expect(describeScenario(module, "Open the cart then do not submit").issue?.record).toBeUndefined();
    for (const input of ["no abras el carrito", "open cart → ", 'verify cart total "bad', "check total ".repeat(200),
      "Open cart, then verify cart total 50 and check total 51", "Open cart and check the order button 20"]) {
      expect(describeScenario(module, input).issue).toBeDefined();
    }
  });

  it("never expands a partial request into an extra interaction", async () => {
    const module = await shop();
    const action = { ...module.actions[0], id: "checkout", name: "Open cart and pay" };
    const catalog = { ...module, actions: [action] };
    expect(describeScenario(catalog, "Open cart").issue).toBeDefined();
    expect(describeScenario(catalog, "checkout").path).toEqual([action]);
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
    const draft = describeScenario(module, "Quiero que elijas la entrega y verifiques el borrador.");
    expect(draft.issue).toBeUndefined();
    const [template] = matchingScenarios(module, draft.path);
    const next = reviewedScenario(module, draft, "Check delivery", template.feature, template.requires, {}, template);
    expect(next).toMatchObject({ mode: "navigate", actions: ["choose", "verify"], expect: template.expect });
    expect(next).not.toHaveProperty("last");
    expect(JSON.stringify(next)).not.toContain("elijas");
  });

  it("requires choices for ambiguous actions, expectations and starting conditions", async () => {
    const module = await shop();
    const other = { ...module.actions[1], id: "other" };
    const options = { ...module, actions: [...module.actions, other] };
    const request = "Open cart then verify total 42";
    expect(describeScenario(options, request).issue?.options).toHaveLength(2);
    const chosen = describeScenario(options, request, ["", "other"]);
    expect(chosen.path.map((a) => a.id)).toEqual(["open", "other"]);
    expect(chosen.values).toEqual({ amount: "42" });
    const several = { ...other, steps: [...other.steps, { visible: "tax", equals_var: "tax" }] };
    expect(describeScenario({ ...module, actions: [several] }, "check total 25").issue?.message).toContain("Several");
    const draft = describeScenario(module, "verify total and check the order button");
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
    expect(() => reviewedScenario({ ...module, block: [] }, describeScenario(module, "Open cart"), "Open", "Cart", "Start", {})).toThrow("blocked");
  });
});
