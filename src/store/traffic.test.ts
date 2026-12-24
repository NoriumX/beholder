import { describe, expect, it } from "vitest";
import { MAX_EXCHANGES, MAX_WS_CONNECTIONS, MAX_WS_FRAMES, useTraffic } from "./traffic";
import { hitKey } from "../features/routes/routes";
import type { TrafficEvent } from "./types";

const started = (id: number): TrafficEvent => ({
  type: "ExchangeStarted",
  id,
  request: { method: "GET", url: `https://a.dev/${id}`, host: "a.dev", path: `/${id}`, headers: [], body: null, started_at: 1 },
});

const completed = (id: number, status = 200): TrafficEvent => ({
  type: "ExchangeCompleted",
  id,
  response: { status, headers: [], body: null, ended_at: 2 },
  timing: { ttfb_ms: 5, download_ms: 3, total_ms: 8 },
  protocol: "HTTP/1.1",
});

describe("traffic store ingest", () => {
  it("creates exchange on start and completes it", () => {
    useTraffic.getState().clear();
    useTraffic.getState().ingest([started(1), completed(1)]);
    const st = useTraffic.getState();
    expect(st.order).toEqual([1]);
    expect(st.exchanges.get(1)?.response?.status).toBe(200);
    expect(st.requestCount).toBe(1);
  });

  it("keeps order stable across batches", () => {
    useTraffic.getState().clear();
    useTraffic.getState().ingest([started(2), started(3)]);
    useTraffic.getState().ingest([completed(2), completed(3, 404)]);
    const st = useTraffic.getState();
    expect(st.order).toEqual([2, 3]);
    expect(st.exchanges.get(3)?.response?.status).toBe(404);
  });

  it("marks failed exchanges", () => {
    useTraffic.getState().clear();
    useTraffic.getState().ingest([started(5), { type: "ExchangeFailed", id: 5, error: "boom" }]);
    const st = useTraffic.getState();
    expect(st.exchanges.get(5)?.error).toBe("boom");
  });

  it("remembers which device each request and connection came from", () => {
    useTraffic.getState().clear();
    useTraffic.getState().ingest([
      { ...started(1), device: "Pixel_9_QA" },
      { ...started(2), device: "R5CT91" },
      { ...completed(2, 500), device: "R5CT91" },
      { type: "Ws", kind: "Opened", id: 9, url: "wss://x.dev", opened_at: 1, device: "R5CT91" },
    ]);
    const st = useTraffic.getState();
    expect(st.exchanges.get(1)?.device).toBe("Pixel_9_QA");
    expect(st.exchanges.get(2)).toMatchObject({ device: "R5CT91", response: { status: 500 } });
    expect(st.wsConnections.get(9)?.device).toBe("R5CT91");
  });

  it("keeps the totals of each device apart and starts over after a clear", () => {
    useTraffic.getState().clear();
    useTraffic.getState().ingest([
      { ...started(1), device: "Pixel_9_QA" },
      { ...started(2), device: "R5CT91" },
      { ...completed(2, 500), device: "R5CT91" },
      { ...completed(2, 500), device: "R5CT91" },
      { type: "ExchangeFailed", id: 1, error: "boom" },
      { type: "Ws", kind: "Opened", id: 9, url: "wss://x.dev", opened_at: 1, device: "Pixel_10" },
    ]);
    const { deviceTotals, sessionBytesIn, sessionFailed } = useTraffic.getState();
    expect(deviceTotals.R5CT91).toMatchObject({ requests: 1, failed: 1, bytesIn: sessionBytesIn });
    expect(deviceTotals.Pixel_9_QA).toMatchObject({ requests: 1, failed: 1, bytesIn: 0 });
    expect(deviceTotals.Pixel_10).toMatchObject({ requests: 0 });
    expect(sessionFailed).toBe(2);
    useTraffic.getState().clear();
    expect(useTraffic.getState().deviceTotals).toEqual({});
  });

  it("opens a request of another device under All and one of the chosen device under its own", () => {
    useTraffic.getState().clear();
    useTraffic.setState({ allDevices: false });
    useTraffic.getState().setTarget("emulator-5554", "Pixel_9_QA", "emulator");
    useTraffic.getState().ingest([{ ...started(1), device: "Pixel_9_QA" }, { ...started(2), device: "R5CT91" }]);
    useTraffic.getState().requestSelect(1);
    expect(useTraffic.getState().allDevices).toBe(false);
    useTraffic.getState().requestSelect(2);
    expect(useTraffic.getState().allDevices).toBe(true);
    useTraffic.setState({ allDevices: false });
  });

  it("tracks ws connections and frames", () => {
    useTraffic.getState().clear();
    useTraffic.getState().ingest([
      { type: "Ws", kind: "Opened", id: 9, url: "wss://x.dev", opened_at: 1 } as never,
      { type: "Ws", kind: "Frame", id: 9, seq: 1, direction: "Sent", payload: { text: "hi", is_binary: false, size: 2, truncated: false, mime: "text/plain" }, at: 2 } as never,
    ]);
    const st = useTraffic.getState();
    const conn = st.wsConnections.get(9);
    expect(conn?.url).toBe("wss://x.dev");
    expect(conn?.frames.length).toBe(1);
    expect(conn?.frames[0].direction).toBe("Sent");
  });
});

