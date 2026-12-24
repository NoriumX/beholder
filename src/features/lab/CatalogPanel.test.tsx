import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { invoke } from "../../lib/tauri";
import { labQueryKey } from "../../queries/lab";
import { routesQueryKey } from "../../queries/routes";
import type { RouteFileStatus } from "../../store/types";
import { screenmapQueryKey } from "../../queries/screenmap";
import { element, status } from "../screenmap/fixtures";
import type { ScreenMap } from "../screenmap/types";
import { CatalogPanel } from "./CatalogPanel";
import type { CatalogModule } from "./catalog";
import type { Lab, LabRunning } from "./types";

async function shop() {
  return (await invoke<Lab>("lab_read")).catalog!.find((m) => m.file === "catalog/shop.toml")!;
}

function render(module: CatalogModule, serial: string | null, map?: ScreenMap, runs: LabRunning[] = [], files?: RouteFileStatus[], catalog?: CatalogModule[]) {
  const client = new QueryClient();
  if (catalog) client.setQueryData(labQueryKey, { catalog });
  if (files) client.setQueryData(routesQueryKey([]), files);
  if (map) client.setQueryData(screenmapQueryKey(module.app), { ...status, map });
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <CatalogPanel module={module} serial={serial} runs={runs} runBar={null} renderResult={(run) => run.passed + " checks"} />
    </QueryClientProvider>,
  );
}

