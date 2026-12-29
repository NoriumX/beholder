import { createRoutesMock, ROUTE_MOCK_COMMANDS } from "./mock";
import { browserMocks, MOCK_COMMANDS } from "../features/mocks/browser";
import { browserLab, demoLab, demoQueue, LAB_DEMO_COMMANDS, stopDemo } from "../features/lab/browser";
import type { AvdInfo } from "../store/types";
import type { DeviceSession } from "../queries/deviceSessions";
import type { Lab, LabRunning, LabTest } from "../features/lab/types";
import type { CatalogAction, CatalogModule, CatalogScenario } from "../features/lab/catalog";
import type { MapTestStep } from "../features/screenmap/testPath";

export const isTauri =
  typeof window !== "undefined" &&
  typeof (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ !== "undefined";

export async function listenTraffic(onBatch: (events: unknown[]) => void): Promise<() => void> {
  if (!isTauri) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  const unlisten = await listen("traffic-batch", (e) => onBatch(e.payload as unknown[]));
  return unlisten;
}

export async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri) return mockInvoke<T>(cmd, args);
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

export async function pickRouteFile(): Promise<string | null> {
  if (!isTauri) return routesMock.pickFile();
  const { open } = await import("@tauri-apps/plugin-dialog");
  const chosen = await open({
    multiple: false,
    directory: false,
    filters: [{ name: "Route file", extensions: ["json"] }],
  });
  return typeof chosen === "string" ? chosen : null;
}

export async function pickFolder(): Promise<string | null> {
  if (!isTauri) return null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const chosen = await open({ multiple: false, directory: true });
  return typeof chosen === "string" ? chosen : null;
}

export async function pickApk(): Promise<string | null> {
  if (!isTauri) return null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const chosen = await open({
    multiple: false,
    directory: false,
    filters: [{ name: "Android package", extensions: ["apk"] }],
  });
  return typeof chosen === "string" ? chosen : null;
}

export async function pickScreenMapDestination(fileName: string): Promise<string | null> {
  if (!isTauri) return null;
  const { save } = await import("@tauri-apps/plugin-dialog");
  return save({ defaultPath: fileName, filters: [{ name: "Screen map", extensions: ["json"] }] });
}

export async function openExternal(url: string): Promise<void> {
  if (!isTauri) {
    window.open(url, "_blank", "noopener");
    return;
  }
  const { openUrl } = await import("@tauri-apps/plugin-opener");
  await openUrl(url);
}

const routesMock = createRoutesMock(typeof window === "undefined" ? "" : (window.location?.search ?? ""));

let mockHostRules: { host: string; action: "skip" | "block"; enabled: boolean; hits: number }[] = [
  { host: "*.b2clogin.com", action: "skip", enabled: true, hits: 14 },
  { host: "ads.example.com", action: "block", enabled: true, hits: 9 },
  { host: "old.example.com", action: "skip", enabled: false, hits: 0 },
];

let mockAlwaysHosts = ["www.google.com", "connectivitycheck.gstatic.com", "play.googleapis.com"];

function hostRulesSnapshot() {
  const ruled = new Set(mockHostRules.filter((r) => r.enabled).map((r) => r.host));
  return {
    rules: mockHostRules,
    failing: ["login.example.com"].filter((host) => !ruled.has(host)),
    always: mockAlwaysHosts,
  };
}

const createdTests: LabTest[] = [];
const catalog: CatalogModule[] = [{
  name: "Order entry", file: "catalog/shop.toml", app: "com.example.shop", revision: "1",
  block: ["/orders*"], inspect_only: ["submit_order"], cockpit: { environment: "demo", services: ["products", "cart"] },
  actions: [
    { id: "open", name: "Open cart", from: "Catalog", to: "Cart", steps: [{ visible: "open_cart", tap: true }, { visible: "cart_title" }] },
    { id: "total", name: "Verify cart total", from: "Cart", to: "Cart", steps: [{ visible: "cart_total", equals_var: "amount" }] },
    { id: "review", name: "Check the order button", from: "Cart", to: "Cart", steps: [{ visible: "submit_order" }] },
  ],
  scenarios: [
    { id: "review", name: "Review a draft", feature: "Cart", requires: "Open a cart with two items.", mode: "inspect",
      actions: ["total", "review"], values: { amount: "$50.00" } },
    { id: "from-products", name: "Check total from catalog", feature: "Products", requires: "Start in the catalog with two items selected.",
      mode: "navigate", actions: ["open", "total", "review"], values: { amount: "$50.00" } },
  ],
}];