describe("traffic store bounds", () => {
  it("trims the exchange ring to MAX_EXCHANGES evicting oldest", () => {
    useTraffic.getState().clear();
    const events: TrafficEvent[] = [];
    for (let id = 1; id <= MAX_EXCHANGES + 10; id++) events.push(started(id));
    useTraffic.getState().ingest(events);
    const st = useTraffic.getState();
    expect(st.order.length).toBe(MAX_EXCHANGES);
    expect(st.exchanges.get(1)).toBeUndefined();
    expect(st.exchanges.get(2010)).toBeDefined();
    expect(st.order[0]).toBe(11);
    expect(st.requestCount).toBe(2010);
  });

  it("retains the latest window and full count after a burst of 100000 requests", () => {
    useTraffic.getState().clear();
    useTraffic.getState().ingest(Array.from({ length: 100_000 }, (_, i) => started(i + 1)));
    const state = useTraffic.getState();
    expect(state.requestCount).toBe(100_000);
    expect(state.order[0]).toBe(100_001 - MAX_EXCHANGES);
    expect(state.exchanges.size).toBe(MAX_EXCHANGES);
    expect(state.seen.size).toBe(MAX_EXCHANGES);
    useTraffic.getState().clear();
  });

  it("dedupes duplicate starts keeping one order entry", () => {
    useTraffic.getState().clear();
    useTraffic.getState().ingest([started(1), started(1)]);
    const st = useTraffic.getState();
    expect(st.order).toEqual([1]);
    expect(st.exchanges.size).toBe(1);
    expect(st.requestCount).toBe(2);
  });

  it("caps ws connections dropping closed ones first", () => {
    useTraffic.getState().clear();
    const events: TrafficEvent[] = [];
    events.push({ type: "Ws", kind: "Opened", id: 1, url: "wss://keep.dev", opened_at: 1 } as never);
    for (let id = 2; id <= MAX_WS_CONNECTIONS + 50; id += 1) {
      events.push({ type: "Ws", kind: "Opened", id, url: `wss://x.dev/${id}`, opened_at: id } as never);
      events.push({ type: "Ws", kind: "Closed", id, code: null, reason: null } as never);
    }
    useTraffic.getState().ingest(events);
    const conns = useTraffic.getState().wsConnections;
    expect(conns.size).toBe(MAX_WS_CONNECTIONS);
    expect(conns.has(1)).toBe(true);
    expect(conns.has(MAX_WS_CONNECTIONS + 50)).toBe(true);
    expect(conns.has(2)).toBe(false);
  });

  it("caps ws frames keeping the newest", () => {
    useTraffic.getState().clear();
    const events: TrafficEvent[] = [
      { type: "Ws", kind: "Opened", id: 9, url: "wss://x.dev", opened_at: 1 } as never,
    ];
    for (let seq = 1; seq <= MAX_WS_FRAMES + 10; seq++) {
      events.push({
        type: "Ws",
        kind: "Frame",
        id: 9,
        seq,
        direction: "Sent",
        payload: { text: "hi", is_binary: false, size: 2, truncated: false, mime: "text/plain" },
        at: seq,
      } as never);
    }
    useTraffic.getState().ingest(events);
    const conn = useTraffic.getState().wsConnections.get(9);
    expect(conn?.frames.length).toBe(MAX_WS_FRAMES);
    expect(conn?.frames[0].seq).toBe(11);
    expect(conn?.frames[conn.frames.length - 1].seq).toBe(510);
  });

  it("returns the same state object for a no-op batch", () => {
    useTraffic.getState().clear();
    useTraffic.getState().ingest([started(1)]);
    const before = useTraffic.getState();
    useTraffic.getState().ingest([completed(999)]);
    expect(useTraffic.getState()).toBe(before);
  });
});

