import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { Lab, LabSuite } from "./types";

vi.mock("../../lib/tauri", () => ({ invoke: vi.fn(), isTauri: false }));
vi.stubGlobal("window", {});

const { SuitePanel, suiteSummary } = await import("./SuitePanel");
const suite: LabSuite = { file: "suites/checkout.toml", scenarios: ["cart.yaml", "discount.yaml"] };
const passed = { ok: true, passed: 1, failed: 0, errored: 0, skipped: 0, startedAt: 1, durationMs: 250 };
const lab: Lab = {
  dir: "lab", suites: [suite], problems: [], matrices: [], running: null,
  tests: [{ path: "cart.yaml", last: passed }, { path: "discount.yaml", last: null }],
};

const emulator = { serial: "emulator-5554", state: "Online", is_emulator: true };
const running = { serial: emulator.serial, suite: suite.file, phase: "Preparing", matrix: null, step: 0, queue: [], startedAt: 1, row: "cart" };

function render(devices: typeof emulator[], data: Lab = lab) {
  const client = new QueryClient();
  client.setQueryData(["adb-devices"], devices);
  client.setQueryData(["avds"], [{ name: "Stopped_AVD", serial: null, running: false }]);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <SuitePanel lab={data} suite={suite} env={data.environments?.[0]}
        onOpen={vi.fn()} onEditEnvironment={vi.fn()} onDelete={vi.fn()} />
    </QueryClientProvider>,
  );
}

describe("suite controls", () => {
  it("offers emulators without choosing a stopped device or asking for a mode", () => {
    const html = render([]);
    expect(html).toContain("Add emulators");
    expect(html).toContain("No devices online");
    expect(html).not.toMatch(/Stopped_AVD|Single device|Parallel|Run mode|Run selected/);
  });

  it("offers a preview for separate suites without running them", () => {
    const html = render([emulator, { ...emulator, serial: "emulator-5556" }], {
      ...lab, suites: [suite, { file: "suites/shipping.toml", scenarios: ["delivery.yaml"] }],
      tests: [...lab.tests, { path: "delivery.yaml", steps: 2, last: null }],
    });
    expect(html).toContain("Assign 2 suites");
    expect(html).not.toContain("Run on 2 devices");
  });

  it("keeps the other suite result visible when both devices finish", () => {
    const second = { file: "suites/shipping.toml", scenarios: ["delivery.yaml"] };
    const html = render([emulator, { ...emulator, serial: "emulator-5556" }], {
      ...lab, suites: [suite, second],
      runs: [{ ...running, suite: second.file, serial: "emulator-5556", done: true, error: "Delivery failed" }],
    });
    expect(html).toContain("Delivery failed");
    expect(html).toContain("shipping");
  });

  it("uses the same list and selects the only online emulator", () => {
    const html = render([emulator]);
    expect(html).toContain("Device status");
    expect(html).toContain("Run on 1 device");
    expect(html).not.toMatch(/Single device|Parallel|Run mode/);
  });

  it("keeps one status and stop action per run when a device disconnects", () => {
    const runs = [running, { ...running, serial: "emulator-5556" }];
    const html = render([emulator], { ...lab, runs });
    expect(html.match(/Preparing/g)).toHaveLength(2);
    expect(html.match(/aria-label="Stop emulator-/g)).toHaveLength(2);
    expect(html.match(/Stop all/g)).toHaveLength(1);
    expect(html.match(/aria-label="Device status"/g)).toHaveLength(1);
    expect(html).not.toContain("Run selected");
  });

  it("shows the actual device for a run started without a serial", () => {
    const html = render([emulator], { ...lab, runs: [{ ...running, serial: null, device: emulator.serial }] });
    expect(html.match(/Preparing/g)).toHaveLength(1);
    expect(html).toContain('aria-label="Stop emulator-5554"');
    expect(html).not.toContain("Stop all");
  });

  it("shows the current test instead of its previous passing result", () => {
    const html = render([emulator], { ...lab, runs: [{ ...running, test: "cart.yaml" }] });
    expect(html).toContain(">Running</span>");
    expect(html).not.toContain(">passed</span>");
    expect(html).toContain("Last results");
  });

  it("keeps the configured emulator available for automatic startup", () => {
    const html = render([], { ...lab, environments: [{ file: "QA", app: "shop", avd: "Stopped_AVD" }] });
    expect(html).toContain("Stopped_AVD");
    expect(html).toContain("Start &amp; run");
  });

  it("leaves out what a run in another environment said", () => {
    const run = { ...running, done: true, warnings: ["Old build"], environment: "environments/empty.toml", results: [{ scenario: "cart.yaml", row: "cart", ok: false, error: "No products" }] };
    const environments = [{ file: "environments/shop.toml", app: "shop" }, { file: "environments/empty.toml", app: "shop" }];
    const suiteTests = (html: string) => html.slice(html.indexOf("Suite tests"));
    const other = render([], { ...lab, environments, runs: [run] });
    expect(suiteTests(other)).toContain(">passed</span>");
    expect(suiteTests(other)).not.toContain("No products");
    expect(other).not.toContain("Old build");
    expect(other).toContain("checkout · Empty");
    const own = render([], { ...lab, environments, runs: [{ ...run, environment: "environments/shop.toml" }] });
    expect(suiteTests(own)).toContain("No products");
    expect(own).toContain("Old build");
  });

  it("distinguishes missing results from failed checks", () => {
    expect(suiteSummary(lab, suite)).toEqual({ text: "1 of 2", failing: false });
    const failed = { path: "discount.yaml", last: { ...passed, ok: false, passed: 0, failed: 1 } };
    expect(suiteSummary({ ...lab, tests: [lab.tests[0], failed] }, suite).failing).toBe(true);
  });
});