const mockAvds: AvdInfo[] = [
  { name: "Pixel_10_Pro_XL", device: "pixel_10_pro_xl", image_tag: "google_apis_playstore_ps16k", abi: "arm64-v8a", api_level: 36, beholder_ready: false, running: false, serial: null },
  { name: "Beholder_Dev", device: "pixel_7", image_tag: "google_apis", abi: "arm64-v8a", api_level: 32, beholder_ready: true, running: true, serial: "emulator-5554" },
  { name: "Pixel_9_QA", device: "pixel_9_pro", image_tag: "google_apis", abi: "arm64-v8a", api_level: 36, beholder_ready: true, running: true, serial: "emulator-5556" },
];

const mockImages = [
  { pkg: "system-images;android-37;google_apis;arm64-v8a", api: 37, tag: "google_apis", abi: "arm64-v8a", installed: false },
  { pkg: "system-images;android-36;google_apis;arm64-v8a", api: 36, tag: "google_apis", abi: "arm64-v8a", installed: true },
];

let mockRuns: LabRunning[] = [];
let mockMapped: string | null = null;
const mockCaptures = new Map<string, { startedAt: number; port: number; package: string | null }>();

async function mockDeviceSessions(): Promise<DeviceSession[]> {
  const { runs } = mockProgress();
  const recording = await routesMock.invoke("screenmap_recording");
  const serials = [...new Set([...mockCaptures.keys(), ...runs.map((run) => run.serial ?? "")])].filter(Boolean);
  return serials.map((serial, i) => {
    const capture = mockCaptures.get(serial);
    const run = runs.find((r) => r.serial === serial);
    return {
      serial,
      device: mockAvds.find((avd) => avd.serial === serial)?.name ?? serial,
      port: capture?.port ?? null,
      package: capture?.package ?? null,
      started_at: run?.startedAt ?? capture?.startedAt ?? 0,
      main: i === 0,
      capturing: capture != null,
      testing: run != null,
      test: run?.test ?? null,
      mapping: recording === true && mockMapped === serial,
    };
  });
}

function mockProgress() {
  const now = Date.now();
  mockRuns = mockRuns.filter((run) => now - run.startedAt < 12_000);
  const runs = mockRuns.map((run) => ({ ...run, step: 1 + Math.floor((now - run.startedAt) / 1000) }));
  return { dir: "/Users/me/e2e-lab", runs, running: runs[0] ?? null };
}

