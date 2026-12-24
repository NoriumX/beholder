import type {
  HttpRequest,
  JoinStatus,
  RouteFileStatus,
  RouteHealth,
  RoutedTo,
  ShareReach,
  SharePreview,
  ShareStatus,
  TrafficEvent,
} from "../store/types";
import { loadEnabledRoutes } from "./prefs";
import { browserReply } from "../features/mocks/browser";
import type { AppSummary, ScreenElement, ScreenMap, SessionRow } from "../features/screenmap/types";

const HOSTS = ["api.mock.dev", "cdn.mock.dev", "auth.mock.dev", "graphql.mock.dev"];
const PATHS = ["/v1/users", "/v1/orders", "/v1/session", "/graphql", "/v1/items?page=2", "/health"];
const DEVICES = ["Beholder_Dev", "Beholder_Dev", "ABC123"];
const METHODS = ["GET", "GET", "GET", "POST", "PUT", "DELETE"];
const STATUSES = [200, 200, 200, 201, 204, 304, 400, 404, 500];

const MOCK_ROUTES_PATH = "/mock/routes.json";

function mockRoute(id: string, port: number, path = MOCK_ROUTES_PATH) {
  return {
    key: `${path}::${id}`,
    id,
    path_prefix: `/v1/${id}`,
    host: null,
    target: `http://127.0.0.1:${port}`,
    enabled: false,
  };
}

const MOCK_ROUTE_FILES: RouteFileStatus[] = [
  {
    path: MOCK_ROUTES_PATH,
    name: "local stack",
    error: null,
    routes: [mockRoute("orders", 4010), mockRoute("items", 4020), mockRoute("session", 4030)],
  },
  {
    path: "/mock/draft.json",
    name: "draft.json",
    error: "unsupported route file version 2 (supported: 1)",
    routes: [],
  },
];

const MOCK_DISCOVERED = [
  { id: "dev", label: "Dev", path: "/mock/routes-dev.json", hint: "make dev" },
  { id: "staging", label: "Staging", path: "/mock/routes-staging.json", hint: "make staging" },
  { id: "preview", label: "Preview", path: "/mock/routes-broken.json", hint: null },
];

const MOCK_BROKEN = "invalid route file: missing field `routes` at line 1 column 14";

function mockFile(path: string): RouteFileStatus {
  const known = MOCK_ROUTE_FILES.find((file) => file.path === path);
  if (known) return known;
  const base = path.includes("staging") ? 5000 : 4000;
  return {
    path,
    name: path.split("/").pop()?.replace(/\.json$/, "") ?? path,
    error: null,
    routes: ["orders", "items", "session"].map((id, i) => mockRoute(id, base + (i + 1) * 10, path)),
  };
}

function mockHealth(target: string): RouteHealth {
  return /:(4020|50\d\d)$/.test(target) ? "down" : "up";
}

export const SCREENMAP_MOCK_COMMANDS = [
  "screenmap_recording",
  "screenmap_set_recording",
  "screenmap_apps",
  "screenmap_current",
  "screenmap_screen",
  "screenmap_reset",
  "screenmap_save",
  "screenmap_requests",
];

export const ROUTE_MOCK_COMMANDS = [
  ...SCREENMAP_MOCK_COMMANDS,
  "list_routes",
  "reload_routes",
  "routes_health",
  "discover_routes",
  "connect_route_file",
  "remove_route_file",
  "preview_share",
  "join_share",
  "leave_share",
  "cancel_join",
  "set_share_enabled",
  "set_share_country",
  "share_status",
];

type MockElement = ScreenElement;

function el(id: string, kind: MockElement["kind"], taps: number, bounds: MockElement["bounds"]): MockElement {
  return { id, kind, taps, bounds };
}

function via(element: string, count: number) {
  return { element, count };
}

