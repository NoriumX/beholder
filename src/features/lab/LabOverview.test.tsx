import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it, vi } from "vitest";
import type { CatalogModule } from "./catalog";
import type { Lab } from "./types";

vi.mock("../../lib/tauri", () => ({ invoke: vi.fn(), isTauri: false }));
const { LabOverview } = await import("./LabOverview");
const { ScenarioAssistant } = await import("./ScenarioAssistant");

const module: CatalogModule = {
  name: "Cart", app: "dev.sample", file: "catalog/cart.toml", revision: "a", cockpit: null, block: [], inspect_only: [],
  actions: [{ id: "total", name: "Read total", from: "Cart", to: "Cart", steps: [{ visible: "amount", equals_var: "price" }] }],
  scenarios: [{ id: "small", feature: "Prices", name: "Small cart", mode: "inspect", actions: ["total"], requires: "Ready", values: { price: "50" } }],
};

function overview(catalog: Lab["catalog"] = []) {
  const lab: Lab = { dir: "lab", running: null, matrices: [], tests: [], problems: [], catalog };
  return renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
    <LabOverview lab={lab} serial={null} open={vi.fn()} view={vi.fn()} library={vi.fn()} setup={vi.fn()} createModule={vi.fn()}
      proposals={[]} proposalError={false} />
  </QueryClientProvider>);
}

it("guides an empty lab to its first module without inventing activity", () => {
  const html = overview();
  expect(html).toContain("Build your first scenario");
  expect(html).not.toMatch(/NaN|Use as template|Business checks passed/);
});

it("exposes a real canvas, distinguishes missing evidence and keeps isolated drafts out of templates", () => {
  const html = overview([module]);
  expect(html).toContain("Canvas workspace");
  expect(html).toContain("Synthetic checkout");
  expect(html).toContain("Read total");
  expect(html).toContain("1 not run");
  expect(html).toContain("Use as template");
  const draft = { ...module.scenarios[0], draft_only: true };
  expect(overview([{ ...module, scenarios: [draft] }])).not.toContain("Use as template");
});

it("loads a template as an editable local copy, never an agent approval", () => {
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
    <ScenarioAssistant module={module} serial={null} templateId="small" busy={false} onClose={vi.fn()} onSaved={vi.fn()} />
  </QueryClientProvider>);
  expect(html).toContain("Small cart copy");
  expect(html).toContain("50");
  expect(html).toContain("Save scenario");
  expect(html).not.toContain("Accept &amp; save");
});

it("keeps missing test values editable without accepting a discovery as a reviewed proposal", () => {
  const draft = { file: module.file, revision: module.revision, name: "Read total", feature: "Prices",
    requires: "Start on Cart", actions: ["total"], values: {} };
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
    <ScenarioAssistant module={{ ...module, scenarios: [] }} serial={null} busy={false} onClose={vi.fn()} onSaved={vi.fn()}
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
    <ScenarioAssistant module={{ ...module, scenarios: [] }} serial={null} busy={false} onClose={vi.fn()} onSaved={vi.fn()}
      proposal={{ id: "pending", draft }} />
  </QueryClientProvider>);
  expect(html).toContain("New to saved scenarios · Read total");
  expect(html).toContain("UI checks only");
  expect(html).toContain("Accept &amp; save");
});
