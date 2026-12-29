import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { invoke } from "../../lib/tauri";
import type { Lab } from "./types";
import { proposalBusy, proposalPlan, proposalView, type Proposal } from "./proposals";
import { ProposalList } from "./ProposalList";
import { ScenarioAssistant } from "./ScenarioAssistant";
import { reviewedScenario } from "./scenarioDraft";

it("allows approval after a failure while protecting other active runs", () => {
  const running = { matrix: null, row: "cart", queue: [], step: 14, startedAt: 1, done: true, error: "Queue" };
  const peer = { ...running, row: "other", done: false };
  expect(proposalBusy({ running, runs: [running] })).toBe(false);
  expect(proposalBusy({ running })).toBe(false);
  expect(proposalBusy({ running: peer })).toBe(true);
  expect(proposalBusy({ running, runs: [running, peer] })).toBe(true);
});

it("previews exact actions, editable inputs and the current template without saving", async () => {
  const lab = await invoke<Lab>("lab_read");
  const module = lab.catalog!.find((m) => m.file === "catalog/shop.toml")!;
  const item: Proposal = { id: "pending", draft: {
    name: "Threshold", file: module.file, revision: module.revision, actions: ["open", "total", "review"],
    requires: null, feature: null, values: { amount: "$49.00" }, template: "from-products",
  } };
  const before = JSON.stringify(module);
  const preview = proposalPlan(module, item)!;
  expect(preview.plan.path.map((a) => a.id)).toEqual(item.draft.actions);
  expect(preview.requires).toBe(preview.template?.requires);
  const stale = { ...module, revision: "changed" };
  expect(proposalPlan(stale, item)).toBeUndefined();
  expect(proposalPlan({ ...module, actions: [] }, item)).toBeUndefined();
  expect(proposalPlan({ ...module, scenarios: [] }, item)).toBeUndefined();
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
    <ProposalList items={[item]} modules={[stale]} open={() => {}} />
    <ScenarioAssistant serial={null} proposal={item} module={module} busy={false} onSaved={() => {}} onClose={() => {}} />
  </QueryClientProvider>);
  for (const label of ["Review agent proposal", "Revalidate changes", "Dismiss Threshold", "Accept &amp; save", "$49.00", "Inspect step 3"]) {
    expect(html).toContain(label);
  }
  expect(html).not.toMatch(/<textarea|Build plan|Scenario description/);
  expect(proposalPlan(module, { draft: { ...item.draft, actions: ["total", "open"], template: null } })).toBeUndefined();
  expect(proposalPlan(module, { draft: { ...item.draft, actions: ["total"] } })).toBeUndefined();
  expect(JSON.stringify(module)).toBe(before);
});

it("keeps draft and submission proposals separate even with matching template IDs and revisions", async () => {
  const lab = await invoke<Lab>("lab_read");
  const shop = lab.catalog!.find((m) => m.file === "catalog/shop.toml")!;
  for (const { name, file, actions, states, within_ms } of [
    { name: "Save pickup", file: "catalog/pickup.toml", actions: ["choose", "verify"], states: ["review", "delivery", "confirmation"], within_ms: 25000 },
    { name: "Recover order", file: "catalog/order.toml", actions: ["submit"], states: ["draft", "receipt"], within_ms: 45000 },
  ]) {
    const template = { ...shop.scenarios[0], id: "base", name, actions, values: {}, expect: { within_ms } };
    const module = { ...shop, file, name, scenarios: [template],
      actions: actions.map((id, i) => ({ id, name: id, from: states[i], to: states[i + 1], steps: [{ visible: id, tap: true }] })) };
    const item = { id: name, draft: { name, file, revision: module.revision, actions,
      feature: null, requires: null, values: {}, template: template.id } };
    const preview = proposalPlan(module, item)!;
    expect(preview.plan.path.map((step) => step.id)).toEqual(item.draft.actions);
    expect(preview.template).toBe(template);
    expect(proposalPlan({ ...module, file: shop.file }, item)).toBeUndefined();
  }
});

