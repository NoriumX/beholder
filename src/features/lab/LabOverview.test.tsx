import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it, vi } from "vitest";
import type { Inventory } from "./androidPlan";
import type { CatalogModule } from "./catalog";
import type { OverviewState } from "./LabOverview";
import { coverage } from "./coverage";
import type { Lab } from "./types";

vi.mock("../../lib/tauri", () => ({ invoke: vi.fn(), isTauri: false }));
const { LabOverview } = await import("./LabOverview");
const { matchingResults } = await import("./LabResults");
const { ScenarioAssistant } = await import("./ScenarioAssistant");

const module: CatalogModule = {
  name: "Cart", app: "dev.sample", file: "catalog/cart.toml", revision: "a", cockpit: null, block: [], inspect_only: [],
  actions: [{ id: "total", name: "Read total", from: "Cart", to: "Cart", steps: [{ visible: "amount", equals_var: "price" }] }],
  scenarios: [{ id: "small", feature: "Prices", name: "Small cart", mode: "inspect", actions: ["total"], requires: "Ready", values: { price: "50" } }],
};

function overview(catalog: Lab["catalog"] = [], state: OverviewState = {}, inventory?: Inventory) {
  const lab: Lab = { dir: "lab", running: null, matrices: [], tests: [], problems: [], catalog };
  const client = new QueryClient();
  if (inventory) client.setQueryData(["lab", "requirements", lab.dir], inventory);
  return renderToStaticMarkup(<QueryClientProvider client={client}>
    <LabOverview lab={lab} serial={null} open={vi.fn()} view={vi.fn()} library={vi.fn()} setup={vi.fn()} createModule={vi.fn()}
      state={state} update={vi.fn()} proposals={[]} proposalError={false} />
  </QueryClientProvider>);
}

it("guides an empty lab to its first module without inventing activity", () => {
  const html = overview();
  expect(html).toContain("Build your first scenario");
  expect(html).toMatch(/<h1[^>]*>.*Action catalog<\/h1>/);
  expect(html).toContain("Back to Library");
  expect(html).not.toMatch(/NaN|Use as template|Business checks passed/);
});

it("starts with saved scenarios and keeps free-form requests with the MCP agent", () => {
  const html = overview([module]);
  expect(html).toContain("Live devices");
  expect(html).toContain("Synthetic checkout");
  expect(html).toContain("Compose scenario");
  expect(html).toContain("Beholder MCP");
  expect(html).not.toMatch(/<textarea|Build plan|Use example|What should the app do/);
  expect(html).toContain("1 not run");
  expect(html).toContain("View Small cart on canvas");
  expect(html).toContain("Customize");
  expect(html).not.toMatch(/Canvas workspace|Business checks/);
});

it("exposes a real canvas and keeps isolated drafts out of templates", () => {
  const html = overview([module], { page: "canvas" });
  expect(html).toContain("Canvas workspace");
  expect(html).toContain("Expected · 50");
  expect(html).toContain("Equals 50");
  expect(html).toContain("Use as template");
  const draft = { ...module.scenarios[0], draft_only: true };
  expect(overview([{ ...module, scenarios: [draft] }], { page: "canvas" })).not.toContain("Use as template");
});

it("never draws a shortened plan when a referenced action is missing", () => {
  const broken = { ...module.scenarios[0], actions: ["total", "missing"] };
  const html = overview([{ ...module, scenarios: [broken] }], { page: "canvas" });
  expect(html).toContain("An action is missing");
  expect(html).not.toMatch(/Canvas workspace|Review run settings/);
});

it("requires a current catalog path before allowing review", () => {
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
    <ScenarioAssistant serial={null} module={module} templateId="unavailable" busy={false} onClose={vi.fn()} onSaved={vi.fn()} />
  </QueryClientProvider>);
  expect(html).toContain('role="alert"');
  expect(html).not.toMatch(/<textarea|Build plan|Save scenario|Accept &amp; save/);
});

it("filters review results by scenario without treating missing evidence as a pass", () => {
  const [row] = coverage({ dir: "lab", running: null, matrices: [], tests: [], problems: [], catalog: [module] }, []);
  const cases = (["untested", "failed", "mixed", "stale", "blocked", "passed", "running"] as const).map((state) => ({ ...row, state }));
  expect(matchingResults(cases, "review", " SMALL ").map((c) => c.state)).toEqual(["failed", "mixed", "stale", "blocked"]);
  expect(matchingResults(cases, "passed", "unknown")).toEqual([]);
  expect(matchingResults(cases, "untested", "")).toEqual([row]);
  const html = overview([module], { page: "results" });
  expect(html).toContain("No check evidence for this selection.");
  expect(html).not.toMatch(/NaN|0 ms/);
});

