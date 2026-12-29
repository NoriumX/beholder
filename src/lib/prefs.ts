import { clearFilters, type Filters } from "../features/requests/filters";
import {
  DEFAULT_DB_LAYOUT,
  parseDbLayout,
  serializeDbLayout,
} from "../features/database/layout";
import type { DbLayout } from "../features/database/layout";
import {
  DEFAULT_REQUEST_DETAIL_LAYOUT,
  parseRequestDetailLayout,
  serializeRequestDetailLayout,
  type RequestDetailLayout,
} from "../features/requests/layout";
import {
  createInitialTabs,
  parseTabs,
  serializeTabs,
  type SqlTabs,
} from "../features/database/tabs";
import { parseSnapshots, serializeSnapshots } from "../features/metrics/snapshots";
import type { MetricSnapshot } from "../features/metrics/snapshots";

export function loadFilters(): Filters {
  try {
    const raw = localStorage.getItem("beholder.filters");
    if (!raw) return clearFilters();
    return { ...clearFilters(), ...JSON.parse(raw) };
  } catch {
    return clearFilters();
  }
}

export function saveFilters(f: Filters) {
  localStorage.setItem("beholder.filters", JSON.stringify(f));
}

export function loadEnabledRoutes(): string[] {
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem("beholder.enabledRoutes") ?? "[]");
    if (!Array.isArray(parsed)) return [];
    return parsed.filter((key): key is string => typeof key === "string");
  } catch {
    return [];
  }
}

export function saveEnabledRoutes(keys: string[]) {
  localStorage.setItem("beholder.enabledRoutes", JSON.stringify(keys));
}

export const DEFAULT_DISCOVERY_ADDRESS = "http://localhost:8090";

export function loadDiscoveryAddress(): string {
  try {
    return localStorage.getItem("beholder.discoveryAddress") || DEFAULT_DISCOVERY_ADDRESS;
  } catch {
    return DEFAULT_DISCOVERY_ADDRESS;
  }
}

export function saveDiscoveryAddress(address: string) {
  localStorage.setItem("beholder.discoveryAddress", address);
}

export function loadFollow(): boolean {
  return localStorage.getItem("beholder.follow") !== "false";
}

export function saveFollow(v: boolean) {
  localStorage.setItem("beholder.follow", String(v));
}

export function loadSlowMs(): number {
  const v = Number(localStorage.getItem("beholder.slowMs"));
  return Number.isFinite(v) && v >= 50 ? v : 500;
}

export function saveSlowMs(v: number) {
  localStorage.setItem("beholder.slowMs", String(v));
}

export const DEFAULT_BODY_CAP_MB = 0.25;

export function loadBodyCapMb(): number {
  const v = Number(localStorage.getItem("beholder.bodyCapMb"));
  return Number.isFinite(v) && v > 0 ? v : DEFAULT_BODY_CAP_MB;
}

export function saveBodyCapMb(v: number) {
  localStorage.setItem("beholder.bodyCapMb", String(v));
}

export function loadDbLayout(): DbLayout {
  try {
    const raw = localStorage.getItem("beholder.dbLayout");
    if (!raw) return { ...DEFAULT_DB_LAYOUT };
    const parsed = parseDbLayout(raw);
    return parsed == null ? { ...DEFAULT_DB_LAYOUT } : { ...DEFAULT_DB_LAYOUT, ...parsed };
  } catch {
    return { ...DEFAULT_DB_LAYOUT };
  }
}

export function saveDbLayout(l: DbLayout) {
  localStorage.setItem("beholder.dbLayout", serializeDbLayout(l));
}

export function loadRequestDetailLayout(): RequestDetailLayout {
  try {
    const raw = localStorage.getItem("beholder.requestDetailLayout");
    if (!raw) return { ...DEFAULT_REQUEST_DETAIL_LAYOUT };
    const parsed = parseRequestDetailLayout(raw);
    return parsed == null
      ? { ...DEFAULT_REQUEST_DETAIL_LAYOUT }
      : { ...DEFAULT_REQUEST_DETAIL_LAYOUT, ...parsed };
  } catch {
    return { ...DEFAULT_REQUEST_DETAIL_LAYOUT };
  }
}

export function saveRequestDetailLayout(l: RequestDetailLayout) {
  localStorage.setItem("beholder.requestDetailLayout", serializeRequestDetailLayout(l));
}

export function loadSqlTabs(): SqlTabs {
  try {
    return parseTabs(localStorage.getItem("beholder.dbSqlTabs"));
  } catch {
    return createInitialTabs();
  }
}

export function saveSqlTabs(tabs: SqlTabs) {
  localStorage.setItem("beholder.dbSqlTabs", serializeTabs(tabs));
}

export function loadSqlHistory(): string[] {
  try {
    const raw = localStorage.getItem("beholder.dbSqlHistory");
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter((q): q is string => typeof q === "string");
  } catch {
    return [];
  }
}

export function saveSqlHistory(history: string[]) {
  localStorage.setItem("beholder.dbSqlHistory", JSON.stringify(history));
}

export function loadMetricSnapshots(strict = false): MetricSnapshot[] {
  if (strict) return parseSnapshots(localStorage.getItem("beholder.metricSnapshots"), true);
  try {
    return parseSnapshots(localStorage.getItem("beholder.metricSnapshots"));
  } catch {
    return [];
  }
}

export function saveMetricSnapshots(list: MetricSnapshot[]) {
  localStorage.setItem("beholder.metricSnapshots", serializeSnapshots(list));
}