describe("traffic store metro status", () => {
  const metroStatus = {
    detected: true,
    port: 8081,
  };

  it("stores metro status via setMetro", () => {
    useTraffic.getState().setMetro(metroStatus);
    expect(useTraffic.getState().metro).toEqual(metroStatus);
    useTraffic.getState().setMetro(null);
    expect(useTraffic.getState().metro).toBeNull();
  });
});

const completedWithBody = (id: number, size = 10, wire: number | null = 4, status = 200): TrafficEvent => ({
  type: "ExchangeCompleted",
  id,
  response: {
    status,
    headers: [],
    body: { mime: null, size, wire_size: wire, truncated: false, text: "", is_binary: false },
    ended_at: 2,
  },
  timing: { ttfb_ms: 5, download_ms: 3, total_ms: 8 },
  protocol: "HTTP/1.1",
});

const startedWithBody = (id: number, size: number): TrafficEvent => ({
  type: "ExchangeStarted",
  id,
  request: {
    method: "POST",
    url: `https://a.dev/${id}`,
    host: "a.dev",
    path: `/${id}`,
    headers: [],
    body: { mime: null, size, truncated: false, text: "", is_binary: false },
    started_at: 1,
  },
});

describe("traffic store session totals", () => {
  it("accumulates wire bytes and failures beyond eviction", () => {
    useTraffic.getState().clear();
    const events: TrafficEvent[] = [];
    const total = MAX_EXCHANGES + 5;
    for (let id = 1; id <= total; id++) {
      events.push(started(id));
      events.push(completedWithBody(id, 10, 4, id % 2 === 0 ? 500 : 200));
    }
    useTraffic.getState().ingest(events);
    const st = useTraffic.getState();
    expect(st.exchanges.size).toBe(MAX_EXCHANGES);
    expect(st.requestCount).toBe(total);
    expect(st.sessionBytesIn).toBe(total * 4);
    expect(st.sessionFailed).toBe(Math.floor(total / 2));
  });

  it("counts request body bytes once per unique start", () => {
    useTraffic.getState().clear();
    useTraffic.getState().ingest([startedWithBody(1, 25), startedWithBody(1, 25)]);
    expect(useTraffic.getState().sessionBytesOut).toBe(25);
  });

  it("does not double count repeated completions", () => {
    useTraffic.getState().clear();
    useTraffic.getState().ingest([started(1), completedWithBody(1), completedWithBody(1)]);
    expect(useTraffic.getState().sessionBytesIn).toBe(4);
  });

  it("counts failed events into sessionFailed", () => {
    useTraffic.getState().clear();
    useTraffic.getState().ingest([started(7), { type: "ExchangeFailed", id: 7, error: "x" }]);
    expect(useTraffic.getState().sessionFailed).toBe(1);
  });

  it("resets session totals on clear", () => {
    useTraffic.getState().clear();
    useTraffic.getState().ingest([started(1), completedWithBody(1)]);
    useTraffic.getState().clear();
    const st = useTraffic.getState();
    expect(st.sessionBytesIn).toBe(0);
    expect(st.sessionBytesOut).toBe(0);
    expect(st.sessionFailed).toBe(0);
  });
});

describe("traffic store routed hits", () => {
  const routed = (id: number, routeId: string): TrafficEvent => ({
    type: "ExchangeStarted",
    id,
    request: {
      method: "GET",
      url: "https://a.dev/v1",
      host: "a.dev",
      path: "/v1",
      headers: [],
      body: null,
      started_at: 1,
      routed: { route_id: routeId, target: "http://127.0.0.1:4000" },
    },
  });

  it("counts each routed exchange once per route and resets on clear", () => {
    useTraffic.getState().clear();
    useTraffic.getState().ingest([routed(1, "orders"), routed(2, "orders"), started(3)]);
    useTraffic.getState().ingest([routed(1, "orders"), routed(4, "catalog")]);
    const hits = useTraffic.getState().routedHits;
    expect(hits.get(hitKey("orders", "http://127.0.0.1:4000"))).toBe(2);
    expect(hits.get(hitKey("catalog", "http://127.0.0.1:4000"))).toBe(1);
    expect(hits.size).toBe(2);
    useTraffic.getState().clear();
    expect(useTraffic.getState().routedHits.size).toBe(0);
  });

  it("keeps counting hits that left the request window", () => {
    useTraffic.getState().clear();
    const events = Array.from({ length: MAX_EXCHANGES + 5 }, (_, i) => routed(i + 1, "orders"));
    useTraffic.getState().ingest(events);
    expect(useTraffic.getState().routedHits.get(hitKey("orders", "http://127.0.0.1:4000"))).toBe(
      MAX_EXCHANGES + 5,
    );
    useTraffic.getState().clear();
  });
});
