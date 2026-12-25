import { expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { labQueryKey } from "../../queries/lab";
import type { Lab, LabRun } from "./types";

vi.mock("../../lib/tauri", () => ({ invoke: vi.fn(), isTauri: false }));
vi.stubGlobal("window", {});

const { LabView } = await import("./LabView");
const [shop, empty] = ["environments/shop.toml", "environments/empty.toml"];
const cart = ".argent/e2e/cart.yaml";
const passed: LabRun = { ok: true, passed: 1, failed: 0, errored: 0, skipped: 0, startedAt: 1, durationMs: 250 };

function render(environment: string, more: Partial<Lab> = {}) {
  const client = new QueryClient();
  client.setQueryData(["adb-devices"], []);
  client.setQueryData(labQueryKey, {
    dir: "lab", problems: [], matrices: [], running: null, environments: [{ file: shop, app: "shop" }, { file: empty, app: "shop" }],
    suites: [{ file: "suites/checkout.toml", scenarios: [cart] }],
    tests: [{ path: cart, steps: 1, last: passed, results: [{ environment, profile: "", last: passed }] }], ...more,
  } satisfies Lab);
  return renderToStaticMarkup(<QueryClientProvider client={client}><LabView /></QueryClientProvider>);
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
