import { emit } from "@tauri-apps/api/event";
import { loadMetricSnapshots, loadSlowMs } from "../../lib/prefs";
import { invoke } from "../../lib/tauri";
import { useTraffic } from "../../store/traffic";
import { groups } from "./cards";
import { sessionTransitions, type Report } from "./report";
import { type assetFilters, filterAssets, imageSize, isImage, resources } from "./resources";
import {
  baselineFor, buildSnapshot, comparable, compareSnapshots, editSnapshots, regressions, snapshotChanges,
  type MetricSnapshot, type SnapshotArgs, type SnapshotEdit,
} from "./snapshots";
import { persistSnapshots } from "./syncSnapshots";

type View = "assets" | "insights" | "session_map";

interface Args extends SnapshotArgs {
  serial?: string;
  screen?: string;
  from_ms?: number;
  to_ms?: number;
  last_ms?: number;
  view?: "overview" | "issues" | "network" | "performance";
  filter?: keyof typeof assetFilters;
  search?: string;
  offset?: number;
  limit?: number;
  before?: string;
  after?: string;
}

export interface MetricRequest {
  kind: View | SnapshotEdit | "compare";
  args: Args;
  reply: string;
}

function page<T>(items: T[], { offset = 0, limit = 40 }: Args) {
  const end = offset + limit;
  return { total: items.length, next: end < items.length ? end : null, items: items.slice(offset, end) };
}

function sessionInfo(s: MetricSnapshot) {
  return { id: s.id, label: s.label, build: s.build, baseline: !!s.baseline, coverage: s.coverage, startedAt: s.startedAt };
}

export function compareSessions(saved: MetricSnapshot[], current: MetricSnapshot | null, args: Args) {
  const after = args.after ? saved.find(s => s.id === args.after) : current;
  if (!after) throw new Error("Choose a saved after ID or capture a session.");
  const before = args.before ? saved.find(s => s.id === args.before) : baselineFor(saved, after);
  if (!before) throw new Error("Choose a saved before ID. No matching baseline was found.");
  if (before.id === after.id) throw new Error("Choose two different sessions.");
  const { totals, domains } = compareSnapshots(before, after);
  const changed = domains.filter(d => d.deltaWire || d.deltaCount);
  return {
    before: sessionInfo(before), after: sessionInfo(after), comparable: comparable(before, after),
    partial: [before, after].some(s => s.coverage.captured < s.coverage.total),
    regressions: regressions(before, after), changes: snapshotChanges(before, after), totals,
    domains: page(changed, args),
  };
}

export function metricView(kind: View, report: Report, args: Args, slow: number, saved: MetricSnapshot[] = []) {
  const { network, build, devices, ranges, started_at, length_ms, session, kept, app_note } = report;
  const scope = { build, started_at, length_ms, ranges, session, kept, app_note, serial: args.serial };
  if (kind === "session_map") {
    if (!args.serial && devices.length > 1) throw new Error("Select a serial for the session map.");
    const screens = page(report.screens, args);
    const transitions = page(sessionTransitions(report.visits), args);
    const visits = page(report.visits, args);
    return {
      ...scope, screens: screens.items, visits: visits.items, transitions: transitions.items,
      totals: { screens: screens.total, visits: visits.total, transitions: transitions.total },
      next: screens.next ?? transitions.next ?? visits.next,
    };
  }
  const totals = resources(network);
  if (kind === "assets") {
    const result = page(filterAssets(network.assets, args.filter, args.search), args);
    const exchanges = useTraffic.getState().exchanges;
    const items = result.items.map(asset => {
      const exchange = exchanges.get(asset.id);
      const body = exchange?.response?.body;
      const dimensions = isImage(asset) && body?.data_b64 ? imageSize(body.data_b64, asset.mime) : undefined;
      return { ...asset, dimensions, truncated: body?.truncated, request_available: !!exchange };
    });
    return { ...scope, resources: totals, ...result, items };
  }
  const view = args.view ?? "overview";
  const rows = groups(view, report, slow).flatMap(group => group.rows.map(row => ({ group: group.title, ...row })));
  const current = view === "overview" && !ranges.length && saved.length ? currentSnapshot(report) : null;
  const baseline = current && baselineFor(saved, current);
  return {
    ...scope, view, count: network.count, failed: network.failed, pending: network.pending,
    downloaded: network.wire_bytes, uploaded: network.sent_bytes, latency: network.latency,
    resources: totals, slow_ms: slow, ...page(rows, args),
    baseline: baseline?.id, regressions: current && baseline ? regressions(baseline, current) : undefined,
  };
}

function currentSnapshot(report: Report) {
  return buildSnapshot(report, { id: "__current", label: "Current session", createdAt: 0 });
}

async function live(args: Args) {
  const range = args.from_ms != null || args.to_ms != null ? [args.from_ms ?? 0, args.to_ms ?? Number.MAX_SAFE_INTEGER] : undefined;
  const report = await invoke<Report>("metrics_report", { device: args.serial, screen: args.screen, range, lastMs: args.last_ms });
  if (args.serial && !report.devices.some(d => d.serial === args.serial || d.name === args.serial)) {
    throw new Error("No metrics for that device. Check beholder_devices.");
  }
  if (!report.session.count && !report.app) throw new Error("No metrics captured yet.");
  return report;
}

async function run({ kind, args }: MetricRequest) {
  if (kind === "compare") {
    if (args.after && args.serial) throw new Error("A serial applies only to the current session.");
    const current = args.after ? null : currentSnapshot(await live(args));
    return compareSessions(loadMetricSnapshots(), current, args);
  }
  if (kind === "assets" || kind === "session_map" || kind === "insights") {
    return metricView(kind, await live(args), args, loadSlowMs(), loadMetricSnapshots());
  }
  const report = kind === "save_snapshot" ? await live(args) : undefined;
  const next = editSnapshots(kind, loadMetricSnapshots(true), args, report);
  const updated = kind === "save_snapshot" ? next[next.length - 1] : next.find(s => s.id === args.id);
  if (!await persistSnapshots(next)) throw new Error("Saved locally. Refresh the bridge before retrying.");
  return updated ? sessionInfo(updated) : { deleted: args.id };
}

export async function respondToMetrics(request: MetricRequest) {
  if (!/^metrics-report-[a-f0-9]{64}$/.test(request.reply)) return;
  let response;
  try {
    response = { report: await run(request) };
  } catch (error) {
    response = { error: error instanceof Error ? error.message : String(error) };
  }
  await emit(request.reply, response);
}
