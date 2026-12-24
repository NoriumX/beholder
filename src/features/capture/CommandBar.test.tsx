import { beforeEach, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { DeviceSession } from "../../queries/deviceSessions";
import type { View } from "../../store/traffic";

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

const { CommandBar, FloatingError } = await import("./CommandBar");
const { useTraffic } = await import("../../store/traffic");
const { useRoutes } = await import("../routes/store");
const { deviceSessionsKey } = await import("../../queries/deviceSessions");
const { routesQueryKey, routesHealthQueryKey } = await import("../../queries/routes");

type TrafficState = ReturnType<typeof useTraffic.getState>;

function setStore(patch: Partial<TrafficState>) {
  useTraffic.setState(patch);
  Object.assign(useTraffic.getInitialState(), patch);
}

function render(client = new QueryClient()) {
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <CommandBar />
    </QueryClientProvider>,
  );
}

function sessions(...list: (Pick<DeviceSession, "serial" | "device"> & Partial<DeviceSession>)[]) {
  const client = new QueryClient();
  client.setQueryData(deviceSessionsKey, list.map((session) => (
    { port: 8080, package: null, started_at: Date.now(), main: true, capturing: true, testing: false, test: null, mapping: false, ...session }
  )));
  return client;
}

const capturing = (serial: string, device: string) => sessions({ serial, device });
const tab = (html: string, name: string) => html.match(new RegExp(`<button[^>]*role="tab"[^>]*>(?:(?!</button>).)*${name}.*?</button>`))?.[0] ?? "";

const MIXED_VIEWS: View[] = ["requests", "websockets", "metrics"];
const DEVICE_VIEWS: View[] = ["apks", "database", "console", "uitree"];
const OTHER_VIEWS: View[] = ["emulators", "mocks", "routes", "hosts", "lab", "canvas", "screenmap"];

beforeEach(() => {
  setStore({
    activeView: "requests",
    metro: null,
    targetSerial: null,
    targetAvd: null,
    allDevices: false,
    packages: {},
  });
});

