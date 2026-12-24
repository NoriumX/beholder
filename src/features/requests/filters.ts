import type { HttpExchange } from "../../store/types";

export interface Filters {
  text: string;
  status: "all" | "2xx" | "3xx" | "4xx" | "5xx";
  method: string;
  failuresOnly: boolean;
  slowOnly: boolean;
  inBodies: boolean;
  includeDomains: string[];
  excludeDomains: string[];
  localOnly: boolean;
}

export interface ScreenFilter {
  screen: string;
  ids: number[];
}

export function applyScreenFilter(exchanges: HttpExchange[], filter: ScreenFilter | null): HttpExchange[] {
  if (filter == null) return exchanges;
  const ids = new Set(filter.ids);
  return exchanges.filter((ex) => ids.has(ex.id));
}

export function devicesIn(items: Iterable<{ device?: string }>, chosen: string | null = null): string[] {
  const found = new Set(chosen == null ? [] : [chosen]);
  for (const { device } of items) if (device != null) found.add(device);
  return [...found].sort();
}

export function applyDeviceFilter(exchanges: HttpExchange[], device: string | null): HttpExchange[] {
  return device == null ? exchanges : exchanges.filter((ex) => ex.device === device);
}

export function isFailed(ex: HttpExchange): boolean {
  if (ex.error != null) return true;
  const status = ex.response?.status ?? null;
  return status != null && status >= 400;
}

export type QuickMode = "all" | "errors" | "slow";

export function isSlow(ex: HttpExchange, slowMs: number): boolean {
  const total = ex.timing.total_ms;
  return total != null && total >= slowMs;
}

export function quickModeOf(f: Filters): QuickMode | "custom" {
  if (f.failuresOnly && f.slowOnly) return "custom";
  if (f.failuresOnly) return "errors";
  if (f.slowOnly) return "slow";
  return "all";
}

export function withQuickMode(f: Filters, mode: QuickMode): Filters {
  return { ...f, failuresOnly: mode === "errors", slowOnly: mode === "slow" };
}

export function filterRequests(exchanges: HttpExchange[], f: Filters, slowMs = 500) {
  const rows: HttpExchange[] = [];
  const scope = { ...f, failuresOnly: false, slowOnly: false };
  const counts = { all: 0, errors: 0, slow: 0 };
  for (const ex of exchanges) {
    if (!matchFilters(ex, scope, slowMs)) continue;
    counts.all++;
    const failed = isFailed(ex);
    const slow = isSlow(ex, slowMs);
    if (failed) counts.errors++;
    if (slow) counts.slow++;
    if ((!f.failuresOnly || failed) && (!f.slowOnly || slow)) rows.push(ex);
  }
  return { rows, counts };
}

export function quickCounts(exchanges: HttpExchange[], f: Filters, slowMs = 500): Record<QuickMode, number> {
  return filterRequests(exchanges, f, slowMs).counts;
}

export function clearFilters(): Filters {
  return {
    text: "",
    status: "all",
    method: "",
    failuresOnly: false,
    slowOnly: false,
    inBodies: false,
    includeDomains: [],
    excludeDomains: [],
    localOnly: false,
  };
}

export interface DomainOption {
  host: string;
  count: number;
  state: "off" | "only" | "hidden";
}

export function domainOptions(exchanges: HttpExchange[], f: Filters, limit = 8): DomainOption[] {
  const counts = new Map<string, number>();
  for (const ex of exchanges) counts.set(ex.request.host, (counts.get(ex.request.host) ?? 0) + 1);
  const busiest = [...counts.keys()].sort((a, b) => counts.get(b)! - counts.get(a)!).slice(0, limit).sort();
  const unlisted = [...f.includeDomains, ...f.excludeDomains].filter((host) => !busiest.includes(host)).sort();
  return [...unlisted, ...busiest].map((host) => ({
    host,
    count: counts.get(host) ?? 0,
    state: f.includeDomains.includes(host) ? "only" : f.excludeDomains.includes(host) ? "hidden" : "off",
  }));
}

export function cycleDomain(f: Filters, host: string): Filters {
  const without = (list: string[]) => list.filter((h) => h !== host);
  if (f.includeDomains.includes(host)) {
    return { ...f, includeDomains: without(f.includeDomains), excludeDomains: [...f.excludeDomains, host] };
  }
  if (f.excludeDomains.includes(host)) return { ...f, excludeDomains: without(f.excludeDomains) };
  return { ...f, includeDomains: [...f.includeDomains, host] };
}

export interface FilterToken {
  key: string;
  label: string;
  without: Filters;
}

export function activeTokens(f: Filters): FilterToken[] {
  const tokens: FilterToken[] = [];
  const add = (key: string, label: string, patch: Partial<Filters>) =>
    tokens.push({ key, label, without: { ...f, ...patch } });
  if (f.status !== "all") add("status", f.status, { status: "all" });
  if (f.method) add("method", f.method.toUpperCase(), { method: "" });
  if (f.failuresOnly) add("failures", "Errors", { failuresOnly: false });
  if (f.slowOnly) add("slow", "Slow", { slowOnly: false });
  if (f.localOnly) add("local", "Local routes", { localOnly: false });
  if (f.inBodies) add("bodies", "In bodies", { inBodies: false });
  for (const host of f.includeDomains) {
    add(`only:${host}`, `Only ${host}`, { includeDomains: f.includeDomains.filter((h) => h !== host) });
  }
  for (const host of f.excludeDomains) {
    add(`hide:${host}`, `Hide ${host}`, { excludeDomains: f.excludeDomains.filter((h) => h !== host) });
  }
  return tokens;
}

export function matchFilters(ex: HttpExchange, f: Filters, slowMs = 500): boolean {
  if (f.method && ex.request.method !== f.method.toUpperCase()) return false;
  const status = ex.response?.status ?? null;
  if (f.localOnly && !ex.request.routed) return false;
  if (f.failuresOnly && !isFailed(ex)) return false;
  if (f.slowOnly && !isSlow(ex, slowMs)) return false;
  if (f.status !== "all") {
    if (status == null) return false;
    if (`${Math.floor(status / 100)}xx` !== f.status) return false;
  }
  if (f.includeDomains.length > 0 && !f.includeDomains.includes(ex.request.host)) return false;
  if (f.excludeDomains.includes(ex.request.host)) return false;
  if (f.text) {
    const t = f.text.toLowerCase();
    const url = `${ex.request.host}${ex.request.path} ${ex.request.url}`.toLowerCase();
    if (url.includes(t)) return true;
    if (f.inBodies) {
      const reqBody = ex.request.body?.text?.toLowerCase() ?? "";
      const resBody = ex.response?.body?.text?.toLowerCase() ?? "";
      if (reqBody.includes(t) || resBody.includes(t)) return true;
    }
    return false;
  }
  return true;
}
