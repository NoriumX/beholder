import { useQuery } from "@tanstack/react-query";
import { invoke } from "../../lib/tauri";
import type { Transition } from "../screenmap/types";

export const SLOTS = 120;

export interface Latency {
  p50: number;
  p75: number;
  p90: number;
  p95: number;
  p99: number;
  max: number;
}

export interface Share {
  part: number;
  of: number;
}

export interface HostStat {
  host: string;
  count: number;
  failed: number;
  wire_bytes: number;
  decoded_bytes: number;
  sent_bytes: number;
  p95_ms: number | null;
}

export interface EndpointStat {
  method: string;
  host: string;
  path: string;
  count: number;
  failed: number;
  wire_bytes: number;
  wait_ms: number;
  download_ms: number;
  latency: Latency;
  slowest_id: number;
}

export type Kind = "json" | "text" | "image" | "video" | "audio" | "other";

export interface Asset {
  id: number;
  path: string;
  host: string;
  mime: string;
  downloads: number;
  revalidated: number;
  wire_bytes: number;
  largest: number;
  repeated_bytes: number;
  max_age: number | null;
  policy: string;
}

export interface Failure {
  id: number;
  at: number;
  method: string;
  path: string;
  host: string;
  status: number;
  retry_id: number | null;
  retry_status: number | null;
}

export interface Network {
  assets: Asset[];
  failures: Failure[];
  count: number;
  failed: number;
  pending: number;
  wire_bytes: number;
  decoded_bytes: number;
  sent_bytes: number;
  latency: Latency | null;
  first_byte_ms: number | null;
  peak_in_flight: number;
  answers: { success: number; revalidated: number; redirect: number; rejected: number; server: number; none: number };
  compressed: Share;
  cacheable: Share;
  kinds: { kind: Kind; count: number; wire_bytes: number }[];
  hosts: HostStat[];
  slowest: EndpointStat[];
  most_time: EndpointStat[];
  spread: number[];
}

export interface Visit {
  screen: string;
  from: number;
  to: number;
}

export interface ScreenStat {
  screen: string;
  visits: number;
  time_ms: number;
  loaded_ms: number | null;
  requests_per_visit: number;
  wire_bytes_per_visit: number;
  failed: number;
  p95_ms: number | null;
  late_frames: number | null;
  cpu: number | null;
  memory_change: number | null;
}

export interface AppReport {
  package: string;
  samples: number;
  memory: { peak: number; last: number; lowest: number; growth_per_minute: number | null; exact: boolean } | null;
  cpu: { average: number; peak: number; threads: { name: string; percent: number }[] } | null;
  frames: { total: number; late: number; p50_ms: number | null; p95_ms: number | null; slowest_ms: number | null } | null;
  threads: number | null;
  open_files: number | null;
  starts: { at: number; ms: number; cold: boolean }[];
  crashes: number;
  not_responding: number;
  js_errors: number;
  events: { at: number; kind: "start" | "crash" | "not_responding" | "js_error"; text: string }[];
  device: { cores: number; busy: number | null; memory_total: number; memory_available: number } | null;
}

export interface Finding {
  kind: string;
  title: string;
  why: string;
  fix: string;
  method: string;
  host: string;
  path: string;
  avoidable_requests: number;
  avoidable_bytes: number;
  estimated: boolean;
  request_ids: number[];
}

export interface Series {
  slot_ms: number;
  p50: (number | null)[];
  p95: (number | null)[];
  wire_bytes: number[];
  in_flight: number[];
  heat: number[][];
  memory: (number | null)[];
  cpu: (number | null)[];
  late_frames: (number | null)[];
}

export interface Report {
  build?: { package: string; version: string; code: number };
  started_at: number;
  length_ms: number;
  ranges: [number, number][];
  devices: { name: string; serial: string }[];
  session: { count: number; failed: number; wire_bytes_in: number; bytes_out: number };
  kept: number;
  network: Network;
  app: AppReport | null;
  app_note: string | null;
  visits: Visit[];
  screens: ScreenStat[];
  findings: Finding[];
  series: Series;
}

export function sessionTransitions(visits: Visit[]) {
  const transitions = new Map<string, Transition>();
  visits.forEach(({ screen: to }, i) => {
    const from = visits[i-1]?.screen;
    if (!from || from === to) return;
    const key = JSON.stringify([from,to]);
    const entry = transitions.get(key);
    if (entry) entry.count++;
    else transitions.set(key, { from, to, count: 1, declared: false, via: [] });
  });
  return [...transitions.values()];
}

export interface Choice {
  screen: string;
  from: number | null;
}

const REFRESH_MS = 2_000;
const OPEN_END = Number.MAX_SAFE_INTEGER;

export function pickedVisit(visits: Visit[], pick: Choice | null): Visit | null {
  const from = pick?.from;
  if (from == null) return null;
  const same = visits.filter((visit) => visit.screen === pick?.screen);
  return same.reduce<Visit | null>((best, visit) => (best && Math.abs(best.from - from) <= Math.abs(visit.from - from) ? best : visit), null);
}

export function narrow(visits: Visit[], pick: Choice | null): { screen?: string; range?: [number, number] } {
  if (!pick || !visits.some((visit) => visit.screen === pick.screen)) return {};
  const visit = pickedVisit(visits, pick);
  if (!visit) return { screen: pick.screen };
  return { range: [visit.from, visit === visits[visits.length - 1] ? OPEN_END : visit.to] };
}

export function reportKey(device: string | null, scope: { screen?: string; range?: [number, number] } = {}) {
  return ["metrics", device, scope.screen ?? null, scope.range ?? null] as const;
}

export function useReport(device: string | null, scope: { screen?: string; range?: [number, number] } = {}, enabled = true) {
  return useQuery({
    queryKey: reportKey(device, scope),
    queryFn: () => invoke<Report>("metrics_report", { device, ...scope }),
    refetchInterval: REFRESH_MS,
    staleTime: 0,
    gcTime: 60_000,
    retry: 0,
    enabled,
  });
}

export function endpointName(endpoint: EndpointStat, list: EndpointStat[]): string {
  const twins = list.filter((other) => other !== endpoint && other.path === endpoint.path);
  const method = twins.some((other) => other.host === endpoint.host) ? `${endpoint.method} ` : "";
  const host = twins.some((other) => other.host !== endpoint.host) ? endpoint.host : "";
  return `${method}${host}${endpoint.path}`;
}

export function clock(ms: number): string {
  const seconds = Math.max(0, Math.round(ms / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

export function percent(part: number, whole: number): string {
  if (whole <= 0 || part <= 0) return "0%";
  const value = (part / whole) * 100;
  if (value < 0.1) return "<0.1%";
  if (value > 99.9 && value < 100) return ">99.9%";
  return `${+value.toFixed(value < 10 || value > 99 ? 1 : 0)}%`;
}