function shopMap(now: number): ScreenMap {
  const min = 60_000;
  const start = now - 8 * min;
  return {
    version: 2,
    app: "com.example.shop",
    generatedAt: now,
    screens: [
      {
        name: "HOME",
        navigator: "ShopNavigator",
        visits: 9,
        firstSeen: now - 3 * 86_400_000,
        lastSeen: now - 2 * min,
        elements: [
          el("btn_search", "testId", 6, [0.06, 0.08, 0.88, 0.06]),
          el("btn_category_0", "testId", 4, [0.06, 0.2, 0.4, 0.14]),
          el("btn_cart", "testId", 3, [0.8, 0.94, 0.14, 0.05]),
          el("btn_settings", "testId", 0, [0.06, 0.94, 0.14, 0.05]),
          el("Promo banner", "desc", 0, [0.06, 0.38, 0.88, 0.2]),
        ],
      },
      {
        name: "CATALOG",
        navigator: "ShopNavigator",
        visits: 5,
        firstSeen: now - 2 * 86_400_000,
        lastSeen: now - 5 * min,
        elements: [
          el("btn_product_0", "testId", 5, [0.04, 0.16, 0.44, 0.3]),
          el("btn_product_1", "testId", 2, [0.52, 0.16, 0.44, 0.3]),
          el("btn_filter", "testId", 0, [0.74, 0.07, 0.2, 0.05]),
          el("Sort by price", "text", 0, null),
        ],
      },
      {
        name: "PRODUCT",
        navigator: "ShopNavigator",
        visits: 4,
        firstSeen: start + 2 * min,
        lastSeen: now - 4 * min,
        elements: [
          el("btn_add_to_cart", "testId", 4, [0.06, 0.86, 0.88, 0.07]),
          el("btn_favourite", "testId", 1, [0.84, 0.08, 0.1, 0.05]),
          el("btn_share", "testId", 0, [0.7, 0.08, 0.1, 0.05]),
        ],
      },
      {
        name: "CART",
        navigator: "ShopNavigator",
        visits: 3,
        firstSeen: start + 3 * min,
        lastSeen: now - 3 * min,
        elements: [
          el("btn_checkout", "testId", 2, [0.06, 0.88, 0.88, 0.07]),
          el("btn_remove_item_0", "testId", 1, [0.8, 0.22, 0.12, 0.05]),
          el("btn_promo_code", "testId", 0, [0.06, 0.7, 0.88, 0.06]),
        ],
      },
      {
        name: "CHECKOUT",
        navigator: "ShopNavigator",
        visits: 1,
        firstSeen: start + 5 * min,
        lastSeen: start + 5 * min,
        elements: [el("btn_pay", "testId", 0, [0.06, 0.88, 0.88, 0.07])],
      },
      { name: "SETTINGS", navigator: "ShopNavigator", visits: 0, firstSeen: 0, lastSeen: 0, elements: [] },
    ],
    transitions: [
      { from: "HOME", to: "CATALOG", count: 4, declared: false, via: [via("btn_category_0", 3), via("btn_search", 1)] },
      { from: "CATALOG", to: "HOME", count: 2, declared: false, via: [] },
      { from: "CATALOG", to: "PRODUCT", count: 7, declared: false, via: [via("btn_product_0", 5), via("btn_product_1", 2)] },
      { from: "PRODUCT", to: "CART", count: 3, declared: false, via: [via("btn_add_to_cart", 3)] },
      { from: "HOME", to: "CART", count: 1, declared: false, via: [via("btn_cart", 1)] },
      { from: "CART", to: "CHECKOUT", count: 1, declared: false, via: [] },
      { from: "HOME", to: "SETTINGS", count: 0, declared: true, via: [] },
    ],
    sessions: [
      { id: now - 3 * 86_400_000, startedAt: now - 3 * 86_400_000, endedAt: now - 3 * 86_400_000 + 14 * min, device: "emulator-5554", newScreens: 3, newTaps: 9 },
      { id: now - 86_400_000, startedAt: now - 86_400_000, endedAt: now - 86_400_000 + 22 * min, device: "emulator-5554", newScreens: 1, newTaps: 6 },
      { id: start, startedAt: start, endedAt: now, device: "emulator-5554", newScreens: 3, newTaps: 11 },
    ],
  };
}

