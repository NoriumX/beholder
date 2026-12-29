import { create } from "zustand";
import type { HttpExchange, TrafficEvent, WsEvent } from "./types";
import type { UiConfig } from "../lib/theme/config-types";
import { hitKey } from "../features/routes/routes";
import type { ScreenFilter } from "../features/requests/filters";

export const MAX_EXCHANGES = 2000;
export const MAX_WS_FRAMES = 500;
export const MAX_WS_CONNECTIONS = 200;

export type TargetKind = "emulator" | "device";

export type View =
  | "requests"
  | "websockets"
  | "metrics"
  | "mocks"
  | "routes"
  | "hosts"
  | "emulators"
  | "apks"
  | "console"
  | "database"
  | "screenmap"
  | "lab"
  | "uitree";

export interface MetroStatus {
  detected: boolean;
  port: number;
}

export interface OnboardingTarget {
  avdName: string;
  createdNew: boolean;
  booted?: boolean;
}

export interface WsFrame {
  seq: number;
  direction: "Sent" | "Received";
  payload: { text: string; is_binary: boolean; size: number; truncated: boolean; mime: string | null };
  at: number;
}

export interface WsConnection {
  id: number;
  url: string;
  device?: string;
  openedAt: number;
  closed: boolean;
  frames: WsFrame[];
}

interface TrafficState {
  exchanges: Map<number, HttpExchange>;
  order: number[];
  wsConnections: Map<number, WsConnection>;
  seen: Set<number>;
  activeView: View;
  metro: MetroStatus | null;
  routedHits: Map<string, number>;
  installLog: string | null;
  uiConfig: UiConfig | null;
  settingsOpen: boolean;
  setupOpen: boolean;
  targetSerial: string | null;
  targetAvd: string | null;
  targetName: string | null;
  targetKind: TargetKind | null;
  targetAt: number;
  packages: Record<string, string>;
  setPackage: (serial: string, packageName: string | null) => void;
  onboarding: OnboardingTarget | null;
  pendingSelectId: number | null;
  metricScreen: string | null;
  openScreenMetrics: (view: "metrics" | "screenmap", screen: string | null) => void;
  screenFilter: ScreenFilter | null;
  openScreenRequests: (screen: string, ids: number[]) => void;
  clearScreenFilter: () => void;
  allDevices: boolean;
  setAllDevices: (all: boolean) => void;
  seenDevices: string[];
  requestSelect: (id: number) => void;
  setPendingSelectId: (id: number | null) => void;
  setActiveView: (v: View) => void;
  setMetro: (m: MetroStatus | null) => void;
  ingest: (events: TrafficEvent[]) => void;
  clear: () => void;
  setInstallLog: (line: string | null) => void;
  setUiConfig: (c: UiConfig) => void;
  setSettingsOpen: (open: boolean) => void;
  setSetupOpen: (open: boolean) => void;
  setTarget: (serial: string | null, name: string | null, kind: TargetKind) => void;
  setOnboarding: (t: OnboardingTarget | null) => void;
}

