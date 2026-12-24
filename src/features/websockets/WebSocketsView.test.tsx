import { afterEach, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { WsConnection } from "../../store/traffic";

vi.stubGlobal("window", {});
vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {}, removeItem: () => {} });

const { WebSocketsView } = await import("./WebSocketsView");
const { NO_TOTALS, useTraffic } = await import("../../store/traffic");

function render(...devices: string[]) {
  const connections = devices.map((device, id): [number, WsConnection] => [id, { id, device, url: "wss://live.dev/feed", openedAt: 1, closed: true, frames: [] }]);
  useTraffic.getInitialState().wsConnections = new Map(connections);
  useTraffic.getInitialState().deviceTotals = Object.fromEntries(devices.map((device) => [device, NO_TOTALS]));
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <WebSocketsView />
    </QueryClientProvider>,
  );
}

afterEach(() => {
  Object.assign(useTraffic.getInitialState(), { wsConnections: new Map(), deviceTotals: {}, targetSerial: null, targetAvd: null });
});

it("names the device of each connection only when there are several", () => {
  const two = render("Pixel_9_QA", "Pixel_10");
  expect(two).toContain(">Pixel 9 QA, /feed, closed<");
  expect(two).toContain(">Pixel 10, /feed, closed<");
  expect(render("Pixel_9_QA", "Pixel_9_QA")).toContain(">/feed, closed<");
});

it("lists only the connections of the chosen device", () => {
  Object.assign(useTraffic.getInitialState(), { targetSerial: "emulator-5554", targetAvd: "Pixel_10" });
  const html = render("Pixel_9_QA", "Pixel_10");
  expect(html.match(/title="wss:/g)).toHaveLength(1);
  expect(html).toContain(">/feed, closed<");
});