function fleetMap(now: number): ScreenMap {
  const day = 86_400_000;
  return {
    version: 2,
    app: "com.example.fleet",
    generatedAt: now - 2 * day,
    screens: [
      {
        name: "DASHBOARD",
        navigator: "RootNavigator",
        visits: 6,
        firstSeen: now - 6 * day,
        lastSeen: now - 2 * day,
        elements: [
          el("tab_trips", "testId", 3, [0.0, 0.94, 0.33, 0.06]),
          el("tab_map", "testId", 2, [0.33, 0.94, 0.33, 0.06]),
          el("tab_alerts", "testId", 0, [0.66, 0.94, 0.33, 0.06]),
        ],
      },
      {
        name: "TRIPS",
        navigator: "RootNavigator",
        visits: 3,
        firstSeen: now - 6 * day,
        lastSeen: now - 2 * day,
        elements: [el("trip_row_0", "testId", 2, [0.04, 0.16, 0.92, 0.1]), el("btn_export", "desc", 0, null)],
      },
      {
        name: "MAP",
        navigator: "RootNavigator",
        visits: 2,
        firstSeen: now - 5 * day,
        lastSeen: now - 2 * day,
        elements: [el("btn_recenter", "testId", 1, [0.8, 0.8, 0.14, 0.07])],
      },
      { name: "ALERTS", navigator: "RootNavigator", visits: 0, firstSeen: 0, lastSeen: 0, elements: [] },
    ],
    transitions: [
      { from: "DASHBOARD", to: "TRIPS", count: 3, declared: false, via: [via("tab_trips", 3)] },
      { from: "DASHBOARD", to: "MAP", count: 2, declared: false, via: [via("tab_map", 2)] },
      { from: "TRIPS", to: "DASHBOARD", count: 1, declared: false, via: [] },
      { from: "DASHBOARD", to: "ALERTS", count: 0, declared: true, via: [] },
    ],
    sessions: [
      { id: now - 6 * day, startedAt: now - 6 * day, endedAt: now - 6 * day + 9 * 60_000, device: "R5CT1234567", newScreens: 3, newTaps: 5 },
      { id: now - 2 * day, startedAt: now - 2 * day, endedAt: now - 2 * day + 65 * 60_000, device: "R5CT1234567", newScreens: 0, newTaps: 3 },
    ],
  };
}

const MOCK_STEPS: Record<string, Record<string, string[]>> = {
  "com.example.shop": {
    HOME: ["launch com.example.shop"],
    CATALOG: ["launch com.example.shop", "tap btn_category_0"],
    PRODUCT: ["launch com.example.shop", "tap btn_category_0", "tap btn_product_0"],
    CART: ["launch com.example.shop", "tap btn_cart"],
    CHECKOUT: ["launch com.example.shop", "tap btn_cart", "wait CHECKOUT"],
  },
  "com.example.fleet": {
    DASHBOARD: ["launch com.example.fleet"],
    TRIPS: ["launch com.example.fleet", "tap tab_trips"],
    MAP: ["launch com.example.fleet", "tap tab_map"],
  },
};

const MOCK_LIVE_APP = "com.example.shop";

const MOCK_ARRIVALS: Record<string, Record<string, { from: string; tap: string | null }>> = {
  "com.example.shop": {
    CATALOG: { from: "HOME", tap: "btn_category_0" },
    PRODUCT: { from: "CATALOG", tap: "btn_product_0" },
    CART: { from: "HOME", tap: "btn_cart" },
    CHECKOUT: { from: "CART", tap: null },
  },
  "com.example.fleet": {
    TRIPS: { from: "DASHBOARD", tap: "tab_trips" },
    MAP: { from: "DASHBOARD", tap: "tab_map" },
  },
};