it("restores the search and verdict filter when returning from a result", () => {
  const html = overview([module], { page: "results", results: { query: "Small", filter: "review" } });
  expect(html).toContain('value="Small"');
  expect(html).toMatch(/aria-pressed="true"[^>]*>Needs review/);
  expect(html).toContain("No matching scenarios");
});

it("opens a source module first and separates detected faults from clean results", () => {
  const fault = { ...module, name: "Cart · aaaaaa", file: "catalog/plan-one.toml", scenarios: [{ ...module.scenarios[0], last: {
    startedAt: 1, durationMs: 22, passed: 1, failed: 1, skipped: 0, errored: 0, ok: false,
    businessChecks: [{ layer: "Queue", status: "failed", label: "Enqueued", observed: "1", expected: "0" }],
  } }] } satisfies CatalogModule;
  const inventory: Inventory = {
    revision: "a", requirements: [{ id: "one", title: "Detect duplicate", cases: [], priority: "normal", probe: true,
      expected: "Queue", generate: { from: module.file + "#small" } }],
    proposals: { one: { file: fault.file, revision: "a", scenario: "small" } },
  };
  const modules = [fault, module];
  const start = overview(modules, {}, inventory);
  expect(start).toMatch(/selected=""[^>]*>Cart<\/option>/);
  expect(start).not.toContain("aaaaaa");
  const all = overview(modules, { page: "results" }, inventory);
  expect(all).toMatch(/Fault probes<span>1/);
  expect(all).not.toMatch(/Needs review<span>1|>Failed<|aaaaaa/);
  const view = () => overview(modules, { page: "results", results: { filter: "probes", query: "duplicate" } }, inventory);
  expect(view()).toContain("Fault detected");
  expect(view()).toContain("1/1 detected");
  expect(view()).toContain("Detect duplicate");
  inventory.requirements[0].expected = "HTTP";
  expect(view()).toMatch(/<mark[^>]*>Wrong layer<\/mark>/);
  inventory.buildChanges = [fault.file + "#small"];
  expect(view()).not.toContain("Fault detected");
  expect(view()).toContain("Needs rerun");
});

it("loads a template as an editable local copy, never an agent approval", () => {
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
    <ScenarioAssistant serial={null} module={module} templateId="small" busy={false} onClose={vi.fn()} onSaved={vi.fn()} />
  </QueryClientProvider>);
  expect(html).toContain("Small cart copy");
  expect(html).not.toMatch(/<textarea|Build plan/);
  expect(html).toContain("50");
  expect(html).toContain("Save scenario");
  expect(html).not.toContain("Accept &amp; save");
});

it("keeps missing test values editable without accepting a discovery as a reviewed proposal", () => {
  const draft = { file: module.file, revision: module.revision, name: "Read total", feature: "Prices",
    requires: "Start on Cart", actions: ["total"], values: {} };
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
    <ScenarioAssistant serial={null} module={{ ...module, scenarios: [] }} busy={false} onClose={vi.fn()} onSaved={vi.fn()}
      suggestion={{ draft, reason: "unusedAction", status: "needsInput", parameters: ["price"], interactions: 0, checks: 1, freshInstall: false }} />
  </QueryClientProvider>);
  expect(html).toContain("Action missing from saved scenarios");
  expect(html).toContain("price");
  expect(html).toMatch(/<button[^>]*disabled[^>]*>[^<]*[\s\S]*?Save scenario/);
  expect(html).not.toContain("Accept &amp; save");
});

it("explains the gap and the absence of business expectations before an MCP approval", () => {
  const draft = { file: module.file, revision: module.revision, name: "Read total", feature: "Prices",
    requires: "Start on Cart", actions: ["total"], values: { price: "25" }, template: null };
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
    <ScenarioAssistant serial={null} module={{ ...module, scenarios: [] }} busy={false} onClose={vi.fn()} onSaved={vi.fn()}
      proposal={{ id: "pending", draft }} />
  </QueryClientProvider>);
  expect(html).toContain("New to saved scenarios · Read total");
  expect(html).toContain("UI checks only");
  expect(html).toContain("Accept &amp; save");
});
