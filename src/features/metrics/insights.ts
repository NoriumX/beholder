import { formatBytes, formatMs } from "../../lib/format";
import { isLarge } from "./resources";
import { clock, endpointName, percent, type AppReport, type EndpointStat, type Report, type ScreenStat } from "./report";

export type Page = "overview" | "network" | "performance" | "assets" | "issues";
export type Fact = [string, string];
export interface Reading {
  id: string;
  name: string;
  value: string;
  note?: string;
  facts?: Fact[];
  why?: string;
  fix?: string;
  tone?: "danger" | "warn";
  ids?: number[];
  failure?: Report["network"]["failures"][number];
  endpoint?: EndpointStat;
  screen?: ScreenStat;
  share?: number;
}

export function selectReading(rows: Reading[], selected: string | null | undefined) {
  return selected === undefined ? rows[0] : rows.find(row => row.id === selected);
}

export const quantity = (n: number) => n.toLocaleString("en");
export const ratio = (value: number | null) => value == null ? "—" : `${value}%`;
export const signedBytes = (n: number | null) => n == null ? "—" : (n < 0 ? "−" : n > 0 ? "+" : "") + formatBytes(Math.abs(n));

function stability(app: AppReport): Reading[] {
  const categories = [
    ["crash", "Crashes", app.crashes, "Check the crash trace and reproduce the last action on the same screen."],
    ["not_responding", "Not responding", app.not_responding, "Check the main thread for blocking calls or long tasks."],
    ["js_error", "JS errors", app.js_errors, "Review the JavaScript stack and check for unhandled errors."],
  ] as const;
  return categories.map(([kind, name, n, fix]) => ({
    id: kind, name, value: quantity(n), tone: n ? "danger" : undefined, fix: n ? fix : undefined,
    facts: app.events.filter(event => event.kind === kind).map(event => [clock(event.at), event.text]),
  }));
}

const reasons: Record<number, string> = {
  400: "Bad Request", 401: "Unauthorized", 403: "Forbidden", 404: "Not Found", 408: "Request Timeout",
  409: "Conflict", 422: "Unprocessable Content", 429: "Too Many Requests", 500: "Internal Server Error",
  502: "Bad Gateway", 503: "Service Unavailable", 504: "Gateway Timeout",
};

export function issues({ network, ranges, findings, app }: Report, slow: number): Reading[] {
  const rows = app ? stability(app).filter(item => item.tone) : [];
  const audit = ranges.length ? [] : findings;
  if (network.failed && network.failures.length) {
    for (const failure of network.failures) {
      const recovered = failure.retry_id != null;
      const status = failure.status || "No response";
      rows.push({
        id: "failure-" + failure.id, name: failure.method + " " + failure.path, value: String(status),
        failure, ids: [failure.id], tone: recovered ? "warn" : "danger",
        note: recovered ? "Recovered · " + failure.retry_status : clock(failure.at),
        why: failure.host,
        facts: [["At", clock(failure.at)], ["Response", [status, reasons[failure.status]].filter(Boolean).join(" ")],
          ...(recovered ? [["Next response", String(failure.retry_status)]] as Fact[] : [])],
        fix: recovered ? "A matching GET succeeded within 5 seconds. Compare both attempts." :
          "Inspect the failed attempt and its response.",
      });
    }
  } else if (network.failed) {
    const { rejected, server, none } = network.answers;
    const failures = network.slowest.filter(e => e.failed > 0);
    rows.push({
      id: "failed", name: "Failed requests", value: quantity(network.failed), tone: "danger",
      ids: failures.filter(e => e.count === e.failed).map(e => e.slowest_id),
      facts: [["Client errors", quantity(rejected)], ["Server errors", quantity(server)], ["No answer", quantity(none)],
        ...failures.map(e => [e.method + " " + e.path, e.failed + " of " + e.count] as Fact)],
      why: `${quantity(network.failed)} of ${quantity(network.count)} requests failed.`,
      fix: "Check the response codes and retry behavior in Requests.",
    });
  }
  for (const asset of network.assets.filter(isLarge)) {
    rows.push({
      id: "image-" + asset.id, name: "Large image · " + asset.path, value: formatBytes(asset.largest),
      tone: "warn", ids: [asset.id], why: asset.host,
      facts: [["Format", asset.mime], ["Review threshold", "500 KiB"], ["Downloads", quantity(asset.downloads)]],
      fix: "Check the rendered size and try a smaller export or a more efficient format.",
    });
  }
  if (network.latency && network.latency.p95 > slow) {
    rows.push({
      id: "latency", name: "Slow responses", value: formatMs(network.latency.p95), tone: "warn",
      facts: [["Slow threshold", formatMs(slow)], ["Median", formatMs(network.latency.p50)], ["Slowest", formatMs(network.latency.max)]],
      why: "The response time at the 95th percentile exceeded your slow request threshold.",
      fix: "Compare server wait and download time for the slowest endpoints.",
    });
  }
  const growth = app?.memory?.growth_per_minute;
  if (!ranges.length && growth != null && growth > 3 * 1024 * 1024) {
    rows.push({
      id: "growth", name: "Memory growth", value: formatBytes(growth) + "/min", tone: "warn",
      why: "Memory increased by more than 3 MB per minute during this capture.",
      fix: "Repeat the same navigation and check whether memory returns to its starting level.",
    });
  }
  for (const f of audit) {
    const failing = f.kind === "failing";
    const value = failing ? "Failed" : f.avoidable_bytes ? (f.estimated ? "~" : "") + formatBytes(f.avoidable_bytes)
      : f.avoidable_requests ? quantity(f.avoidable_requests) + " calls" : "Review";
    rows.push({
      id: JSON.stringify([f.kind, f.method, f.host, f.path]), name: f.title, value,
      tone: failing ? "danger" : "warn", note: f.host, why: f.why, fix: f.fix, ids: f.request_ids,
      facts: [["Request", f.method + " " + f.host + f.path]],
    });
  }
  return rows.sort((a, b) => Number(b.tone === "danger") - Number(a.tone === "danger"));
}