describe("Lab catalog", () => {
  it("offers manual composition without a prompt or local text interpreter", async () => {
    const html = render(await shop(), null);
    expect(html).toContain("Compose scenario");
    expect(html).not.toMatch(/Describe scenario|Build plan|Draft from action names/);
  });

  it("offers only independently schedulable profiles alongside a draft", async () => {
    const module = await shop();
    module.regressions = [module.scenarios[0].id];
    module.parallelInstall = true;
    module.fresh_install = { avd: "First", apk: "demo.apk", version_code: 1 };
    const peer = { ...module, name: "Another draft", file: "other", fresh_install: { ...module.fresh_install, avd: "Second" } };
    const view = () => render(module, null, undefined, [], undefined, [module, peer]);
    expect(view()).toContain("Another draft ·");
    expect(view()).toContain("This profile only");
    peer.fresh_install.avd = "first";
    expect(view()).not.toContain("Run alongside");
    peer.fresh_install.avd = "Second";
    peer.regressions = [];
    expect(view()).not.toContain("Run alongside");
  });

  it("exposes scheduling only on eligible drafts without a one-time approval", async () => {
    const module = await shop();
    expect(render(module, null)).not.toContain("Schedule two runs");
    module.regressions = [module.scenarios[0].id];
    expect(render(module, null)).toContain("Schedule two runs");
    module.scenarios[0].draft_only = true;
    expect(render(module, null)).not.toContain("Schedule two runs");
  });

  it("opens checks for the selected attempt and distinguishes missing evidence from a failure", async () => {
    const module = await shop();
    const selected = module.scenarios[0];
    selected.last = {
      ok: false, failed: 1, passed: 2, skipped: 0, errored: 0, durationMs: 1200, startedAt: 10,
      businessIncomplete: true,
      businessChecks: [{ layer: "SQLite", label: "Rows", expected: "1", observed: null, status: "missing" }],
    };
    const view = render(module, null);
    expect(view).toContain("Business checks");
    expect(view).toContain("Incomplete");
    expect(render(module, null, undefined, [{ catalog: module.file, row: selected.id, matrix: null, step: 1, queue: [], startedAt: 20 }])).not.toContain("Business checks");
  });

  it("offers a second clean install only for a distinct eligible profile", async () => {
    const module = await shop();
    module.parallelInstall = true;
    module.fresh_install = { avd: "Second", apk: "demo.apk", version_code: 1 };
    const peer = { matrix: null, row: "cart", step: 0, queue: [], startedAt: 10, catalog: "catalog/other.toml", profile: "First" };
    const view = (...runs: LabRunning[]) => render(module, null, undefined, runs);
    expect(view(peer)).toContain("Run in parallel");
    expect(view({ ...peer, profile: "second" })).not.toContain("Run in parallel");
    expect(view({ ...peer, catalog: module.file })).not.toContain("Run in parallel");
    expect(view({ ...peer, exclusive: true })).not.toContain("Run in parallel");
    expect(view(peer, { ...peer, profile: "Third" })).not.toContain("Run in parallel");
    expect(view(peer, { ...peer, done: true })).toContain("Run in parallel");
    const own = { ...peer, catalog: module.file, row: module.scenarios[0].id, profile: "Second" };
    expect(view(peer, own)).toContain(" · Running</option>");
    expect(view(peer, { ...own, stopped: true })).toContain(" · Stopping</option>");
    module.parallelInstall = false;
    expect(view(peer)).not.toContain("Run in parallel");
  });

  it("keeps a stopped install accessible without reporting a failed check", async () => {
    const module = await shop();
    module.scenarios[0].last = {
      ok: false, passed: 0, failed: 0, skipped: 1, errored: 0, durationMs: 0, startedAt: 1,
      folder: "runs/_catalog/shop/browse/rev/attempt",
      attempt: { id: "attempt", profile: "Test_Lab", serial: null, startedAt: 1, finishedAt: 2101, status: "stopped" },
    };
    const view = render(module, null);
    expect(view).toContain("Stopped");
    expect(view).toContain("Run folder");
    expect(view).toContain("Test_Lab");
    expect(view).not.toContain("0 checks");
    expect(view).not.toContain("Failed");
  });

  it("checks local routes without asking for an external service connection", async () => {
    const module = await shop();
    module.scenarios.shift();
    expect(render(module, "emulator")).toContain("Cockpit · External");
    module.cockpit = null;
    module.local = { environment: "Cart preview", services: ["cart"] };
    const view = render(module, "emulator");
    expect(view).toContain("Local routes · Cart preview");
    expect(view).toContain("Check services");
    expect(view).toContain("restricts captured requests to local reads");
    expect(view).not.toContain("Cockpit");
    expect(view).not.toContain("Connect services");
    expect(view).toContain("Choose route file");
  });

  it("keeps required routes together in one file and separates connection from service health", async () => {
    const module = await shop();
    module.cockpit = null;
    module.local = { environment: "Preview", services: ["cart", "stock", "orders"] };
    const file = (name: string, ...ids: string[]) => ({
      name, path: name + ".json", error: null,
      routes: ids.map((id) => ({ id, key: name + id, host: null, path_prefix: "/" + id, target: "http://localhost:9001", enabled: false })),
    });
    const view = (...files: RouteFileStatus[]) => render(module, null, undefined, [], files);
    const partial = view(file("Preview", "stock"), file("Other", "cart", "orders"));
    expect(partial).toContain("1 of 3 routes connected");
    expect(partial).toContain("Missing cart, orders");
    expect(view(file("Other", "stock", "cart", "orders"))).toContain("Connect the Preview route file");
    expect(view(file("Preview"), file("Preview"))).toContain("Multiple route files");
    const ready = view(file("Preview", "cart", "orders", "stock", "extra"));
    expect(ready).toContain("3 of 3 routes connected");
    expect(ready).not.toContain("Local services ready");
  });

  it("compares only successful, distinct visibility checks against named screens of the same app", async () => {
    const module = await shop();
    const action = module.actions.find((a) => a.id === module.scenarios[0].actions[0])!;
    const ids = ["entry", "total", "next", "missing", "submit"];
    action.steps = ids.map((visible) => ({ visible }));
    module.scenarios[0].last = {
      ok: false, passed: 6, failed: 1, errored: 0, skipped: 0, durationMs: 123, startedAt: 1,
      businessChecks: [{ layer: "UI", label: "Visible controls", expected: "7", observed: "6", status: "failed" }],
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
    expect(view.match(/Business checks/g)).toHaveLength(1);
    expect(view).toContain("4 checked IDs");
    expect(view).toContain("1 unique");
    expect(view).toContain("1 shared");
    expect(view).toContain("2 missing");
    expect(view).toContain("Cart · Payment");
    for (const screens of [[], [screen("(no screen view)", "entry")], [{ ...screen("Cart", "entry"), visits: 0 }]]) {
      const empty = render(module, null, { ...map, screens });
      expect(empty).toContain("No named screens recorded");
      expect(empty).not.toContain("4 missing");
    }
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
    expect(view).toContain("This run uses its own capture");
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
    module.scenarios[0].last = {
      ok: false, passed: 0, failed: 0, skipped: 1, errored: 0, durationMs: 500, startedAt: 1,
      baseline: { environment: "shop", fixture: "demo", versionName: null, verifiedAfter: true, androidConnectivity: "simulated" },
    };
    expect(render(module, null)).toContain("Probes unverified");
    module.scenarios[0].last = {
      ...module.scenarios[0].last, baseline: undefined,
      attempt: {
        id: "one", profile: "Sample", serial: "emulator-5554", startedAt: 1, finishedAt: 501, status: "stopped",
        connectivity: { previousNetwork: 100, network: 101, wifi: true, http: 204, https: 204 },
      },
    };
    const view = render(module, null);
    expect(view).toContain("Stopped");
    expect(view).toContain("Wi-Fi · Network 100 → 101");
    expect(view).toContain("Local probes · HTTP 204 · HTTPS 204");
    expect(view).not.toContain("Probes unverified");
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

  it("shows the pinned draft and requires both snapshots before confirming zero writes", async () => {
    const module = await shop();
    module.cockpit = null;
    module.local = { environment: "shop", services: ["cart"], fixture: { id: "demo", service: "cart", draft_revision: "r4" } };
    const view = () => render(module, "emulator");
    expect(view()).toContain("Draft revision · r4");
    expect(view()).not.toContain("Draft counters verified");
    const before = { revision: "r4", orders: 0, outbox: 0, pending: 0, enqueued: 0 };
    const baseline = { environment: "shop", fixture: "demo", versionName: null, verifiedAfter: true, draft: { before, after: { ...before } } };
    module.scenarios[0].last = { ok: true, passed: 1, failed: 0, skipped: 0, errored: 0, startedAt: 1, durationMs: 6, baseline };
    expect(view()).toContain("Draft counters verified");
    expect(view()).toContain("orders 0 → 0");
    module.local.fixture!.service_revisions = { cart: "r2" };
    expect(view()).toContain("Service revisions unverified");
    expect(view()).not.toContain("Draft counters verified");
    module.scenarios[0].last.baseline!.serviceRevisions = { cart: "r2" };
    expect(view()).toContain("cart @ r2");
    expect(view()).toContain("Draft counters verified");
    baseline.draft.after.enqueued = 1;
    expect(view()).toContain("Unexpected draft activity");
    expect(view()).toContain("enqueued 0 → 1");
    module.scenarios[0].last.baseline = { ...baseline, draft: { before, after: null } };
    expect(view()).toContain("Draft counters unverified");
    expect(view()).toContain("pending 0 → —");
    expect(view()).not.toContain("Draft counters verified");
  });

  it("only verifies parallel draft counters from the displayed clean install", async () => {
    const module = await shop();
    module.cockpit = null;
    module.local = { environment: "shop", services: ["cart"], fixture: { id: "demo", service: "cart", draft_revision: "r4", scoped_draft: true } };
    const before = { revision: "r4", orders: 0, outbox: 0, pending: 0, enqueued: 0, runId: "one" };
    const draft = { before, after: { ...before, runId: "two" } };
    const view = () => render(module, "emulator");
    module.scenarios[0].last = {
      ok: true, passed: 1, failed: 0, skipped: 0, errored: 0, startedAt: 1, durationMs: 6, folder: "runs/one",
      attempt: { id: "one", profile: "demo", serial: null, startedAt: 1, finishedAt: 7, status: "passed" },
      baseline: { environment: "shop", fixture: "demo", versionName: null, verifiedAfter: true, draft },
    };
    expect(view()).toContain("Separate counters per run");
    expect(view()).not.toContain("Draft counters verified");
    draft.after.runId = "one";
    expect(view()).toContain("Draft counters verified");
    module.scenarios[0].draft_only = true;
    expect(view()).toContain("Approve isolation &amp; run");
    expect(view()).not.toContain("Draft counters verified");
    Object.assign(before, { routing: "draft-only" });
    expect(view()).not.toContain("Draft counters verified");
    Object.assign(draft.after, { routing: "draft-only" });
    expect(view()).toContain("Draft-only routing verified for this run");
    module.scenarios[0].last.folder = "runs/two";
    expect(view()).not.toContain("Draft counters verified");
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
    expect(render(module, "emulator")).not.toContain("Receipt matched");
    module.local = module.cockpit!;
    module.cockpit = null;
    const proof = module.scenarios[0].last.baseline.simulation!;
    proof.runId = "sample-run";
    proof.receiptId = "receipt-123";
    expect(render(module, "emulator")).toContain("Receipt matched · Receiver queue empty");
    expect(render(module, "emulator")).toContain("Receipt receipt-");
    const active = render(module, null, undefined, [{
      matrix: null, catalog: module.file, row: module.scenarios[0].id, step: 4, queue: [], startedAt: 20,
    }]);
    expect(active).not.toContain("Receipt matched");
    expect(active).not.toContain("Receiver queue empty");
    expect(active).not.toContain("Receipt receipt-");
    proof.verified = false;
    expect(render(module, "emulator")).not.toContain("Receipt matched");
    Object.assign(proof, { cancelled: true, receiptId: null, pending: 0, accepted: 0 });
    const stopped = render(module, "emulator");
    expect(stopped).toContain("Submission cancelled · Receiver queue empty · No receipt");
    expect(stopped).not.toContain("Local submission verified");
    proof.pending = 1;
    expect(render(module, "emulator")).not.toContain("Receiver queue empty");
  });

  it("shows independent Android counts after a stop and hides them during the next run", async () => {
    const module = await shop();
    module.local = { environment: "demo", services: ["cart"], fixture: { id: "draft", service: "cart", simulate_post: { service: "cart", path: "/send" } } };
    module.cockpit = null;
    module.fresh_install = { avd: "Test", apk: "demo.apk", version_code: 1, outbox: { database: "app.db", table: "pending", restart_client: true } };
    const scenario = module.scenarios[0];
    scenario.last = {
      ok: false, passed: 0, failed: 0, skipped: 1, errored: 0, durationMs: 50, startedAt: 10,
      attempt: { status: "stopped", startedAt: 10, finishedAt: 60, serial: "emulator-5554", id: "demo", profile: "Test" },
      androidOutbox: { relaunched: true, before: 0, during: 1, after: 0, verified: true },
    };
    const stopped = render(module, null);
    expect(stopped).toContain("Android outbox verified");
    expect(stopped).toContain("App reopened with one pending order");
    expect(stopped).toContain("Before 0 · Sending 1 · After 0");
    expect(stopped).not.toContain("Receiver queue empty");
    const active = render(module, null, undefined, [{ matrix: null, catalog: module.file, row: scenario.id, step: 1, queue: [], startedAt: 70 }]);
    expect(active).not.toContain("Android outbox verified");
    expect(active).not.toContain("After 0");
    scenario.last.androidOutbox = { before: 0, during: null, after: 1, verified: false, error: "Incomplete readings" };
    const incomplete = render(module, null);
    expect(incomplete).toContain("Android outbox unverified");
    expect(incomplete).toContain("Before 0 · Sending — · After 1");
    expect(incomplete).toContain("Incomplete readings");
  });

  it("shows an interrupted POST separately from a recovered status receipt and excludes retry evidence", async () => {
    const module = await shop();
    module.cockpit = null;
    module.local = { environment: "demo", services: ["cart"], fixture: {
      id: "draft", service: "cart", simulate_post: { service: "cart", path: "/send" },
      delivery: { order_id: "sample", restart_receiver: true, observe_ms: 6500 },
    } };
    const scenario = module.scenarios[0];
    scenario.last = {
      ok: true, passed: 1, failed: 0, skipped: 0, errored: 0, durationMs: 12000, startedAt: 10,
      baseline: { environment: "demo", fixture: "draft", versionName: null, verifiedAfter: true,
        simulation: { path: "/send", verified: true, viaStatus: true, runId: "run", receiptId: "receipt" } },
      delivery: {
        verified: true, before: 0, committed: 1, afterRecovery: 1, observedMs: 6500,
        recovery: { receiverExitCode: 87, rowsAtExit: 1, pendingAtExit: 1, acknowledgedAtExit: 0, acknowledgedAfter: 1, recoveryWrites: 0 },
        externalQueue: { enqueued: 1, acknowledged: 1, pending: 0, retryWrites: null, retryAfterMs: null },
      },
    };
    const view = render(module, null);
    expect(view).toContain("POST interrupted · Receipt recovered by GET");
    expect(view).toContain("Receiver restart verified");
    expect(view).toContain("Orders · 0 → 1 → 1 after restart");
    expect(view).toContain("External queue · 1/1 acknowledged · 0 pending");
    expect(view).toContain("No repeat POST during 6.5 s");
    expect(view).not.toContain("Android retry blocked");
    expect(view).not.toContain("Redelivery");
    module.local.fixture!.delivery!.restart_after_ack = true;
    expect(render(module, null)).toContain("Delivery unverified · Missing evidence");
    if (!scenario.last.delivery?.verified || !scenario.last.delivery.recovery) throw new Error("Expected recovery evidence");
    const recovery = scenario.last.delivery.recovery;
    recovery.afterAck = { receiverExitCode: 88, rows: 1, pending: 0, acknowledged: 1, interruptedLookups: 2 };
    const twice = render(module, null);
    expect(twice).toContain("Two receiver exits verified");
    expect(twice).toContain("Exit after PostgreSQL commit");
    expect(twice).toContain("Exit after Redis acknowledgement");
    expect(twice).toContain("Original receipt recovered");
    expect(twice).toContain("Interrupted GETs · 2");
    expect(twice).toContain("0 new orders during recovery");
    recovery.afterAck.interruptedLookups = 0;
    expect(render(module, null)).toContain("Delivery unverified · Missing evidence");
    recovery.afterAck.interruptedLookups = 2;
    module.local.fixture!.delivery!.restart_after_ack = false;
    expect(render(module, null)).toContain("Delivery unverified · Missing evidence");
    delete recovery.afterAck;
    scenario.last.baseline!.simulation!.viaStatus = false;
    expect(render(module, null)).toContain("Delivery unverified · Missing evidence");
  });

  it("reports the database, external queue and blocked retry independently from the receipt", async () => {
    const module = await shop();
    module.cockpit = null;
    module.local = { environment: "demo", services: ["cart"], fixture: {
      id: "draft", service: "cart", simulate_post: { service: "cart", path: "/send" },
      delivery: { order_id: "sample", retry_after_ms: 1500, observe_ms: 7000 },
    } };
    const scenario = module.scenarios[0];
    scenario.last = {
      ok: true, passed: 1, failed: 0, skipped: 0, errored: 0, durationMs: 12000, startedAt: 10,
      delivery: {
        verified: true, before: 0, committed: 1, afterRetry: 1, observedMs: 7000, blockedAfterMs: 3500,
        externalQueue: { enqueued: 2, acknowledged: 2, pending: 0, retryWrites: 0, retryAfterMs: 3000 },
      },
    };
    const view = render(module, null);
    expect(view).toContain("Orders · 0 → 1 → 1 after retry");
    expect(view).toContain("External queue · 2/2 acknowledged · 0 pending");
    expect(view).toContain("Redelivery · 3000 ms · 0 new rows");
    expect(view).toContain("Android retry blocked · 3500 ms into 7000 ms");
    expect(view).not.toContain("Recovery verified");
    module.local.fixture!.delivery!.recover_after_commit = true;
    expect(render(module, null)).toContain("Delivery unverified · Missing evidence");
    Object.assign(scenario.last.delivery!, { recovery: {
      workerExitCode: 86, rowsAtExit: 1, pendingAtExit: 1, acknowledgedAtExit: 0, acknowledgedAfter: 1, recoveryWrites: 0,
    } });
    const recovered = render(module, null);
    expect(recovered).toContain("Recovery verified");
    expect(recovered).toContain("At worker exit · 1 order · 1 pending · 0 acknowledged");
    expect(recovered).toContain("Replacement · 1 acknowledged · 0 new orders");
    const active = render(module, null, undefined, [{ matrix: null, catalog: module.file, row: scenario.id, step: 1, queue: [], startedAt: 70 }]);
    expect(active).not.toContain("acknowledged");
    expect(active).not.toContain("Recovery verified");
    expect(active).toContain("Worker interruption after commit");
    expect(active).toContain("Watch for retries for 7 s");
    scenario.last.delivery = { verified: false, error: "Missing retry" };
    expect(render(module, null)).toContain("Delivery unverified · Missing retry");
    expect(render(module, null)).not.toContain("Android retry blocked");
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
