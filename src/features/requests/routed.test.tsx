import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { HttpExchange, RoutedTo } from "../../store/types";

vi.stubGlobal("window", {});
vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {}, removeItem: () => {} });

const { RequestRow, RequestListHeader } = await import("./RequestRow");
const { DetailPane } = await import("./DetailPane");
const { copyItems } = await import("./CopyActions");

function exchange(routed?: RoutedTo): HttpExchange {
  return {
    id: 1,
    request: {
      method: "GET",
      url: "https://api.example.com/v1/orders/items",
      host: "api.example.com",
      path: "/v1/orders/items",
      headers: [],
      body: null,
      started_at: 1,
      routed,
    },
    response: null,
    error: null,
    timing: { ttfb_ms: null, download_ms: null, total_ms: null },
    protocol: "HTTP/1.1",
  };
}

const routed = { route_id: "orders", target: "http://127.0.0.1:4000" };

function row(ex: HttpExchange, hideDomain = false, device?: string) {
  return renderToStaticMarkup(
    <RequestRow
      ex={ex}
      selected={false}
      flash={false}
      slowMs={500}
      hideDomain={hideDomain}
      device={device}
      range={{ start: 0, end: 1, seconds: 1 }}
      onSelect={() => {}}
      onContextMenu={() => {}}
      style={{}}
    />,
  );
}

function detail(ex: HttpExchange) {
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <DetailPane ex={ex} onClose={() => {}} />
    </QueryClientProvider>,
  );
}

describe("device column", () => {
  it("appears in the row and the header only with several devices", () => {
    expect(row(exchange(), false, "Pixel 9 QA")).toContain(">Pixel 9 QA<");
    expect(renderToStaticMarkup(<RequestListHeader showDevice />)).toContain(">Device<");
    expect(renderToStaticMarkup(<RequestListHeader />)).not.toContain(">Device<");
  });
});

describe("request inspection", () => {
  it("shows the original URL and decoded query fields in order, including empty values", () => {
    const ex = exchange();
    ex.request.url = "https://api.example.com:8443/v1/orders/items?tag=red+fox&tag=a%2Bb%26c&empty=";
    const html = detail(ex);
    expect(html).toContain(ex.request.url.replace(/&/g, "&amp;"));
    expect(html).toContain("Query parameters");
    expect(html).toMatch(/>tag<.*>red fox<.*>tag<.*>a\+b&amp;c<.*>empty<.*>&quot;&quot;</);
    expect(html).toContain('aria-label="Copy URL"');
    expect(row(ex, true)).toContain(">?tag=red+fox&amp;tag=a%2Bb%26c&amp;empty=<");
  });

  it("opens a POST with both the query and the request body visible", () => {
    const ex = exchange();
    ex.request.method = "POST";
    ex.request.url += "?view=full";
    ex.request.body = { mime: "application/json", text: '{"qty":3}', size: 9, is_binary: false, truncated: false };
    const html = detail(ex);
    expect(html).toContain(">full<");
    expect(html).toContain(">qty<");
    expect(html).toContain('aria-label="Copy request body"');
    expect(html).toContain(">Raw<");
  });

  it("omits query fields when the captured URL has none", () => {
    expect(detail(exchange())).not.toContain("Query parameters");
  });

  it("does not offer to copy a binary placeholder as the request body", () => {
    const ex = exchange();
    ex.request.body = { mime: null, text: "8 bytes (binary)", size: 8, is_binary: true, truncated: false };
    expect(copyItems(ex).find((item) => item.key === "request")?.disabled).toBe(true);
    expect(detail(ex)).not.toContain('aria-label="Copy request body"');
  });
});

describe("routed request marks", () => {
  it("tags a routed row with the target before the path", () => {
    for (const hideDomain of [false, true]) {
      const html = row(exchange(routed), hideDomain);
      expect(html).toMatch(/<span[^>]*title="http:\/\/127\.0\.0\.1:4000"[^>]*>local<\/span>/);
      expect(html.indexOf(">local<")).toBeLessThan(html.indexOf("/v1/orders/items"));
    }
  });

  it("leaves a plain row untagged", () => {
    expect(row(exchange())).not.toContain(">local<");
  });

  it("shows the route id and target in the detail pane", () => {
    const html = detail(exchange(routed));
    expect(html).toContain("Routed to");
    expect(html).toContain(">orders<");
    expect(html).toContain(">http://127.0.0.1:4000<");
  });

  it("omits the routed line for a plain request", () => {
    expect(detail(exchange())).not.toContain("Routed to");
  });
});