export function endpoints(list: EndpointStat[], byTime = false): Reading[] {
  const max = Math.max(1, ...list.map(e => e.wait_ms + e.download_ms));
  return list.map(e => {
    const { latency, wait_ms, download_ms } = e;
    const total = wait_ms + download_ms;
    return {
      id: JSON.stringify([byTime, e.method, e.host, e.path]), name: endpointName(e, list),
      note: e.method, value: formatMs(byTime ? total : latency.p95),
      endpoint: e, share: byTime ? total / max : undefined, ids: [e.slowest_id],
      why: e.method + " " + e.host + e.path,
      facts: [
        ["Requests", quantity(e.count)], ["Failed", quantity(e.failed)], ["Downloaded", formatBytes(e.wire_bytes)],
        ["Median", formatMs(latency.p50)], ["95% within", formatMs(latency.p95)], ["99% within", formatMs(latency.p99)],
        ["Slowest", formatMs(latency.max)], ["Total wait", formatMs(wait_ms)], ["Total download", formatMs(download_ms)],
      ],
    };
  });
}

export function screenReadings(screens: ScreenStat[]): Reading[] {
  const top = Math.max(1, ...screens.map(s => s.loaded_ms ?? 0));
  return screens.map(s => ({
    id: "screen:" + s.screen, name: s.screen, screen: s, value: formatMs(s.loaded_ms),
    note: s.visits === 1 ? "1 visit" : quantity(s.visits) + " visits", share: s.loaded_ms == null ? undefined : s.loaded_ms / top,
    why: "Load time ends when requests go quiet for 0.7 seconds. Analytics and polling are excluded.",
    facts: [
      ["Visits", quantity(s.visits)], ["Time on screen", clock(s.time_ms)], ["Requests per visit", quantity(s.requests_per_visit)],
      ["Down per visit", formatBytes(s.wire_bytes_per_visit)], ["Failed", quantity(s.failed)], ["95% within", formatMs(s.p95_ms)],
      ["Late frames", ratio(s.late_frames)], ["CPU", ratio(s.cpu)], ["Memory per visit", signedBytes(s.memory_change)],
    ],
  }));
}

export function performance(app: AppReport) {
  const { cpu, memory, frames, device } = app;
  const resources: Reading[] = [];
  if (memory) resources.push({
    id: "memory", name: "Memory", value: formatBytes(memory.peak), note: "Peak",
    why: memory.exact ? "Memory attributed to the app process." : "Resident memory includes shared pages. Use a debug build for an exact reading.",
    facts: [["Lowest", formatBytes(memory.lowest)], ["Latest", formatBytes(memory.last)], ["Growth per minute", signedBytes(memory.growth_per_minute)]],
  });
  if (cpu) resources.push({
    id: "cpu", name: "CPU", value: ratio(cpu.average), note: "Average",
    why: "100% means one fully occupied core. Multiple threads can use more than one core.",
    facts: [["Peak", ratio(cpu.peak)], ...cpu.threads.map(t => [t.name, ratio(t.percent)] as Fact)],
  });
  if (frames?.total) resources.push({
    id: "frames", name: "Late frames", value: percent(frames.late, frames.total), note: quantity(frames.late) + " late",
    why: `${quantity(frames.late)} of ${quantity(frames.total)} frames missed their deadline.`,
    facts: [["Median", formatMs(frames.p50_ms)], ["95% within", formatMs(frames.p95_ms)], ["Slowest", formatMs(frames.slowest_ms)]],
  });
  const starts = [...app.starts].reverse();
  const main = starts.find(s => s.cold) ?? starts[0];
  if (main) resources.push({
    id: "launch", name: "App start", note: main.cold ? "Cold" : "Warm", value: formatMs(main.ms),
    why: "Time to the first screen draw. Cold starts include process creation.",
    facts: starts.map(s => [(s.cold ? "Cold " : "Warm ") + clock(s.at), formatMs(s.ms)]),
  });
  if (device || app.threads != null || app.open_files != null) resources.push({
    id: "process", name: "Process", value: quantity(app.samples) + " samples", why: app.package,
    facts: [["Threads", String(app.threads ?? "—")], ["Open files", String(app.open_files ?? "—")],
      ...(device ? [["Device CPU", ratio(device.busy)], ["Cores", String(device.cores)], ["Memory available", formatBytes(device.memory_available)],
        ["Device memory", formatBytes(device.memory_total)]] as Fact[] : [])],
  });
  return { resources, stability: stability(app) };
}