export function createScreenMapMock(now: () => number = Date.now) {
  let recording = false;
  const removed = new Set<string>();
  const builders: Record<string, (at: number) => ScreenMap> = {
    "com.example.shop": shopMap,
    "com.example.fleet": fleetMap,
  };
  const maps = (at: number) =>
    Object.entries(builders)
      .filter(([app]) => !removed.has(app))
      .map(([, build]) => build(at));

  return {
    async invoke(cmd: string, args: Record<string, unknown> = {}): Promise<unknown> {
      const at = now();
      switch (cmd) {
        case "screenmap_recording":
          return recording;
        case "screenmap_set_recording":
          recording = args.enabled === true;
          return null;
        case "screenmap_apps": {
          const all = maps(at);
          const apps: AppSummary[] = all.map((map) => ({
            app: map.app,
            screens: map.screens.filter((s) => s.visits > 0).length,
            transitions: map.transitions.filter((t) => t.count > 0).length,
            elements: map.screens.reduce((sum, s) => sum + s.elements.filter((e) => e.taps > 0).length, 0),
            sessions: map.sessions.length,
            lastSeen: Math.max(0, ...map.screens.map((s) => s.lastSeen)),
            live: recording && map.app === MOCK_LIVE_APP,
            shots: map.screens.filter((s) => s.visits > 0).slice(0, 5).map((s) => s.name),
          }));
          const sessions: SessionRow[] = all
            .flatMap((map) => map.sessions.map((s) => ({ app: map.app, ...s })))
            .sort((a, b) => b.startedAt - a.startedAt)
            .slice(0, 20);
          return { apps, sessions };
        }
        case "screenmap_current": {
          const all = maps(at);
          const wanted = typeof args.app === "string" ? args.app : MOCK_LIVE_APP;
          const map = all.find((m) => m.app === wanted) ?? { ...(builders[MOCK_LIVE_APP](at)), screens: [], transitions: [], sessions: [], app: wanted };
          const live = recording && map.app === MOCK_LIVE_APP && !removed.has(MOCK_LIVE_APP);
          return {
            map,
            projectError: null,
            steps: MOCK_STEPS[map.app] ?? {},
            arrivals: MOCK_ARRIVALS[map.app] ?? {},
            live,
            sessionStartedAt: live ? at - 8 * 60_000 : null,
            tapError: null,
            signalWarning: null,
          };
        }
        case "screenmap_reset":
          removed.add(String(args.app ?? ""));
          return null;
        case "screenmap_requests":
          return recording && args.app === MOCK_LIVE_APP && !removed.has(MOCK_LIVE_APP) ? [1, 2, 3] : [];
        case "screenmap_save":
          return `/mock/${String(args.app ?? "app")}.screenmap.json`;
        default:
          return null;
      }
    },
  };
}

const MOCK_SHARE_ROUTES = [
  { id: "carrito", pathPrefix: "/v1/micro-carrito", health: "up" as const },
  { id: "storage", pathPrefix: "/v1/storage", health: "down" as const },
];

const MOCK_APPROVAL_MS = 3000;

function mockSharePreview(reach: ShareReach): SharePreview {
  const expiresAtMs = Date.now() + 462 * 60_000;
  return {
    name: "qa-bug-4412",
    description: "Cart total wrong with stacked promotions",
    host: "Javiers-MacBook",
    address: reach === "internet" ? "x.trycloudflare.com \u00b7 \u2026cdef" : "192.168.0.217:11900 \u00b7 \u2026cdef",
    reach,
    expiresAtMs,
    remainingMs: 462 * 60_000,
    gateways: [
      { country: "mx", routes: MOCK_SHARE_ROUTES },
      { country: "br", routes: MOCK_SHARE_ROUTES.slice(0, 1) },
    ],
  };
}

