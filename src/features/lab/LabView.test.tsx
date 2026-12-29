import { expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { labQueryKey } from "../../queries/lab";
import type { Inventory } from "./androidPlan";
import type { CatalogModule } from "./catalog";
import type { Lab, LabRun } from "./types";

vi.mock("../../lib/tauri", () => ({ invoke: vi.fn(), isTauri: true }));
vi.stubGlobal("window", {});

const { LabView } = await import("./LabView");
const [shop, empty] = ["environments/shop.toml", "environments/empty.toml"];
const cart = ".argent/e2e/cart.yaml";
const passed: LabRun = { ok: true, passed: 1, failed: 0, errored: 0, skipped: 0, startedAt: 1, durationMs: 250 };

function render(environment: string, more: Partial<Lab> = {}, inventory?: Inventory, selected?: string) {
  const client = new QueryClient();
  client.setQueryData(["adb-devices"], []);
  if (inventory) client.setQueryData([...labQueryKey, "requirements", "lab"], inventory);
  client.setQueryData(labQueryKey, {
    dir: "lab",
    problems: [],
    matrices: [],
    running: null,
    environments: [
      { file: shop, app: "shop" },
      { file: empty, app: "shop" },
    ],
    suites: [{ file: "suites/checkout.toml", scenarios: [cart] }],
    tests: [{ path: cart, steps: 1, last: passed, results: [{ environment, profile: "", last: passed }] }],
    ...more,
  } satisfies Lab);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <LabView initial={selected ? { kind: "catalog", id: selected } : null} />
    </QueryClientProvider>,
  );
}

it("shows a suite's results only in the environment they came from", () => {
  expect(render(shop)).toContain("1 of 1 passing");
  const other = render(empty);
  expect(other).toContain("1 test, not run yet");
  expect(other).not.toMatch(/1 of 1|>passed</);
  expect(render(empty, { suites: [{ file: "suites/checkout.toml", scenarios: [cart], environment: empty }] })).toContain("1 of 1 passing");
});

it("shows a test's result only in the environment it came from", () => {
  expect(render(shop, { suites: [] })).toContain("Last run");
  const other = render(empty, { suites: [] });
  expect(other).toContain("Not run yet");
  expect(other).not.toMatch(/Last run|>passed</);
});

it("keeps an error from another environment out of a test", () => {
  const run = { matrix: null, test: cart, row: cart, queue: [], step: 0, startedAt: 1, done: true, error: "No products" };
  expect(render(shop, { suites: [], runs: [{ ...run, environment: shop }] })).toContain("No products");
  expect(render(shop, { suites: [], runs: [{ ...run, environment: empty }] }).split("Test plan")[0]).not.toContain("No products");
});

const moduleFor = (file: string, name: string): CatalogModule => ({
  file,
  name,
  revision: "v1",
  app: "example",
  cockpit: null,
  block: [],
  inspect_only: [],
  actions: [{ id: "review", name: "Review", from: "Draft", to: "Preview", steps: [] }],
  scenarios: [{ id: "first", name: "Review", feature: "Draft", requires: "", actions: ["review"], values: {}, mode: "inspect" }],
});
const base = moduleFor("catalog/preview.toml", "Preview");
const generated = moduleFor("catalog/plan-one.toml", "Preview · aaaaaa");
const fault = moduleFor("catalog/plan-two.toml", "Preview · bbbbbb");
const onlyCatalog = { suites: [], tests: [], environments: [], catalog: [fault, generated, base] };
const inventory: Inventory = {
  revision: "v1",
  requirements: [
    { id: "one", title: "Rotate the display", priority: "normal", cases: [], generate: { from: base.file + "#first", exercise: "rotate" } },
    {
      id: "two",
      title: "Detect queue write",
      priority: "high",
      cases: [],
      probe: true,
      generate: { from: base.file + "#first", fixture: "queue" },
    },
  ],
  proposals: {
    one: { file: generated.file, scenario: "first", revision: "v1" },
    two: { file: fault.file, scenario: "first", revision: "v1" },
  },
};
const sidebar = (html: string) => html.match(/<aside[^>]*>[\s\S]*?<\/aside>/)?.[0] ?? "";
it("groups the six library tools, keeps creation actions and drops empty section tutorials", () => {
  const html = render(shop, onlyCatalog, inventory);
  const nav = sidebar(html);
  const tools = nav.match(/<details[^>]*>[^]*?Testing tools[^]*?<\/details>/)?.[0] ?? "";
  for (const tool of ["Replay trace", "Parallel checkout", "Synthetic checkout", "Restore state", "Case editor", "Repository audit"])
    expect(tools).toContain(tool);
  for (const label of [
    "New module",
    "New test",
    "New environment",
    "New suite",
    "Set up Lab",
    "Catalog overview",
    "Create from screen map",
  ])
    expect(nav).toContain(label);
  expect(nav.replace(/<[^>]*>/g, "")).not.toMatch(/A suite runs|An environment installs|Choose a mapped screen|1 action · 1 scenario/);
  expect(nav).toContain('title="Preview · 1 action · 1 scenario"');
  expect(html).toContain("Coverage view");
  expect(html).toContain("Features (0/1)");
  expect(html).toContain("0 of 2 passed");
  expect(html).toContain('aria-label="Inspect Rotate the display · Preview · Draft"');
  expect(html).not.toContain("Preview · aaaaaa");
  expect(html).not.toContain("Pick a test");
});
it("lists original modules before named variants and reveals the selected probe", () => {
  const html = render(shop, onlyCatalog, inventory, fault.file);
  const nav = sidebar(html);
  expect(nav).toContain("Search catalog");
  expect(nav).toMatch(/>Preview<[^]*Generated cases[^]*Rotate the display[^]*Fault probes[^]*Detect queue write/);
  expect(nav).not.toMatch(/>Preview · [ab]{6}</);
  expect(nav).toMatch(/<details[^>]*open=""[^>]*>[^]*Fault probes[^]*aria-current="page"[^]*Detect queue write/);
  expect(html).toMatch(/<h2[^>]*>Detect queue write<\/h2>/);
  expect(html).not.toContain('aria-label="Choose a scenario"');
  const pair = { ...base, scenarios: [...base.scenarios, { ...base.scenarios[0], id: "other", name: "Other" }] };
  expect(render(shop, { ...onlyCatalog, catalog: [pair] }, inventory, pair.file)).toContain('aria-label="Choose a scenario"');
  expect(sidebar(render(shop, onlyCatalog, inventory))).not.toContain('open=""');
});
it("keeps unmatched catalog files accessible without borrowing a stale requirement name", () => {
  const changed = { ...generated, revision: "v2" };
  const nav = sidebar(render(shop, { ...onlyCatalog, catalog: [changed, base] }, inventory));
  expect(nav).toContain("Preview · aaaaaa");
  expect(nav).not.toContain("Rotate the display");
});