function mockLab(): Lab {
  const step = (index: number, kind: string, target: string, durationMs: number, shutdown = false) => ({
    index,
    kind,
    target,
    status: "pass",
    durationMs,
    shutdown,
  });
  const steps = [
    step(0, "await", "visible id=btn_open_cart", 1900),
    step(2, "tap", "id=btn_open_cart", 3500),
    { ...step(6, "tap", "id=txt_view_products", 400), requests: ["GET /v1/catalog/categories 200"] },
    { ...step(10, "tap", "id=category_1_thumbnail", 600), requests: ["GET /v1/catalog/products?category=1 200", "GET /v1/stock 200"] },
    { ...step(15, "tap", "id=btn_product_0_add", 900), requests: ["POST /orders/draft 403"] },
    step(16, "await", "visible id=btn_product_0_quantity", 5000),
    step(23, "tap", "id=txt_remove_item_0", 600, true),
  ];
  const run = (durationMs: number, vars: Record<string, string>) => ({
    ok: true, passed: 23, failed: 0, errored: 0, skipped: 0, startedAt: Date.now() - 600_000, durationMs, device: "emulator-5554", steps, vars,
  });
  return {
    ...mockProgress(),
    catalog: structuredClone(catalog),
    tests: [
      ...createdTests,
      ...["search-products", "review-cart", "check-delivery", "apply-discount"].map((test, i) => ({
        path: `.argent/e2e/shop/checkout/${test}.yaml`, last: run([34000, 26000, 16000, 43000][i], {}), app: "com.example.shop", steps: 7,
      })),
      { path: ".argent/e2e/shop/auth/sign-in.yaml", last: null, vars: [{ name: "user", default: "", secret: true }, { name: "password", default: "", secret: true }], app: "com.example.shop" },
      { path: ".argent/e2e/shop/checkout/add-to-cart.yaml", last: null, vars: [{ name: "category", default: "1", secret: false }, { name: "product", default: "0", secret: false }], app: "com.example.shop", values: [
        { name: "category", kind: "var", default: "1", moving: false, uses: [{ step: 2, role: "picked" }] },
        { name: "product", kind: "var", default: "0", moving: false, uses: [{ step: 3, role: "picked" }, { step: 4, role: "checked" }] },
        { name: "12 items", kind: "text", default: "", moving: true, uses: [{ step: 4, role: "checked" }] },
      ] },
      { path: ".argent/e2e/shop/open-app.yaml", last: null, vars: [], app: "com.example.shop", steps: 6, values: [
        { name: "MX", kind: "text", default: "", moving: false, uses: [{ step: 1, role: "typed" }] },
        { name: "Browse the catalog", kind: "text", default: "", moving: false, uses: [{ step: 3, role: "checked" }, { step: 4, role: "picked" }] },
      ] },
    ],
    problems: [],
    suites: [
      { file: "suites/checkout.toml", scenarios: ["matrices/shop-plp.toml", ...["search-products", "review-cart", "check-delivery", "apply-discount"].map((test) => `.argent/e2e/shop/checkout/${test}.yaml`)] },
      { file: "suites/smoke.toml", scenarios: [".argent/e2e/shop/open-app.yaml"] },
    ],
    secretsSet: ["SHOP_QA_MX_USER", "SHOP_QA_MX_PASSWORD"],
    environments: [
      {
        file: "environments/shop-qa-mx.toml",
        app: "com.example.shop",
        apk: "/apks/shop-v1.3.20-QA.apk",
        role: "preseller",
        vars: { country: "MX" },
        sign_in: ".argent/e2e/shop/auth/sign-in.yaml",
        clear_data: true,
        sync_clock: true,
        capture: true,
        grant: ["android.permission.ACCESS_FINE_LOCATION", "android.permission.CAMERA"],
        secrets: ["SHOP_QA_MX_USER", "SHOP_QA_MX_PASSWORD"],
        guard: { allow_writes: false, requests: [{ method: "POST", path: "/orders/*" }, { method: "*", path: "/v1/catalog*" }] },
        routes: ["orders"],
        secretsNeeded: ["SHOP_QA_MX_USER", "SHOP_QA_MX_PASSWORD"],
      },
    ],
    matrices: [
      {
        file: "matrices/shop-plp.toml",
        test: ".argent/e2e/shop/checkout/add-to-cart.yaml",
        environment: "shop-qa-mx",
        app: "com.example.shop",
        prerequisite: "Signed in, client detail visible, cart empty",
        rows: [
          { name: "first", vars: { category: "1", product: "0" }, last: run(31400, { category: "1", product: "0" }) },
          { name: "second", vars: { category: "1", product: "1" }, last: { ...run(34800, { category: "1", product: "1" }), guard: ["POST /orders/58213"] } },
          { name: "with-debt", vars: { category: { live: "client with debt", db: "shop.db", sql: "select category from clients where debt > 0 limit 1" }, product: "0" }, last: null },
        ],
      },
    ],
  };
}

function metricsRanges(visits: { screen: string; from: number; to: number }[], args: Record<string, unknown>) {
  if (args.screen) return visits.filter((v) => v.screen === args.screen).map((v) => [v.from, v.to]);
  return args.range ? [args.range] : [];
}