export const useTraffic = create<TrafficState>((set) => ({
  exchanges: new Map(),
  order: [],
  wsConnections: new Map(),
  seen: new Set(),
  activeView: "requests",
  metro: null,
  routedHits: new Map(),
  installLog: null,
  uiConfig: null,
  settingsOpen: false,
  setupOpen: false,
  targetSerial: null,
  targetAvd: null,
  targetName: null,
  targetKind: null,
  targetAt: 0,
  packages: {},
  setPackage: (serial, packageName) =>
    set((s) => {
      const packages = { ...s.packages };
      if (packageName) packages[serial] = packageName;
      else delete packages[serial];
      return { packages };
    }),
  onboarding: null,
  pendingSelectId: null,
  metricScreen: null,
  openScreenMetrics: (activeView, metricScreen) => set({ activeView, metricScreen }),
  screenFilter: null,
  openScreenRequests: (screen, ids) =>
    set((s) => ({ screenFilter: { screen, ids }, activeView: "requests", allDevices: s.allDevices || isElsewhere(s, ids[0]) })),
  clearScreenFilter: () => set({ screenFilter: null }),
  allDevices: false,
  setAllDevices: (allDevices) => set({ allDevices }),
  seenDevices: [],
  requestSelect: (id) =>
    set((s) => ({ pendingSelectId: id, activeView: "requests", metricScreen: null, screenFilter: null, allDevices: s.allDevices || isElsewhere(s, id) })),
  setPendingSelectId: (id) => set({ pendingSelectId: id }),
  setActiveView: (v) => set({ activeView: v, metricScreen: null }),
  setMetro: (m) => set({ metro: m }),
  setInstallLog: (line) => set({ installLog: line }),
  setUiConfig: (c) => set({ uiConfig: c }),
  setSettingsOpen: (open) => set({ settingsOpen: open }),
  setSetupOpen: (open) => set({ setupOpen: open }),
  setTarget: (serial, name, kind) =>
    set({
      targetSerial: serial,
      targetName: name,
      targetKind: kind,
      targetAvd: kind === "emulator" ? name : null,
      targetAt: Date.now(),
    }),
  setOnboarding: (t) => set({ onboarding: t }),
  clear: () =>
    set({
      exchanges: new Map(),
      order: [],
      wsConnections: new Map(),
      seen: new Set(),
      routedHits: new Map(),
      screenFilter: null,
      metricScreen: null,
      seenDevices: [],
    }),
  ingest: (events) =>
    set((s) => {
      let exchanges = s.exchanges;
      let order = s.order;
      let orderChanged = false;
      let wsConnections = s.wsConnections;
      let routedHits = s.routedHits;
      let seenDevices = s.seenDevices;
      const see = (device: string | undefined) => {
        if (device != null && !seenDevices.includes(device)) seenDevices = [...seenDevices, device];
      };
      const seen = s.seen;
      for (const ev of events) {
        switch (ev.type) {
          case "ExchangeStarted": {
            if (exchanges === s.exchanges) exchanges = new Map(s.exchanges);
            exchanges.set(ev.id, {
              id: ev.id,
              request: ev.request,
              response: null,
              error: null,
              timing: { ttfb_ms: null, download_ms: null, total_ms: null },
              protocol: "",
              device: ev.device,
            });
            if (!seen.has(ev.id)) {
              if (!orderChanged) {
                order = [...s.order];
                orderChanged = true;
              }
              seen.add(ev.id);
              order.push(ev.id);
              see(ev.device);
              const routed = ev.request.routed;
              if (routed) {
                if (routedHits === s.routedHits) routedHits = new Map(s.routedHits);
                const key = hitKey(routed.route_id, routed.target);
                routedHits.set(key, (routedHits.get(key) ?? 0) + 1);
              }
            }
            break;
          }
          case "ExchangeCompleted": {
            const ex = exchanges.get(ev.id);
            if (ex) {
              if (exchanges === s.exchanges) exchanges = new Map(s.exchanges);
              exchanges.set(ev.id, {
                ...ex,
                response: ev.response,
                timing: ev.timing,
                protocol: ev.protocol,
              });
            }
            break;
          }
          case "ExchangeFailed": {
            const ex = exchanges.get(ev.id);
            if (ex) {
              if (exchanges === s.exchanges) exchanges = new Map(s.exchanges);
              exchanges.set(ev.id, { ...ex, error: ev.error });
            }
            break;
          }
          case "Ws": {
            if (wsConnections === s.wsConnections) wsConnections = new Map(s.wsConnections);
            applyWs(wsConnections, ev);
            see(ev.device);
            break;
          }
        }
      }
      if (wsConnections !== s.wsConnections) evictWsConnections(wsConnections);
      if (orderChanged && order.length > MAX_EXCHANGES) {
        const excess = order.length - MAX_EXCHANGES;
        for (let i = 0; i < excess; i++) {
          exchanges.delete(order[i]);
          seen.delete(order[i]);
        }
        order = order.slice(excess);
      }
      if (
        exchanges === s.exchanges &&
        !orderChanged &&
        wsConnections === s.wsConnections
      ) {
        return s;
      }
      return {
        exchanges,
        order,
        wsConnections,
        routedHits,
        seenDevices,
      };
    }),
}));

function isElsewhere(s: TrafficState, id: number): boolean {
  const device = s.exchanges.get(id)?.device;
  return device != null && device !== s.targetAvd && device !== s.targetSerial;
}

function evictWsConnections(map: Map<number, WsConnection>) {
  let excess = map.size - MAX_WS_CONNECTIONS;
  if (excess <= 0) return;
  for (const [id, conn] of map) {
    if (excess <= 0) return;
    if (conn.closed) {
      map.delete(id);
      excess -= 1;
    }
  }
  for (const id of map.keys()) {
    if (excess <= 0) return;
    map.delete(id);
    excess -= 1;
  }
}

function applyWs(map: Map<number, WsConnection>, ev: WsEvent & { device?: string }) {
  switch (ev.kind) {
    case "Opened":
      map.set(ev.id, { id: ev.id, url: ev.url, device: ev.device, openedAt: ev.opened_at, closed: false, frames: [] });
      break;
    case "Frame": {
      const conn =
        map.get(ev.id) ?? { id: ev.id, url: "(unknown)", device: ev.device, openedAt: ev.at, closed: false, frames: [] };
      conn.frames.push({
        seq: ev.seq,
        direction: ev.direction,
        payload: ev.payload,
        at: ev.at,
      });
      if (conn.frames.length > MAX_WS_FRAMES) {
        conn.frames.splice(0, conn.frames.length - MAX_WS_FRAMES);
      }
      map.set(ev.id, conn);
      break;
    }
    case "Closed": {
      const conn = map.get(ev.id);
      if (conn) map.set(ev.id, { ...conn, closed: true });
      break;
    }
  }
}