function createShareMock(search: string) {
  const params = new URLSearchParams(search);
  const start = params.get("share");
  const reach: ShareReach = params.get("reach") === "internet" ? "internet" : "lan";
  const base = (): ShareStatus => {
    const preview = mockSharePreview(reach);
    return {
      joined: true,
      configError: null,
      state: "joined",
      endReason: null,
      denyReason: null,
      reason: null,
      enabled: true,
      country: "mx",
      countries: ["mx", "br"],
      name: preview.name,
      description: preview.description,
      host: preview.host,
      address: preview.address,
      reach,
      expiresAtMs: preview.expiresAtMs,
      remainingMs: preview.remainingMs,
      routes: MOCK_SHARE_ROUTES,
      join: null,
    };
  };
  const attempt = (state: JoinStatus["state"], denyReason: JoinStatus["denyReason"] = null): JoinStatus => ({
    state,
    name: "qa-bug-4412",
    host: "Javiers-MacBook",
    reach,
    code: "482713",
    denyReason,
  });
  let status: ShareStatus | null = null;
  let join: JoinStatus | null = null;
  if (start === "waiting") join = attempt("awaitingApproval");
  if (start === "denied") join = attempt("denied", "denied");
  if (start === "removed") {
    status = { ...base(), state: "denied", denyReason: "removed" };
  }
  if (start === "joined") status = base();
  if (start === "unreachable") {
    status = { ...base(), state: "notReachable", reason: "timed out", routes: MOCK_SHARE_ROUTES.map((r) => ({ ...r, health: null })) };
  }
  if (start === "ended") {
    status = { ...base(), state: "ended", endReason: "expired", expiresAtMs: null, remainingMs: null, routes: [] };
  }
  const none = (): ShareStatus => ({
    ...base(),
    joined: false,
    state: null,
    routes: [],
    countries: [],
    country: null,
    reach: null,
    join,
  });
  return async function invoke(cmd: string, args: Record<string, unknown> = {}): Promise<unknown> {
    switch (cmd) {
      case "preview_share":
        return mockSharePreview(reach);
      case "join_share":
        if (params.get("approval") === "host") {
          join = attempt("awaitingApproval");
          const country = String(args.country ?? "mx");
          setTimeout(() => {
            if (join?.state !== "awaitingApproval") return;
            join = null;
            status = { ...base(), country };
          }, MOCK_APPROVAL_MS);
          return none();
        }
        status = { ...base(), country: String(args.country ?? "mx") };
        return status;
      case "cancel_join":
        join = null;
        return null;
      case "leave_share":
        status = null;
        join = null;
        return null;
      case "set_share_enabled":
        if (status) status = { ...status, enabled: Boolean(args.enabled) };
        return null;
      case "set_share_country":
        if (status) status = { ...status, country: String(args.country) };
        return null;
      default:
        return status ? { ...status, join } : none();
    }
  };
}

export function createRoutesMock(search: string, delayMs = 700) {
  const screenMap = createScreenMapMock();
  const share = createShareMock(search);
  const params = new URLSearchParams(search);
  let files = params.get("routes") === "empty" ? [] : MOCK_ROUTE_FILES;
  const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
  const paths = () => files.map((file) => file.path);
  const fail = (kind: string, message: string) => Promise.reject({ kind, message });

  async function discover(address: string, environment?: unknown) {
    const local = /^http:\/\/(localhost|127\.0\.0\.1):(\d+)\/?$/.exec(address);
    if (!local) return fail("invalidAddress", `\`${address}\` is not a local address`);
    const port = local[2];
    await wait(port === "8092" ? delayMs * 90 : delayMs);
    if (port === "8091") {
      return fail("invalidResponse", "unsupported discovery version 2 (supported: 1)");
    }
    if (port !== "8090" && port !== "8092") return fail("unreachable", "connection refused");
    return {
      name: "local stack",
      address: address.replace(/\/$/, ""),
      files: MOCK_DISCOVERED.filter((file) => environment == null || file.id === environment).map((file) => {
        const error = file.path.includes("broken") ? MOCK_BROKEN : null;
        const routes = error ? [] : mockFile(file.path).routes;
        const up = routes.filter((r) => mockHealth(r.target) === "up").length;
        return { ...file, routes: routes.length, up, error };
      }),
    };
  }

  async function connect(path: string, replaces: string[]) {
    await wait(delayMs);
    if (path.includes("broken")) return fail("invalidFile", MOCK_BROKEN);
    if (params.get("config") === "broken") {
      return fail("config", "parse error: TOML parse error at line 3, column 8");
    }
    const before = paths();
    const next = before.filter((file) => file === path || !replaces.includes(file));
    if (!next.includes(path)) next.push(path);
    files = next.map(mockFile);
    const reset = [...before.filter((f) => !next.includes(f)), ...next.filter((f) => !before.includes(f))];
    return { files: next, name: mockFile(path).name, reset };
  }

  return {
    pickFile: () => (params.get("file") === "broken" ? "/mock/broken.json" : "/mock/chosen.json"),
    async invoke(cmd: string, args: Record<string, unknown> = {}): Promise<unknown> {
      if (SCREENMAP_MOCK_COMMANDS.includes(cmd)) return screenMap.invoke(cmd, args);
      if (cmd.includes("share") || cmd === "cancel_join") return share(cmd, args);
      switch (cmd) {
        case "discover_routes":
          return discover(String(args.address), args.environment);
        case "connect_route_file":
          return connect(String(args.path), args.replaces as string[]);
        case "remove_route_file": {
          const path = String(args.path);
          const reset = paths().filter((file) => file === path);
          files = files.filter((file) => file.path !== path);
          return { files: paths(), name: "", reset };
        }
        case "routes_health":
          return Object.fromEntries(
            files.flatMap((f) => f.routes.map((r) => [r.key, mockHealth(r.target)])),
          );
        default:
          return files;
      }
    },
  };
}