it("flags a repair, shows changed fields and keeps the original template locked", async () => {
  const lab = await invoke<Lab>("lab_read");
  const module = lab.catalog!.find((m) => m.file === "catalog/shop.toml")!;
  const source = module.scenarios[0];
  const proposal = { id: "repair", draft: { file: module.file, revision: module.revision, name: "Repaired",
    feature: null, requires: null, values: { amount: "42" }, actions: source.actions, template: source.id, repairOf: source.id } };
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
    <ScenarioAssistant serial={null} proposal={proposal} module={module} busy={false} onClose={() => {}} onSaved={() => {}} />
  </QueryClientProvider>);
  expect(html).toContain("Repair of " + source.name);
  expect(html).toContain("Changed fields · amount");
  expect(html).not.toContain("Build plan");
  expect(source.values.amount).toBe("$50.00");
});

it("keeps actions, inputs and business checks when only the starting state needs repair", async () => {
  const lab = await invoke<Lab>("lab_read");
  const shop = lab.catalog!.find((m) => m.file === "catalog/shop.toml")!;
  const source = { ...shop.scenarios[1], expect: { within_ms: 25000, screens: ["Catalog", "Cart"],
    max_cpu_percent: 150, max_late_percent: 0, max_rss_bytes: 5000,
    requests: [{ method: "GET", path: "/items", status: 200, count: 1, response_json: { "/state": "private-value" } }] } };
  const original = structuredClone(source);
  const module = { ...shop, scenarios: [source] };
  const requires = "Start with draft-only event routing";
  const proposal = { id: "repair", draft: { file: module.file, revision: module.revision, name: "Draft only",
    feature: null, requires, values: source.values, actions: source.actions, template: source.id, repairOf: source.id } };
  const { plan, name, feature, template, requires: start } = proposalPlan(module, proposal)!;
  const repaired = reviewedScenario(module, plan, name, feature, start, plan.values, template);
  expect(repaired).toEqual({ ...original, name, id: "draft-only", requires });
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
    <ScenarioAssistant serial={null} proposal={proposal} module={module} busy={false} onClose={() => {}} onSaved={() => {}} />
  </QueryClientProvider>);
  expect(html).toContain("Changed fields · Starting state.");
  expect(html).toContain("Within 25000 ms");
  expect(html).toContain("CPU ≤ 150%");
  expect(html).toContain("Late frames ≤ 0%");
  expect(html).toContain("1 response field");
  expect(html).not.toContain("private-value");
  expect(module.scenarios).toEqual([original]);
});

it("requires a current local approval to change routing and run a separate case", async () => {
  const lab = await invoke<Lab>("lab_read");
  const module = structuredClone(lab.catalog!.find((m) => m.file === "catalog/shop.toml")!);
  module.local = { environment: "shop", services: ["cart"], fixture: { id: "demo", service: "cart", scoped_draft: true } };
  module.cockpit = null;
  const source = module.scenarios[1];
  source.last = { ok: false, failed: 1, passed: 1, skipped: 0, errored: 0, startedAt: 1, durationMs: 10, canIsolateDraft: true,
    attempt: { id: "attempt", profile: "demo", serial: null, startedAt: 1, finishedAt: 11, status: "failed" } };
  const proposal = { id: "repair", draft: { file: module.file, revision: module.revision, name: "Draft only",
    feature: null, requires: "Draft only", values: source.values, actions: source.actions, template: source.id,
    repairOf: source.id, serviceRepair: { attempt: "attempt", enqueued: 1 } } };
  const selection = { kind: "proposal", id: proposal.id };
  expect(proposalView(selection, [proposal])).toEqual({ pending: proposal, showCoverage: false });
  expect(proposalView(selection, []).showCoverage).toBe(true);
  expect(proposalView({ kind: "catalog", id: module.file }, []).showCoverage).toBe(false);
  const render = () => renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
    <ScenarioAssistant serial={null} proposal={proposal} module={module} busy={false} onClose={() => {}} onSaved={() => {}} />
  </QueryClientProvider>);
  const html = render();
  expect(html).toContain("Approve repair &amp; run");
  expect(html).toContain("1 enqueued · 0 pending");
  expect(html).not.toContain("Accept &amp; save");
  expect(html).not.toContain("Required starting state");
  expect(html).not.toContain("The evidence changed");
  proposal.draft.serviceRepair.attempt = "older";
  expect(render()).toContain("The evidence changed");
});
