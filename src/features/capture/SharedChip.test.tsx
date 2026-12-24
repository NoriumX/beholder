import { beforeEach, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ShareStatus } from "../../store/types";

vi.stubGlobal("window", {});
vi.stubGlobal(
  "localStorage",
  (() => {
    const store = new Map<string, string>();
    return {
      getItem: (k: string) => store.get(k) ?? null,
      setItem: (k: string, v: string) => void store.set(k, v),
      removeItem: (k: string) => void store.delete(k),
    };
  })(),
);

const { CommandBar, sharedChipLabel } = await import("./CommandBar");
const { useTraffic } = await import("../../store/traffic");
const { shareQueryKey } = await import("../../queries/share");
const { deviceSessionsKey } = await import("../../queries/deviceSessions");

function status(patch: Partial<ShareStatus> = {}): ShareStatus {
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
    description: "",
    host: "Javiers-MacBook",
    address: "192.168.0.217:11900 · …cdef",
    reach: "lan",
    expiresAtMs: 1,
    remainingMs: 1,
    routes: [],
    join: null,
    ...patch,
  };
}

function render(data: ShareStatus | null) {
  const client = new QueryClient();
  if (data) client.setQueryData(shareQueryKey(false), data);
  client.setQueryData(deviceSessionsKey, [
    { serial: "emulator-5554", device: "Pixel", port: 8080, package: null, started_at: Date.now(), main: true, capturing: true, testing: false, test: null, mapping: false },
  ]);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <CommandBar />
    </QueryClientProvider>,
  ).replace(/&#x27;/g, "'");
}

beforeEach(() => {
  const patch = { activeView: "requests" as const, metro: null, targetSerial: "emulator-5554", targetAvd: "Pixel" };
  useTraffic.setState(patch);
  Object.assign(useTraffic.getInitialState(), patch);
});

describe("shared environment indicator in the command bar", () => {
  it("shows which shared environment the traffic goes to while capturing", () => {
    const html = render(status());
    expect(html).toContain("Capturing");
    expect(html).toContain("Shared · qa-bug-4412");
    expect(html).toContain("go to Javiers-MacBook");
    expect(html).toMatch(/<button[^>]*aria-label="Shared · qa-bug-4412"[^>]*text-accent/);
  });

  it("turns into a warning when the share cannot be reached", () => {
    const html = render(status({ state: "notReachable" }));
    expect(html).toContain("Shared · can't reach Javiers-MacBook");
    expect(html).toMatch(/<button[^>]*aria-label="Shared · can't reach Javiers-MacBook"[^>]*text-warn/);
  });

  it("is absent when nothing is joined, switched off or ended", () => {
    for (const data of [
      null,
      status({ joined: false, state: null }),
      status({ enabled: false }),
      status({ state: "ended", endReason: "expired" }),
    ]) {
      expect(render(data)).not.toContain("Shared ·");
    }
  });

  it("falls back to the address when the share has no name or host", () => {
    expect(sharedChipLabel({ state: "joined", name: "", host: "", address: "10.0.0.2:11900 · …cdef" })).toBe(
      "Shared · 10.0.0.2:11900",
    );
  });

  it("labels a denied share as not connected and mutes it", () => {
    expect(sharedChipLabel({ state: "denied", name: "x", host: "h", address: "10.0.0.2:11900 · …cdef" })).toBe("Shared · not connected");
    const html = render(status({ state: "denied", denyReason: "removed" }));
    expect(html).toContain("Shared · not connected");
    expect(html).toMatch(/<button[^>]*aria-label="Shared · not connected"[^>]*text-muted/);
  });
});
