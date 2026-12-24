import { describe, expect, it, vi } from "vitest";
import type { DiscoveryResult, RouteFilesUpdate, RouteFileStatus } from "../store/types";

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });

const { createRoutesMock } = await import("./mock");

const failure = (p: Promise<unknown>) => p.then(() => null, (e: { kind: string }) => e.kind);

describe("routes mock", () => {
  it("starts empty on request and connects a discovered environment", async () => {
    const mock = createRoutesMock("?routes=empty", 0);
    expect(await mock.invoke("list_routes")).toEqual([]);
    const found = (await mock.invoke("discover_routes", { address: "http://localhost:8090" })) as DiscoveryResult;
    expect(found.files.map((f) => [f.up > 0, f.error !== null])).toEqual([
      [true, false],
      [false, false],
      [false, true],
    ]);
    const [dev, staging] = found.files;
    const scoped = await mock.invoke("discover_routes", { address: found.address, environment: staging.id }) as DiscoveryResult;
    expect(scoped.files).toEqual([staging]);
    await mock.invoke("connect_route_file", { path: dev.path, replaces: [] });
    const update = (await mock.invoke("connect_route_file", {
      path: staging.path,
      replaces: [dev.path],
    })) as RouteFilesUpdate;
    expect(update.files).toEqual([staging.path]);
    const files = (await mock.invoke("list_routes")) as RouteFileStatus[];
    const health = (await mock.invoke("routes_health")) as Record<string, string>;
    expect(files[0].routes.map((r) => health[r.key])).toEqual(files[0].routes.map(() => "down"));
    await mock.invoke("remove_route_file", { path: staging.path });
    expect(await mock.invoke("list_routes")).toEqual([]);
  });

  it("reaches every failure state", async () => {
    const mock = createRoutesMock("", 0);
    const discover = (address: string) => failure(mock.invoke("discover_routes", { address }));
    expect(await discover("http://localhost:8091")).toBe("invalidResponse");
    expect(await discover("http://localhost:9999")).toBe("unreachable");
    expect(await discover("http://example.com")).toBe("invalidAddress");
    expect(await failure(mock.invoke("connect_route_file", { path: "/mock/broken.json", replaces: [] }))).toBe(
      "invalidFile",
    );
    const locked = createRoutesMock("?config=broken", 0);
    expect(await failure(locked.invoke("connect_route_file", { path: "/mock/a.json", replaces: [] }))).toBe(
      "config",
    );
    expect(createRoutesMock("?file=broken", 0).pickFile()).toBe("/mock/broken.json");
  });
});