async function mockInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (cmd === "screenmap_set_recording") mockMapped = args?.enabled ? String(args.serial) : null;
  if (ROUTE_MOCK_COMMANDS.includes(cmd)) return routesMock.invoke(cmd, args) as Promise<T>;
  if (MOCK_COMMANDS.includes(cmd)) return browserMocks(cmd, args) as Promise<T>;
  if (LAB_DEMO_COMMANDS.includes(cmd)) return browserLab(cmd, args ?? {}, mockLab()) as T;
  switch (cmd) {
    case "metrics_report": {
      const { default: report } = await import("../features/metrics/report.fixture.json");
      return { ...report, ranges: metricsRanges(report.visits, args ?? {}) } as T;
    }
    case "metrics_clear":
      return undefined as T;
    case "device_sessions":
      return (await mockDeviceSessions()) as T;
    case "capture_start":
    case "capture_restart": {
      const serial = String(args?.serial);
      mockCaptures.set(serial, { startedAt: Date.now(), port: 8080 + mockCaptures.size, package: (args?.package as string | null) ?? null });
      return mockCaptures.get(serial)?.port as T;
    }
    case "capture_stop":
      if (args?.serial) mockCaptures.delete(String(args.serial));
      else mockCaptures.clear();
      if (!mockMapped || !mockCaptures.has(mockMapped)) await routesMock.invoke("screenmap_set_recording", { enabled: false });
      return undefined as T;
    case "adb_status":
      return "/opt/mock/adb" as T;
    case "list_devices":
      return [
        ...mockAvds.filter((a) => a.running).map((a) => ({ serial: a.serial, state: "Online", is_emulator: true, model: a.device })),
        { serial: "ABC123", state: "Online", is_emulator: false, model: "SM S911B" },
      ] as T;
    case "probe_device":
      return {
        probe: {
          serial: String(args?.serial ?? "ABC123"),
          model: "SM-S911B",
          android_release: "14",
          sdk: 34,
          is_emulator: false,
          root: "none",
          system_ca_installed: false,
          companion_version: "0.3.0",
          user_ca_installed: false,
        },
        companion_desktop: true,
        tiers: [
          { tier: "basic", state: "ready", detail: "Logcat, shell, APK install, plain HTTP and Metro." },
          { tier: "user_ca", state: "action", detail: "Install the certificate in Settings and add the config to your debug build." },
          { tier: "full", state: "locked", detail: "Needs Magisk root. Unlocks HTTPS of any app without pinning and the database viewer." },
        ],
      } as T;
    case "lab_read":
      return demoLab(mockLab()) as T;
    case "lab_progress":
    {
      const { runs, running, dir } = mockProgress();
      const demo = demoQueue();
      const all = [...runs, ...demo.runs];
      return { dir, runs: all, running: running ?? all[0] ?? null, queue: demo.queue } as T;
    }
    case "lab_run":
    case "lab_run_parallel": {
      const plans = (args?.assignments ?? [args]) as { serial: string | null; suite?: string; matrices?: string[]; test?: string; matrix?: string }[];
      for (const plan of plans) {
        const row = plan.matrices?.[0] ?? plan.test ?? plan.matrix ?? "test";
        mockRuns.push({
          serial: plan.serial ?? "emulator-5554", suite: plan.suite, row, test: row, matrix: null,
          phase: "Demo run", step: 1, startedAt: Date.now(), queue: plan.matrices?.slice(1) ?? [],
        });
      }
      return undefined as T;
    }
    case "lab_stop":
      stopDemo();
      mockRuns = mockRuns.filter((run) => args?.serial && run.serial !== args.serial);
      return undefined as T;
    case "lab_catalog_create": {
      const file = `catalog/${args?.id}.toml`;
      if (catalog.some((m) => m.file === file)) throw new Error("This module already exists.");
      catalog.push({ file, revision: "1", name: String(args?.name), app: String(args?.package),
        actions: [], scenarios: [], block: [], inspect_only: [], cockpit: null });
      return file as T;
    }
    case "lab_catalog_save": {
      const module = catalog.find((m) => m.file === args?.file);
      if (!module || module.revision !== args?.revision) throw new Error("Refresh the catalog before saving.");
      const addition = args?.addition as { action: CatalogAction } | { scenario: CatalogScenario };
      if ("action" in addition) module.actions.push(addition.action);
      else module.scenarios.push(addition.scenario);
      module.revision = String(Number(module.revision) + 1);
      return undefined as T;
    }
    case "lab_catalog_run":
    case "lab_catalog_check":
      throw new Error("Open the desktop app to check services or run a scenario.");
    case "lab_open":
      throw new Error("Open the desktop app to edit Lab files.");
    case "lab_create_map_test": {
      const path = `.argent/e2e/${args?.name}.yaml`;
      if (mockLab().tests.some((t) => t.path === path)) throw new Error(`${path} already exists`);
      const plan: LabTest["plan"] = [{ kind: "launch", id: null }];
      const values: LabTest["values"] = [];
      for (const { visible, tap, equals } of args?.path as MapTestStep[]) {
        plan.push({ kind: "visible", id: visible }, { kind: "idle", id: null });
        if (equals) {
          values.push({ name: equals, default: "", kind: "text", moving: false, uses: [{ step: plan.length, role: "checked" }] });
          plan.push({ kind: "text", id: visible });
        }
        if (tap) {
          if (typeof tap === "object") {
            values.push({ name: tap.text, default: "", kind: "text", moving: false, uses: [{ step: plan.length, role: "picked" }] });
          }
          plan.push({ kind: "tap", id: typeof tap === "string" ? tap : null });
        }
      }
      createdTests.push({ path, last: null, app: String(args?.app), steps: plan.length, plan, values });
      return path as T;
    }
    case "lab_argent":
      return { found: true, ok: true, version: "0.38.0", minimum: "0.38", command: "/bin/zsh -lic 'argent --version'", output: "0.38.0" } as T;
    case "lab_ready":
      return [
        { id: "argent", title: "Test robot", ok: true, detail: "Argent 0.38.0" },
        { id: "device", title: "Device", ok: true, detail: "emulator-5554 is online" },
        { id: "app", title: "App", ok: true, detail: "shop-v1.3.20-QA.apk is installed when the run starts" },
        { id: "account", title: "Test account", ok: false, detail: "Missing SHOP_QA_MX_PASSWORD" },
        { id: "sign_in", title: "Starts signed in", ok: true, detail: "shop/auth/sign-in" },
        { id: "clock", title: "Device clock", ok: true, detail: "In sync" },
      ] as T;
    case "console_apps":
      return [
        { package: "com.example.shop", pid: 4211 },
        { package: "com.example.bank", pid: null },
      ] as T;
    case "host_rules":
      return hostRulesSnapshot() as T;
    case "set_host_rules":
      mockHostRules = ((args?.rules as { host: string; action: "skip" | "block"; enabled: boolean }[]) ?? []).map(
        (r) => ({ ...r, hits: mockHostRules.find((m) => m.host === r.host)?.hits ?? 0 }),
      );
      mockAlwaysHosts = (args?.always as string[] | undefined) ?? mockAlwaysHosts;
      return hostRulesSnapshot() as T;
    case "current_proxy":
      return null as T;
    case "format_curl":
      return "curl -X GET 'https://mock.dev/api/x'" as T;
    case "export_har":
      return "{}" as T;
    case "list_avds":
      return structuredClone(mockAvds) as T;
    case "list_images":
      return structuredClone(mockImages.filter((i) => !args?.installedOnly || i.installed)) as T;
    case "install_image": {
      const image = mockImages.find((i) => i.pkg === args?.pkg);
      if (image) image.installed = true;
      return undefined as T;
    }
    case "create_avd": {
      const image = mockImages.find((i) => i.pkg === args?.pkg);
      if (!image || mockAvds.some((a) => a.name === args?.name)) throw new Error("Cannot create this emulator");
      mockAvds.push({ name: String(args?.name), device: String(args?.profile), image_tag: image.tag, abi: image.abi, api_level: image.api, beholder_ready: true, running: false, serial: null });
      return undefined as T;
    }
    case "emulator_launch_slots":
      return 2 as T;
    case "launch_avd": {
      const avd = mockAvds.find((a) => a.name === args?.name);
      if (!avd || avd.running) throw new Error("Cannot start this emulator");
      avd.serial = `emulator-${5554 + mockAvds.filter((a) => a.running).length * 2}`;
      avd.running = true;
      return undefined as T;
    }
    case "resolve_serial_for_avd":
      return mockAvds.find((a) => a.name === args?.name)?.serial as T;
    case "list_device_profiles":
      return ["pixel_7", "pixel_9_pro", "pixel_10_pro_xl"] as T;
    case "run_host_doctor":
      return [] as T;
    case "preview_shell_env":
      return ["export ANDROID_HOME=\"$HOME/Library/Android/sdk\""] as T;
    case "list_apks":
      return [
        { name: "shop-v1.2.14-QA-build-1214-release-RN-from-10-07-2026.apk", url: "https://example.dev/shop-v1.2.14.apk", version: "1.2.14", env: "QA", build: 1214, flavor: "release", date: "10-07-2026", size_bytes: 85689296, last_modified: "Fri, 10 Jul 2026 09:12:44 GMT" },
        { name: "shop-v0.0.5-PROD-build-5-release-RN-from-07-07-2026.apk", url: "https://example.dev/shop-v0.0.5-PROD.apk", version: "0.0.5", env: "PROD", build: 5, flavor: "release", date: "07-07-2026", size_bytes: 220145971, last_modified: "Tue, 07 Jul 2026 10:30:00 GMT" },
        { name: "shop-v0.0.0.1-QA-build-1-automation-RN-from-17-07-2026.apk", url: "https://example.dev/shop-v0.0.0.1.apk", version: "0.0.0.1", env: "QA", build: 1, flavor: "automation", date: "17-07-2026", size_bytes: 91245184, last_modified: "Fri, 17 Jul 2026 08:00:00 GMT" },
        { name: "shop-v0.0.4-QA-build-4-release-RN-from-07-07-2026.apk", url: "https://example.dev/shop-v0.0.4.apk", version: "0.0.4", env: "QA", build: 4, flavor: "release", date: "07-07-2026", size_bytes: 85404672, last_modified: "Mon, 07 Jul 2026 09:12:44 GMT" },
        { name: "shop-v0.0.0-demo-QA-build-1-release-RN-from-20-04-2026.apk", url: "https://example.dev/shop-v0.0.0-demo.apk", version: "0.0.0", env: "QA", build: 1, flavor: "release", date: "20-04-2026", size_bytes: 83856384, last_modified: "Mon, 20 Apr 2026 16:45:12 GMT" },
      ] as T;
    case "apks_download_dir":
      return { dir: "~/Downloads/beholder-apks" } as T;
    case "list_local_apks":
      return ["1.3.7-QA-build-1307-release-RN-from-17-07-2026", "1.3.20-QA-build-1320-release-RN-from-26-11-2026", "1.3.18-PROD-build-1318-release-RN-from-24-11-2026", "1.3.18-QA-build-1318-release-RN-from-21-11-2026", "1.3.10-QA-build-1310-release-RN-from-14-10-2026"].map((v) => ({ name: `shop-v${v}.apk`, path: `/apks/shop-v${v}.apk`, size_bytes: 90_000_000 })) as T;
    case "list_routes":
      return [{ path: "/stack/routes.json", name: "local stack", error: null, routes: [
        { key: "/stack/routes.json::orders", id: "orders", path_prefix: "/v1/orders", host: null, target: "http://127.0.0.1:4000", enabled: false },
        { key: "/stack/routes.json::catalog", id: "catalog", path_prefix: "/v1/catalog", host: null, target: "http://127.0.0.1:4100", enabled: false },
      ] }] as T;
    case "apk_package":
      return "com.example.shop" as T;
    default:
      return undefined as T;
  }
}