describe("CommandBar", () => {
  it("shows the device tabs only in the views that need a device", () => {
    setStore({ targetSerial: "emulator-5554", targetAvd: "Pixel_8" });
    for (const view of [...MIXED_VIEWS, ...DEVICE_VIEWS]) {
      setStore({ activeView: view });
      const html = render(capturing("R5CT91", "R5CT91"));
      expect(tab(html, "Pixel 8"), view).toContain('aria-selected="true"');
      expect(html, view).toContain(">Capture</button>");
      expect(html.includes(">All</button>"), view).toBe(MIXED_VIEWS.includes(view));
    }
    for (const view of OTHER_VIEWS) {
      setStore({ activeView: view });
      const html = render(capturing("R5CT91", "R5CT91"));
      expect(html, view).not.toContain('role="tab"');
      expect(html, view).toContain("1 capturing");
      expect(html, view).toContain("Search or run a command");
    }
  });

  it("offers All only when there is more than one device", () => {
    setStore({ targetSerial: "emulator-5554", targetAvd: "Pixel_8" });
    expect(render()).not.toContain(">All</button>");
  });

  it("counts the captures under All instead of picking one", () => {
    setStore({ targetSerial: "emulator-5554", targetAvd: "Pixel_8", allDevices: true });
    const html = render(sessions({ serial: "emulator-5554", device: "Pixel_8" }, { serial: "R5CT91", device: "R5CT91" }));
    expect(html).toContain("2 capturing");
    expect(html).not.toContain('aria-label="Stop capture"');
    expect(html.match(/aria-selected="true"/g)).toHaveLength(1);
  });

  it("offers a device to open when there is none", () => {
    const html = render();
    expect(html).toContain("Open a device</button>");
    expect(html).not.toContain(">Capture</button>");
  });

  it("disables capture until the chosen emulator has started", () => {
    setStore({ targetAvd: "Pixel_8_API_35" });
    expect(render()).toMatch(/<button[^>]*disabled=""[^>]*title="Waiting for the device to start"/);
    setStore({ targetSerial: "emulator-5554" });
    const html = render();
    expect(html).toContain("Pixel 8 API 35");
    expect(html).toMatch(/<button(?![^>]*disabled="")[^>]*title="Start capture"/);
  });

  it("names the Lab test of a device and does not let the header stop it", () => {
    setStore({ targetSerial: "emulator-5554", targetAvd: "Pixel_8" });
    const test = ".argent/e2e/suites/oe-checkout/guards.yaml";
    const html = render(sessions({ serial: "emulator-5554", device: "Pixel_8", testing: true, test }));
    expect(tab(html, "Pixel 8")).toContain("guards");
    expect(html).toContain(">Testing</span>");
    expect(html).not.toContain('aria-label="Stop capture"');
    expect(html).not.toContain(">Capture</button>");
  });

  it("does not offer to capture a device in the middle of a Lab test", () => {
    setStore({ targetSerial: "emulator-5554", targetAvd: "Pixel_8" });
    const html = render(sessions({ serial: "emulator-5554", device: "Pixel_8", port: null, capturing: false, testing: true }));
    expect(html).toContain(">Testing</span>");
    expect(html).not.toContain(">Capture</button>");
  });

  it("shows the only app captured on a phone", () => {
    setStore({ targetSerial: "R5CT91", targetAvd: null, packages: { R5CT91: "com.demo.shop" } });
    expect(tab(render(), "R5CT91")).toContain("com.demo.shop");
  });

  it("replaces the capture button with a live pill and health summary while capturing", () => {
    setStore({ metro: { detected: true, port: 8081 }, targetSerial: "emulator-5554", targetAvd: "Pixel_8_API_35" });
    const html = render(capturing("emulator-5554", "Pixel_8_API_35"));
    expect(html).toContain("Capturing");
    expect(html).toContain("00:00");
    expect(html).toContain('aria-label="Stop capture"');
    expect(html).not.toContain(">Capture</button>");
    expect(html).toContain("Proxy :8080, Metro :8081, checking health");
    expect(html).toContain('aria-label="Capture health: ');
  });

  it("stops naming Metro once the capture ends", () => {
    setStore({ metro: { detected: true, port: 8081 }, targetSerial: "emulator-5554", targetAvd: "Pixel_8_API_35" });
    expect(render()).not.toContain("Metro");
  });

  it("does not call the chosen device captured when only another one is", () => {
    setStore({ targetSerial: "emulator-5554", targetAvd: "Pixel_8_API_35" });
    const html = render(capturing("emulator-5556", "Pixel_9"));
    expect(tab(html, "Pixel 8 API 35")).not.toContain("Capturing");
    expect(tab(html, "Pixel 9")).toContain("Capturing");
    expect(html).not.toContain('aria-label="Stop capture"');
    expect(html).toContain('title="Start capture"');
  });

  it("does not take a new emulator for the one that was captured on the same port", () => {
    setStore({ targetSerial: "emulator-5554", targetAvd: "Pixel_10" });
    const html = render(capturing("emulator-5554", "Pixel_9"));
    expect(tab(html, "Pixel 10")).not.toContain("Capturing");
    expect(html).toContain('title="Start capture"');
  });

  it("draws the capture error over an opaque background", () => {
    const html = renderToStaticMarkup(<FloatingError message="cannot reach the companion" />);
    expect(html).toContain("bg-[var(--surface-2-solid)]");
    expect(html).toContain("cannot reach the companion");
  });

  it("no longer renders request counters or a sidebar toggle", () => {
    const html = render();
    expect(html).not.toMatch(/\d+ req</);
    expect(html).not.toContain("sidebar");
  });
});

describe("CommandBar local routes chip", () => {
  const route = (id: string) => ({
    key: `/r.json::${id}`,
    id,
    path_prefix: `/v1/${id}`,
    host: null,
    target: "http://127.0.0.1:4000",
    enabled: false,
  });
  const files = [
    { path: "/r.json", name: "local stack", error: null, routes: [route("orders"), route("catalog")] },
  ];

  function renderRoutes(enabled: string[], health: Record<string, "up" | "down">) {
    useRoutes.setState({ enabled });
    Object.assign(useRoutes.getInitialState(), { enabled });
    const client = new QueryClient();
    client.setQueryData(routesQueryKey([]), files);
    client.setQueryData(routesHealthQueryKey(files), health);
    return render(client);
  }

  it("is hidden while every route is disabled", () => {
    expect(renderRoutes([], {})).not.toContain("local routes on");
  });

  it("counts the enabled routes", () => {
    const html = renderRoutes(["/r.json::orders"], { "/r.json::orders": "up" });
    expect(html).toContain('aria-label="1 of 2 local routes on"');
    expect(html).not.toContain("text-danger");
  });

  it("turns danger when an enabled route is unreachable", () => {
    const html = renderRoutes(["/r.json::orders"], { "/r.json::orders": "down" });
    expect(html).toMatch(/<button[^>]*aria-label="1 of 2 local routes on, 1 unreachable"[^>]*text-danger/);
  });
});
