import { readFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";
import { join } from "node:path";

function median(values) {
  const sorted = values.toSorted((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return (sorted[mid] + sorted[Math.floor((sorted.length - 1) / 2)]) / 2;
}

function resources(samples, start, end) {
  let cpuSeconds = 0;
  let peakMiB = 0;
  let area = 0;
  let covered = 0;
  for (let i = 1; i < samples.length; i++) {
    const [from, before] = samples[i - 1];
    const [to, after] = samples[i];
    const ms = Math.min(end, to) - Math.max(start, from);
    if (ms <= 0) continue;
    if (to - from > 250) throw new Error("Sampling gap");
    let rss = 0;
    for (const [id, [, cpu, memory]] of Object.entries(after)) {
      const delta = cpu - (Object.hasOwn(before, id) ? before[id][1] : 0);
      if (!Number.isFinite(delta) || delta < 0 || !Number.isFinite(memory) || memory < 0) throw new Error("Invalid process sample");
      cpuSeconds += delta * ms / (to - from);
      rss += memory;
    }
    covered += ms;
    area += rss * ms;
    if (to <= end) peakMiB = Math.max(peakMiB, rss);
  }
  if (!peakMiB || covered !== end - start) throw new Error("Incomplete sampling window");
  return { cpuSeconds, cpuPercent: 100000 * cpuSeconds / covered, meanMiB: area / covered, peakMiB };
}

export function compare(events, history, samples) {
  const rounds = [];
  let reference;
  let previous = 0;
  for (const { mode, start, end, startup, serviceRevision, requests } of events) {
    if (mode === "warmup") continue;
    if (!["serial", "parallel"].includes(mode) || !Number.isSafeInteger(start) || !Number.isSafeInteger(end)
        || start < previous || start >= end) throw new Error("Invalid run window");
    previous = end;
    if (startup !== undefined && !["cold-app", "warm"].includes(startup)) throw new Error("Unknown startup condition");
    if ((serviceRevision !== undefined || requests !== undefined) &&
        (!startup || typeof serviceRevision !== "string" || !serviceRevision.trim() || !Number.isSafeInteger(requests) || requests <= 0)) {
      throw new Error("Incomplete service evidence");
    }
    const jobs = history.filter((j) => j.at >= start && j.at < end);
    const devices = Map.groupBy(jobs, (j) => j.device);
    if (devices.size !== 2 || jobs.some((j) => j.ok !== true || !j.device || !j.test || !j.runContext?.apk ||
      !j.runContext.driver || !j.runContext.layout || !j.runContext.testRevision || !Number.isSafeInteger(j.at) ||
      !Number.isSafeInteger(j.ms) || j.ms <= 0 || j.at + j.ms > end)) throw new Error("Incomplete lab results");
    const cases = jobs.map(({ device, test, scenario, row, runContext }) => ({ device, test, scenario, row, runContext }))
      .sort((a, b) => a.device.localeCompare(b.device));
    const profile = { cases, startup, serviceRevision };
    reference ??= profile;
    if (!isDeepStrictEqual(profile, reference)) throw new Error("Case or profile mismatch");
    const lanes = [...devices.values()].map((group) => [Math.min(...group.map((j) => j.at)), Math.max(...group.map((j) => j.at + j.ms))]);
    const overlap = Math.max(0, Math.min(lanes[0][1], lanes[1][1]) - Math.max(lanes[0][0], lanes[1][0]));
    if ((mode === "parallel") !== (overlap > 0)) throw new Error("Unexpected suite overlap");
    rounds.push({ mode, seconds: (end - start) / 1000, overlapMs: overlap, ...resources(samples, start, end),
      ...(requests !== undefined && { requests }) });
  }
  const groups = Map.groupBy(rounds, (r) => r.mode);
  if (!groups.has("serial") || groups.get("serial").length !== groups.get("parallel")?.length) throw new Error("Unbalanced rounds");
  const medians = Object.fromEntries([...groups].map(([mode, group]) => [mode,
    Object.fromEntries(["seconds", "cpuSeconds", "cpuPercent", "meanMiB", "peakMiB"].map((k) => [k, median(group.map((r) => r[k]))])),
  ]));
  return {
    checks: rounds.length * reference.cases.length,
    ...(reference.startup && { startup: reference.startup }),
    ...(reference.serviceRevision && { requests: rounds.reduce((sum, r) => sum + r.requests, 0) }),
    rounds, medians,
  };
}

if (import.meta.main) {
  const rows = (name) => readFileSync(join(process.argv[2], name), "utf8").trim().split("\n").map((line) => JSON.parse(line));
  console.log(JSON.stringify(compare(rows("events.jsonl"), rows("lab/runs/history.jsonl"), rows("samples.jsonl")), null, 2));
}