describe("screen map mock", () => {
  const NOW = 1_800_000_000_000;

  it("keeps saved maps readable with no recording before activation or after stop", async () => {
    const { createScreenMapMock } = await import("./mock");
    const mock = createScreenMapMock(() => NOW);
    for (const enabled of [false, true, false]) {
      if (enabled || await mock.invoke("screenmap_recording")) await mock.invoke("screenmap_set_recording", { enabled });
      expect(await mock.invoke("screenmap_recording")).toBe(enabled);
      expect(await mock.invoke("screenmap_current")).toMatchObject({ live: enabled, map: { app: "com.example.shop" } });
    }
  });

  it("lists two invented apps with sessions, newest first", async () => {
    const { createScreenMapMock } = await import("./mock");
    const mock = createScreenMapMock(() => NOW);
    await mock.invoke("screenmap_set_recording", { enabled: true });
    const { apps, sessions } = (await mock.invoke("screenmap_apps")) as {
      apps: { app: string; live: boolean; shots: string[]; screens: number; sessions: number }[];
      sessions: { app: string; startedAt: number }[];
    };
    expect(apps.map((a) => a.app)).toEqual(["com.example.shop", "com.example.fleet"]);
    expect(apps.filter((a) => a.live)).toHaveLength(1);
    expect(apps.every((a) => a.shots.length > 0 && a.shots.length <= 5)).toBe(true);
    expect(sessions.length).toBe(apps.reduce((n, a) => n + a.sessions, 0));
    expect(sessions.map((s) => s.startedAt)).toEqual([...sessions.map((s) => s.startedAt)].sort((a, b) => b - a));
  });

  it("returns the version 2 map of the requested app", async () => {
    const { createScreenMapMock } = await import("./mock");
    const mock = createScreenMapMock(() => NOW);
    await mock.invoke("screenmap_set_recording", { enabled: true });
    const shop = (await mock.invoke("screenmap_current", { app: "com.example.shop" })) as {
      map: { version: number; app: string; screens: { elements: unknown[] }[]; sessions: unknown[] };
      live: boolean;
      sessionStartedAt: number | null;
      steps: Record<string, string[]>;
      tapError: string | null;
      projectError: string | null;
    };
    expect(shop.map.version).toBe(2);
    expect(shop.map.app).toBe("com.example.shop");
    expect(shop.map.screens.some((s) => s.elements.length > 0)).toBe(true);
    expect(shop.live).toBe(true);
    expect(shop.sessionStartedAt).toBeLessThan(NOW);
    expect(Object.keys(shop.steps).length).toBeGreaterThan(0);
    expect(shop.tapError).toBeNull();
    expect(shop.projectError).toBeNull();
    const fleet = (await mock.invoke("screenmap_current", { app: "com.example.fleet" })) as typeof shop;
    expect(fleet.map.app).toBe("com.example.fleet");
    expect(fleet.live).toBe(false);
    expect(fleet.sessionStartedAt).toBeNull();
  });

  it("lists request ids for the live app only", async () => {
    const { createScreenMapMock } = await import("./mock");
    const mock = createScreenMapMock(() => NOW);
    await mock.invoke("screenmap_set_recording", { enabled: true });
    const ids = (await mock.invoke("screenmap_requests", { app: "com.example.shop", screen: "HOME" })) as number[];
    expect(ids.length).toBeGreaterThan(0);
    expect(ids.every((id) => Number.isInteger(id))).toBe(true);
    expect(await mock.invoke("screenmap_requests", { app: "com.example.fleet", screen: "HOME" })).toEqual([]);
  });

  it("saves, resets and serves no screenshots", async () => {
    const { createScreenMapMock } = await import("./mock");
    const mock = createScreenMapMock(() => NOW);
    await mock.invoke("screenmap_set_recording", { enabled: true });
    expect(await mock.invoke("screenmap_screen", { mapApp: "com.example.shop", name: "HOME" })).toBeNull();
    expect(await mock.invoke("screenmap_save", { path: "/x.json", app: "com.example.shop" })).toContain("com.example.shop");
    await mock.invoke("screenmap_reset", { app: "com.example.shop" });
    const { apps } = (await mock.invoke("screenmap_apps")) as { apps: { app: string }[] };
    expect(apps.map((a) => a.app)).toEqual(["com.example.fleet"]);
  });
});

describe("share mock states", () => {
  const status = async (search: string) => (await createRoutesMock(search, 0).invoke("share_status")) as Record<string, unknown>;

  it("starts waiting for approval with a code", async () => {
    const waiting = await status("?share=waiting");
    expect(waiting.joined).toBe(false);
    expect(waiting.join).toMatchObject({ state: "awaitingApproval", host: "Javiers-MacBook", code: "482713" });
  });

  it("starts with a request the host did not approve", async () => {
    expect((await status("?share=denied")).join).toMatchObject({ state: "denied", denyReason: "denied" });
  });

  it("starts removed by the host while keeping the share row", async () => {
    expect(await status("?share=removed")).toMatchObject({ joined: true, state: "denied", denyReason: "removed", join: null });
  });

  it("cancels a waiting request", async () => {
    const mock = createRoutesMock("?share=waiting", 0);
    await mock.invoke("cancel_join");
    expect(((await mock.invoke("share_status")) as { join: unknown }).join).toBeNull();
  });

  it("reports an internet share when asked", async () => {
    expect(await status("?share=joined&reach=internet")).toMatchObject({ reach: "internet" });
    expect(await status("?share=joined")).toMatchObject({ reach: "lan" });
  });
});