function mockRouted(path: string): RoutedTo | null {
  const enabled = loadEnabledRoutes();
  const pathname = path.split("?")[0];
  const route = MOCK_ROUTE_FILES[0].routes.find(
    (r) => enabled.includes(r.key) && r.path_prefix === pathname,
  );
  return route ? { route_id: route.id, target: route.target } : null;
}

let seq = 1;
let wsSeq = 1;

function pick<T>(arr: T[]): T {
  return arr[Math.floor(Math.random() * arr.length)];
}

function jsonBody(obj: unknown) {
  return JSON.stringify(obj);
}

export function generateBatch(): TrafficEvent[] {
  const events: TrafficEvent[] = [];
  const n = 1 + Math.floor(Math.random() * 3);
  for (let i = 0; i < n; i++) {
    const id = seq++;
    const device = pick(DEVICES);
    const method = pick(METHODS);
    const host = pick(HOSTS);
    const path = pick(PATHS);
    const now = Date.now();
    const hasBody = method !== "GET" && method !== "DELETE";
    const request: HttpRequest = {
      method,
      url: `https://${host}${path}`,
      host,
      path: path.split("?")[0],
      headers: [
        { name: "host", value: host },
        { name: "authorization", value: "Bearer mock-token" },
        { name: "content-type", value: "application/json" },
      ],
      body: hasBody
        ? {
            mime: "application/json",
            size: 42,
            truncated: false,
            is_binary: false,
            text: jsonBody({ name: "demo", qty: Math.floor(Math.random() * 10) }),
          }
        : null,
      started_at: now,
      routed: mockRouted(path),
    };
    const mocked = browserReply(request, device);
    if (mocked) request.routed = { route_id: `mock:${mocked.id}`, target: "mock" };
    events.push({ type: "ExchangeStarted", id, request, device });
    const failed = mocked ? mocked.reply.lost : Math.random() < 0.05;
    if (failed) {
      events.push({ type: "ExchangeFailed", id, error: mocked ? `connection lost by mock ${mocked.id}` : "connection reset by peer" });
      continue;
    }
    const status = mocked?.reply.status ?? pick(STATUSES);
    const ttfb = 20 + Math.floor(Math.random() * 300);
    const download = Math.floor(Math.random() * 80);
    events.push({
      type: "ExchangeCompleted",
      id,
      response: {
        status,
        headers: [
          { name: "content-type", value: "application/json" },
          { name: "server", value: "mock" },
        ],
        body: {
          mime: "application/json",
          size: 120,
          truncated: false,
          is_binary: false,
          text: mocked?.reply.json ?? jsonBody({ ok: status < 400, data: [{ id: Math.floor(Math.random() * 1000) }], status }),
        },
        ended_at: now + ttfb + download,
      },
      timing: { ttfb_ms: ttfb, download_ms: download, total_ms: ttfb + download },
      protocol: "HTTP/1.1",
    });
  }
  if (Math.random() < 0.3) {
    const connId = 900 + (seq % 5);
    const isNew = wsSeq === 1;
    if (isNew) {
      events.push({
        type: "Ws",
        kind: "Opened",
        id: connId,
        url: "wss://realtime.mock.dev/socket",
        opened_at: Date.now(),
        device: DEVICES[0],
      });
    }
    const frames = 1 + Math.floor(Math.random() * 3);
    for (let i = 0; i < frames; i++) {
      events.push({
        type: "Ws",
        kind: "Frame",
        id: connId,
        seq: wsSeq++,
        direction: Math.random() < 0.5 ? "Sent" : "Received",
        payload: {
          mime: "text/plain",
          size: 60,
          truncated: false,
          is_binary: false,
          text: jsonBody({ event: "tick", value: Math.floor(Math.random() * 100) }),
        },
        at: Date.now(),
      });
    }
  }
  return events;
}

export function startMock(onBatch: (events: TrafficEvent[]) => void): () => void {
  const timer = setInterval(() => onBatch(generateBatch()), 400);
  return () => clearInterval(timer);
}
