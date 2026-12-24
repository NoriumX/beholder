import { beforeEach, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import type { HttpExchange } from "../../store/types";
import type { MockEntry } from "./types";

vi.stubGlobal("window", {});
const saved: Record<string, string> = {};
vi.stubGlobal("localStorage", { getItem: (key: string) => saved[key] ?? null, setItem: () => {}, removeItem: () => {} });

const { MocksView } = await import("./MocksView");
const { MockEditor } = await import("./MockEditor");
const { useMockEditor } = await import("./store");
const { CommandBar } = await import("../capture/CommandBar");
const { RequestRow } = await import("../requests/RequestRow");
const { DetailPane } = await import("../requests/DetailPane");
const { mocksQueryKey } = await import("../../queries/mocks");

const orders: MockEntry = {
  id: "orders", method: "GET", path: "/v1/orders", query: { page: "2" }, host: "api.example.test", body_contains: null,
  status: 200, json: '{"orders": []}', lost: false, then: [], devices: [], group: null, enabled: true, hits: 0,
};

const exchange: HttpExchange = {
  id: 1,
  request: { method: "GET", url: "https://api.example.test/v1/orders?page=2", host: "api.example.test", path: "/v1/orders", headers: [], body: null, started_at: 1, routed: null },
  response: { status: 200, headers: [], body: { mime: "application/json", size: 20, truncated: false, text: '{"orders":[{"id":7}]}', is_binary: false }, ended_at: 2 },
  error: null,
  timing: { ttfb_ms: 1, download_ms: 1, total_ms: 2 },
  protocol: "HTTP/1.1",
};

const mocked: HttpExchange = { ...exchange, request: { ...exchange.request, routed: { route_id: "mock:orders", target: "mock" } } };

function render(node: ReactNode, mocks: MockEntry[]) {
  const client = new QueryClient();
  client.setQueryData(mocksQueryKey, mocks);
  return renderToStaticMarkup(<QueryClientProvider client={client}>{node}</QueryClientProvider>);
}

function editor(target: ReturnType<typeof useMockEditor.getState>["target"], mocks: MockEntry[] = []) {
  Object.assign(useMockEditor.getInitialState(), { target });
  return render(<MockEditor />, mocks);
}

beforeEach(() => {
  Object.assign(useMockEditor.getInitialState(), { target: null });
});

describe("the list of mocks", () => {
  it("leads to the requests when there is none", () => {
    const html = render(<MocksView />, []);
    expect(html).toContain("Choose a request");
    expect(html).not.toContain("Turn all off");
  });

  it("says what each one does and whether it is on", () => {
    const html = render(<MocksView />, [
      { ...orders, hits: 1 },
      { ...orders, id: "b", path: "/b", query: {}, status: 500, json: "{}", then: [{ status: 200, json: "{}", lost: false, base: false }], hits: 2 },
      { ...orders, id: "c", path: "/c", query: {}, lost: true, json: "", enabled: false },
    ]);
    for (const text of ["/v1/orders?page=2", "Error 500, then works", "Start GET /b again", "No connection", "Turn all off", "2 of 3 on", "api.example.test"]) {
      expect(html).toContain(text);
    }
    expect(html).not.toContain("Start GET /c again");
  });

  it("keeps edit, duplicate and delete in sight on every row", () => {
    const html = render(<MocksView />, [orders, { ...orders, id: "c", path: "/c", query: {}, enabled: false }]);
    for (const name of ["GET /v1/orders?page=2", "GET /c"]) {
      for (const action of ["Select", "Edit", "Duplicate", "Delete"]) expect(html).toContain(`aria-label="${action} ${name}"`);
    }
  });

  it("says which devices get each one", () => {
    const html = render(<MocksView />, [orders, { ...orders, id: "b", devices: ["Pixel_9"] }, { ...orders, id: "c", devices: ["Pixel_9", "ABC"] }]);
    for (const text of [">All<", ">Pixel 9<", ">2 devices<", "title=\"Pixel 9, ABC\""]) expect(html).toContain(text);
  });

  it("turns a whole group on with one switch", () => {
    const mocks = [{ ...orders, group: "New customer" }, { ...orders, id: "b", path: "/b", group: "New customer", enabled: false }];
    expect(render(<MocksView />, mocks)).not.toContain("Group New customer");
    saved["beholder.mocksBy"] = "group";
    const html = render(<MocksView />, mocks);
    delete saved["beholder.mocksBy"];
    expect(html).toContain('aria-checked="false" aria-label="Group New customer"');
    expect(html).toContain("1 of 2 on");
  });

  it("does not offer to turn off what is already off", () => {
    const html = render(<MocksView />, [{ ...orders, enabled: false }]);
    expect(html).toContain("All off. Your app uses the real server.");
    expect(html).not.toContain("Turn all off");
  });
});

describe("marks outside the list", () => {
  it("keeps the number of active mocks in the bar", () => {
    expect(render(<CommandBar />, [orders])).toContain("1 mock on");
    expect(render(<CommandBar />, [orders, { ...orders, id: "b" }])).toContain("2 mocks on");
    expect(render(<CommandBar />, [{ ...orders, enabled: false }])).not.toMatch(/mocks? on</);
  });

  it("tells a mocked request from a real one", () => {
    const row = (ex: HttpExchange) => render(
      <RequestRow ex={ex} selected={false} flash={false} slowMs={500} hideDomain={false} range={{ start: 0, end: 1, seconds: 1 }} onSelect={() => {}} onContextMenu={() => {}} style={{}} />, [],
    );
    expect(row(mocked)).toContain(">mock<");
    expect(row(mocked)).not.toContain(">local<");
    expect(row(exchange)).not.toContain(">mock<");
    const pane = (ex: HttpExchange, mocks: MockEntry[]) => render(<DetailPane ex={ex} onClose={() => {}} />, mocks);
    expect(pane(mocked, [orders])).toContain("Answered by a mock, not by the real server.");
    expect(pane(mocked, [orders])).not.toContain("Routed to");
    expect(pane({ ...mocked, error: "connection lost by mock orders" }, [orders])).toContain("A mock cut this connection.");
    expect(pane(exchange, [orders])).toContain("Edit mock");
    expect(pane(exchange, [])).not.toContain("Edit mock");
  });
});

describe("the form", () => {
  it("starts from the request", () => {
    const html = editor({ exchange });
    for (const text of ["Mock this request", "&quot;id&quot;: 7", "Only with these parameters", "Everything else keeps using the real server.", "Turn on"]) {
      expect(html).toContain(text);
    }
  });

  it("opens the mock that the request already has", () => {
    const html = editor({ exchange }, [orders]);
    expect(html).toContain("Your app gets this");
    expect(html).toMatch(/>Save</);
    expect(html).toContain(">Delete<");
  });

  it("asks for a path when nothing was captured", () => {
    const html = editor({});
    for (const text of ["New mock", "Path or full URL", "Write the JSON yourself"]) expect(html).toContain(text);
    expect(html).not.toContain("role=\"alert\"");
  });

  it("saves a mock that is off with or without turning it on", () => {
    const html = editor({ mock: { ...orders, enabled: false } }, [{ ...orders, enabled: false }]);
    expect(html).toContain("Save and turn on");
    expect(html).toMatch(/>Save</);
  });

  it("offers to format the JSON, the devices and the groups in use", () => {
    const html = editor({ mock: { ...orders, json: '{"orders":[7]}' } }, [orders, { ...orders, id: "b", devices: ["Pixel_9"], group: "No orders" }]);
    for (const text of ["Format", "All devices", "Pixel 9", "<option value=\"No orders\">"]) expect(html).toContain(text);
  });

  it("starts a copy as a new mock that takes the place of the first", () => {
    const html = editor({ mock: orders, copy: true }, [orders]);
    expect(html).toContain("Turns off your other mock for this request.");
    expect(html).not.toContain(">Delete<");
  });
});
