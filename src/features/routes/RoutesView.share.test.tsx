import { beforeEach, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { RouteFileStatus, ShareStatus } from "../../store/types";

vi.stubGlobal("window", {});
vi.stubGlobal("localStorage", {
  getItem: () => null,
  setItem: () => {},
  removeItem: () => {},
});

const { RoutesView, overriddenLabel } = await import("./RoutesView");
const OVERRIDDEN_LABEL = overriddenLabel("qa-bug-4412");
const { ENDED_MESSAGE } = await import("./ShareGroup");
const { useRoutes } = await import("./store");
const { useConnect } = await import("./connectStore");
const { useTraffic } = await import("../../store/traffic");
const { routesQueryKey, routesHealthQueryKey } = await import("../../queries/routes");
const { shareQueryKey } = await import("../../queries/share");

const files: RouteFileStatus[] = [
  {
    path: "/stack/routes.json",
    name: "local stack",
    error: null,
    routes: [
      {
        key: "/stack/routes.json::carrito",
        id: "carrito",
        path_prefix: "/v1/micro-carrito",
        host: null,
        target: "http://127.0.0.1:4000",
        enabled: true,
      },
      {
        key: "/stack/routes.json::orders",
        id: "orders",
        path_prefix: "/v1/orders",
        host: null,
        target: "http://127.0.0.1:4001",
        enabled: true,
      },
    ],
  },
];

const expiresAtMs = new Date(2026, 11, 9, 18, 30).getTime();

function share(patch: Partial<ShareStatus> = {}): ShareStatus {
  return {
    joined: true,
    configError: null,
    state: "joined",
    endReason: null,
    denyReason: null,
    reason: null,
    enabled: true,
    country: "mx",
    countries: ["mx"],
    name: "qa-bug-4412",
    description: "Cart total wrong",
    host: "Javiers-MacBook",
    address: "192.168.0.217:11900 · …cdef",
    reach: "lan",
    expiresAtMs,
    remainingMs: (7 * 60 + 42) * 60_000 + 30_000,
    routes: [
      { id: "carrito", pathPrefix: "/v1/micro-carrito", health: "up" },
      { id: "storage", pathPrefix: "/v1/storage", health: "down" },
    ],
    join: null,
    ...patch,
  };
}

function patch<S>(store: { setState: (p: Partial<S>) => void; getInitialState: () => S }, p: Partial<S>) {
  store.setState(p);
  Object.assign(store.getInitialState() as object, p);
}

function render(status: ShareStatus | null, data: RouteFileStatus[] = files) {
  const client = new QueryClient();
  client.setQueryData(routesQueryKey([]), data);
  client.setQueryData(routesHealthQueryKey(data), {});
  if (status) client.setQueryData(shareQueryKey(true), status);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <RoutesView />
    </QueryClientProvider>,
  ).replace(/&#x27;/g, "'");
}

const switches = (html: string) => html.match(/role="switch"/g)?.length ?? 0;

beforeEach(() => {
  useTraffic.getState().clear();
  patch(useTraffic, { routedHits: new Map() });
  patch(useRoutes, { enabled: files[0].routes.map((r) => r.key) });
  patch(useConnect, { banner: null });
});

const group = (html: string) => html.match(/<section aria-label="Shared environment".*?<\/section>/s)?.[0] ?? "";

describe("RoutesView with a shared environment", () => {
  it("has no Join shared button, only Connect services and Choose file", () => {
    const html = render(null);
    expect(html).not.toContain("Join shared");
    expect(html).toContain(">Connect services<");
    expect(html.indexOf(">Connect services<")).toBeLessThan(html.indexOf(">Choose file…<"));
    expect(html).not.toContain('aria-label="Shared environment"');
  });

  it("has no Join shared button in the empty state either", () => {
    const html = render(null, []);
    expect(html).toContain("Send app traffic to your local services");
    expect(html).not.toContain("Join shared");
    expect(html).toContain(">Connect services<");
  });

  it("shows one compact group with the name, host, time left, services chip, one switch and Leave", () => {
    const html = render(share());
    expect(html.match(/aria-label="Shared environment"/g)).toHaveLength(1);
    const g = group(html);
    expect(g).toContain("qa-bug-4412");
    expect(g).toContain("Javiers-MacBook");
    expect(g).toContain("7 h 42 min left");
    expect(g).not.toContain("Shared by");
    expect(g).toContain("1 of 2 up");
    expect(g.match(/aria-label="Use the shared environment"/g)).toHaveLength(1);
    expect(g).toContain('aria-label="Leave the shared environment"');
    expect(g).toContain(">Leave<");
    expect(html.indexOf('aria-label="Shared environment"')).toBeLessThan(html.indexOf('aria-label="local stack"'));
  });

  it("summarises healthy services as a count with an ok dot", () => {
    const g = group(render(share({ routes: share().routes.map((r) => ({ ...r, health: "up" as const })) })));
    expect(g).toContain("2 services");
    expect(g).toContain("bg-ok");
    expect(g).not.toContain("bg-warn");
  });

  it("shows a warn dot and N of M up when some services are down", () => {
    const g = group(render(share()));
    expect(g).toContain("1 of 2 up");
    expect(g).toContain("bg-warn");
  });

  it("lists the services only in the chip tooltip, never as rows or switches", () => {
    const withShare = render(share());
    expect(switches(withShare)).toBe(switches(render(null)) + 1);
    const g = group(withShare);
    expect(g).not.toContain("<ul");
    expect(g).not.toContain("<li");
    expect(g).not.toContain("/v1/micro-carrito");
    expect(g).toContain("carrito: running");
    expect(g).toContain("storage: not running");
  });

  it("reflects a switched off share", () => {
    expect(render(share({ enabled: false }))).toContain('aria-checked="false" aria-label="Use the shared environment"');
    expect(render(share())).toContain('aria-checked="true" aria-label="Use the shared environment"');
  });

  it("replaces the target of overridden local routes with the share name", () => {
    const html = render(share());
    expect(html.match(new RegExp(OVERRIDDEN_LABEL, "g"))).toHaveLength(1);
    expect(OVERRIDDEN_LABEL).toBe("Overridden by qa-bug-4412");
    const carrito = html.match(/<li[^>]*>(?:(?!<\/li>).)*>carrito<.*?<\/li>/s)?.[0] ?? "";
    expect(carrito).toContain(OVERRIDDEN_LABEL);
    expect(carrito).not.toContain("127.0.0.1:4000");
    const orders = html.match(/<li[^>]*>(?:(?!<\/li>).)*>orders<.*?<\/li>/s)?.[0] ?? "";
    expect(orders).not.toContain("Overridden by");
    expect(orders).toContain("127.0.0.1:4001");
  });

  it("stops marking overrides when the share is off or ended", () => {
    expect(render(share({ enabled: false }))).not.toContain("Overridden by");
    expect(render(share({ state: "ended", endReason: "expired", routes: [] }))).not.toContain("Overridden by");
    expect(render(null)).not.toContain("Overridden by");
  });

  it("shows a warn row with the retry line when the share is not reachable", () => {
    const html = render(share({ state: "notReachable", reason: "timed out", routes: share().routes.map((r) => ({ ...r, health: null })) }));
    const g = group(html);
    expect(g).toContain("Can't reach Javiers-MacBook. Retrying…");
    expect(g).toContain("border-warn/30");
    expect(g).toContain("bg-warn/14");
    expect(g).not.toContain("min left");
    expect(html).toContain(OVERRIDDEN_LABEL);
  });

  it("says the routes are unknown when the share was never reached since launch", () => {
    const html = render(share({ state: "notReachable", reason: "checking", countries: [], routes: [] }));
    expect(html).toContain("Routes unknown until the first contact");
  });

  it("does not say the routes are unknown when they are known", () => {
    const html = render(share({ state: "notReachable", reason: "timed out" }));
    expect(html).toContain("Can't reach Javiers-MacBook. Retrying…");
    expect(html).not.toContain("Routes unknown until the first contact");
  });

  it("shows an ended share as a muted row with Remove and Paste a new link", () => {
    const html = render(share({ state: "ended", endReason: "expired", expiresAtMs: null, remainingMs: null, routes: [] }));
    const g = group(html);
    expect(g).toContain(ENDED_MESSAGE);
    expect(g).toContain("The share ended");
    expect(g).toContain(">Remove<");
    expect(g).toContain(">Paste a new link<");
    expect(g).not.toContain("Use the shared environment");
    expect(g).not.toContain("min left");
    expect(g).not.toContain(">Leave<");
    expect(g).not.toContain("services");
  });

  it("shows a removed device as a muted row that keeps blocking, with Remove and Paste a new link", () => {
    const html = render(share({ state: "denied", denyReason: "removed", routes: share().routes.map((r) => ({ ...r, health: null })) }));
    const g = group(html);
    expect(g).toContain("Javiers-MacBook removed you");
    expect(g).toContain(">Remove<");
    expect(g).toContain(">Paste a new link<");
    expect(g).toContain('aria-label="Remove the shared environment"');
    expect(g).not.toContain("Use the shared environment");
    expect(g).not.toContain("min left");
    expect(g).not.toContain(">Leave<");
    expect(g).not.toContain("border-warn/30");
    expect(html).toContain(OVERRIDDEN_LABEL);
  });

  it("says over the internet only when the share is reached through a tunnel", () => {
    expect(group(render(share({ reach: "internet" })))).toContain("over the internet");
    expect(group(render(share({ reach: "lan" })))).not.toContain("over the internet");
    expect(group(render(share({ reach: null })))).not.toContain("over the internet");
    expect(group(render(share({ reach: "internet" })))).toContain("7 h 42 min left");
  });

  it("shows the group even when no local route file is connected", () => {
    const html = render(share(), []);
    expect(html).toContain('aria-label="Shared environment"');
    expect(html).not.toContain("Send app traffic to your local services");
  });

  it("surfaces a config problem without echoing a link", () => {
    const html = render(share({ joined: false, state: null, configError: "[share] link in config.toml: This is not a share link from Cockpit", routes: [] }));
    expect(html).toContain("This is not a share link from Cockpit");
    expect(html).not.toContain("Use the shared environment");
    expect(html).toContain('aria-label="Remove the shared environment"');
    expect(html).not.toContain('aria-label="Leave the shared environment"');
    expect(html).not.toMatch(/[0-9a-f]{64}/);
    expect(html).not.toContain("192.168");
  });

  it("never prints more than the masked address", () => {
    const html = render(share({ host: "" }));
    expect(html).toContain("192.168.0.217:11900");
    expect(html).not.toMatch(/[0-9a-f]{64}/);
  });
});
