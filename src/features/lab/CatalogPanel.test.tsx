import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { invoke } from "../../lib/tauri";
import { screenmapQueryKey } from "../../queries/screenmap";
import { element, status } from "../screenmap/fixtures";
import type { ScreenMap } from "../screenmap/types";
import { CatalogPanel } from "./CatalogPanel";
import type { CatalogModule } from "./catalog";
import type { Lab } from "./types";

async function shop() {
  return (await invoke<Lab>("lab_read")).catalog!.find((m) => m.file === "catalog/shop.toml")!;
}

function render(module: CatalogModule, serial: string | null, map?: ScreenMap) {
  const client = new QueryClient();
  if (map) client.setQueryData(screenmapQueryKey(module.app), { ...status, map });
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <CatalogPanel module={module} serial={serial} running={null} runBar={null} renderResult={(run) => run.passed + " checks"} />
    </QueryClientProvider>,
  );
}

describe("Lab catalog", () => {
  it("compares only successful, distinct visibility checks against named screens of the same app", async () => {
    const module = await shop();
    const action = module.actions.find((a) => a.id === module.scenarios[0].actions[0])!;
    const ids = ["entry", "total", "next", "missing", "submit"];
    action.steps = ids.map((visible) => ({ visible }));
    module.scenarios[0].last = {
      ok: false, passed: 6, failed: 1, errored: 0, skipped: 0, durationMs: 123, startedAt: 1,
      steps: [...ids, "entry", "other"].map((id, index) => ({
        index, kind: "await", status: id === "submit" ? "fail" : "pass", target: "visible id=" + id,
      })),
    };
    const screen = (name: string, ...ids: string[]) => ({ ...status.map.screens[0], name, elements: ids.map((id) => element(id, 0)) });
    const map = {
      ...status.map, app: module.app,
      screens: [screen("Cart", "entry", "total"), screen("Payment", "total"), screen("(no screen view)", "next"),
        { ...screen("Review"), elements: [{ ...element("missing", 0), kind: "text" as const }] }],
    };
    const view = render(module, null, map);
    expect(view).toContain("4 checked IDs");
    expect(view).toContain("1 unique");
    expect(view).toContain("1 shared");
    expect(view).toContain("2 missing");
    expect(view).toContain("Cart · Payment");
    expect(render(module, null, { ...map, app: "another.app" })).not.toContain("Cart · Payment");
  });

  it("runs the temporary profile without borrowing the selected device", async () => {
    const module = await shop();
    module.scenarios.shift();
    module.fresh_install = {
      avd: "Sample_Lab", apk: "sample.apk", version_code: 12,
      required_packages: ["com.example.maps"], location: { latitude: -23.5, longitude: -46.6 },
    };
    const view = render(module, null);
    expect(view).toContain("Run clean install");
    expect(view).toContain("Temporary emulator · Build 12");
    expect(view).toContain("sample.apk");
    expect(view).toContain("Required packages · com.example.maps");
    expect(view).toContain("Test location · -23.5, -46.6");
    expect(view).not.toContain("Select an Android device");
    expect(view).not.toContain("Current session");
    expect(render(module, "emulator-5556")).not.toContain("emulator-5556");
  });

  it("displays read-only checks, protected controls and current evidence before running", async () => {
    const module = await shop();
    module.scenarios[0].last = { ok: true, passed: 5, failed: 0, skipped: 0, errored: 0, durationMs: 1520, startedAt: 1 };
    const view = render(module, null);
    expect(view).toContain("Read only");
    expect(view).toContain("Check only");
    expect(view).toContain("$50.00");
    expect(view).toContain("5 checks");
    expect(view).toContain("Select an Android device");
    expect(view).toMatch(/<button[^>]*disabled[^>]*>[^]*?Run checks/);
    expect(view).not.toContain("Other traffic");
  });

  it("discloses simulated connectivity only for opted-in fixtures", async () => {
    const module = await shop();
    module.cockpit!.fixture = { id: "demo", service: "cart" };
    expect(render(module, null)).not.toContain("Simulated Android connectivity");
    module.cockpit!.fixture.connectivity_service = "cart";
    expect(render(module, null)).toContain("Simulated Android connectivity · cart");
  });

  it("discloses navigation requirements and never simulates real execution", async () => {
    const module = await shop();
    module.scenarios.shift();
    const view = render(module, "emulator");
    expect(view).toContain("Check services");
    expect(view).toContain("Run scenario");
    expect(view).toContain("Other traffic");
    expect(view).not.toContain("Run scope");
    expect(view).toContain("/orders*");
    await expect(invoke("lab_catalog_run")).rejects.toThrow("desktop app");
  });

  it("shows the required build and fixture without claiming readiness before checks", async () => {
    const module = await shop();
    module.version_name = "1.2.3";
    module.cockpit!.fixture = { id: "draft-v1", service: "cart" };
    const view = render(module, "emulator");
    expect(view).toContain("Required fixture · draft-v1");
    expect(view).toContain("1.2.3");
    expect(view).toContain("Only GET requests");
    module.cockpit!.fixture.post_reads = [{ service: "cart", path: "/cart/lookup" }];
    const withReads = render(module, "emulator");
    expect(withReads).toContain("POST /cart/lookup");
    expect(withReads).not.toContain("Only GET requests");
    module.cockpit!.fixture.simulate_post = { service: "cart", path: "/cart/save" };
    const simulation = render(module, "emulator");
    expect(simulation).toContain("Local simulation · POST /cart/save");
    expect(simulation).toContain("One local simulation receipt is required");
    expect(simulation).not.toContain("Only GET requests");
    expect(view).not.toContain("Services and fixture verified");
    expect(view).not.toContain("Fixture verified after last run");
    const baseline = { environment: "br-s2", fixture: "draft-v1", versionName: "1.2.3", verifiedAfter: false };
    module.scenarios[0].last = { ok: false, passed: 5, failed: 1, skipped: 0, errored: 0, durationMs: 123, startedAt: 1, baseline };
    expect(render(module, "emulator")).toContain("Fixture check failed after last run");
    baseline.verifiedAfter = true;
    expect(render(module, "emulator")).toContain("Fixture verified after last run");
    module.scenarios[0].last.baseline = { ...baseline, simulation: { path: "/cart/save", verified: false } };
    expect(render(module, "emulator")).toContain("Local submission unverified");
    module.scenarios[0].last.baseline.simulation!.verified = true;
    expect(render(module, "emulator")).toContain("Local submission verified");
  });

  it("offers a batch only when another read-only scenario stays on this screen", async () => {
    const module = await shop();
    expect(render(module, "emulator")).not.toContain("Run scope");
    module.scenarios.push({ ...module.scenarios[0], id: "again", name: "Check again" });
    const view = render(module, "emulator");
    expect(view).toContain("Run scope");
    expect(view).toContain("Cart · 2 checks on Cart");
    expect(view).not.toContain("3 checks on Cart");
  });

  it("keeps preview edits and refuses a stale editor", async () => {
    const file = await invoke<string>("lab_catalog_create", { id: "inventory", name: "Inventory", package: "com.example.shop" });
    const args = { file, revision: "1", addition: { action: (await shop()).actions[1] } };
    await invoke("lab_catalog_save", args);
    await expect(invoke("lab_catalog_save", args)).rejects.toThrow("Refresh");
    const saved = (await invoke<Lab>("lab_read")).catalog!.find((m) => m.file === file)!;
    expect(saved.actions).toEqual([args.addition.action]);
  });
});
