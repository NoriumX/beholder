import { emit } from "@tauri-apps/api/event";
import { invoke } from "../../lib/tauri";
import { readScope, retryModel, type Strategy } from "./repositoryModel";
import { changeImpact, coverage, type CoverageCase, type Sample } from "./coverage";
import type { Lab, LabRun } from "./types";

export interface ReportRequest {
  kind: "coverage" | "audit" | "compare" | "diagnose" | "impact" | "repository" | "repair";
  args: {
    file?: string; row?: string; offset?: number; caseId?: string; paths?: string[];
    review?: unknown; clientLine?: number; serviceLine?: number; strategy?: Strategy; retryLimit?: number;
  };
  reply: string;
}

let identifiers = new Map<string, string>();
const layers = ["UI", "HTTP", "SQLite", "Events", "SQL", "Queue", "Recovery"] as const;
const number = (value: unknown) => typeof value === "number" && Number.isFinite(value) ? value : null;

function audit(item: CoverageCase) {
  const { checks, run, requests } = item.evidence;
  const draft = run?.baseline?.draft;
  return {
    ...(draft?.before.routing === "draft-only" && draft.after?.routing === "draft-only" && run?.baseline?.verifiedAfter
      && item.state === "passed" ? { verifiedRouting: "draft-only" } : {}),
    state: item.state, evidence: !!run, incomplete: !run || run.businessIncomplete === true || checks.some((c) => c.status === "missing"),
    requests: number(requests), blockedRequests: number(run?.guard?.length),
    layers: layers.map((layer) => {
      const rows = checks.filter((c) => c.layer === layer);
      const count = (status: string) => rows.filter((c) => c.status === status).length;
      return { layer, total: rows.length, passed: count("passed"), failed: count("failed"), missing: count("missing") };
    }),
  };
}

function draftActivity(run: LabRun, layer: string) {
  const draft = run.baseline?.draft;
  if (!draft?.before || !draft.after) return false;
  const { before, after } = draft;
  if (!before.revision || before.revision !== after.revision || before.runId !== after.runId
    || (before.runId && before.runId !== run.attempt?.id)) return false;
  if (before.orders !== 0 || before.outbox !== 0 || before.pending !== 0 || before.enqueued !== 0) return false;
  if (layer === "Queue") return after.pending > 0 || after.enqueued > 0;
  return layer === "SQL" && (after.orders > 0 || after.outbox > 0);
}

function diagnose(item: CoverageCase) {
  const run = item.last;
  const issue = item.evidence.checks.find((c) => c.status === "failed") ?? item.evidence.checks.find((c) => c.status === "missing");
  const step = item.evidence.run?.steps?.find((s) => s.status === "fail" || s.status === "error");
  const result = (category: string, next: string) => ({
    state: item.state, category, next,
    stepIndex: number(step?.index),
    layer: issue && layers.includes(issue.layer) ? issue.layer : null,
  });
  switch (item.state) {
    case "stale": return result("revision", "Rerun the current definition from a verified baseline.");
    case "untested": return result("untested", "Establish a baseline before diagnosing.");
    case "running": return result("running", "Wait for the current run.");
    case "passed": return result("passed", "No current failure to repair.");
    case "mixed": return result("intermittent", "Compare repeated runs on the same profile before editing.");
  }
  if (run?.attempt?.status === "stopped") return result("cancelled", "Verify cleanup before retrying.");
  if (run?.failureClass === "driver") return result("driver", "Verify the target and capture a fresh interaction in Screen Map.");
  if (run?.guard?.length) return result("guard", "Review the blocked request locally. Preserve the guard.");
  if (run?.baseline?.verifiedAfter === false && run.failureClass !== "setup" && !run.businessIncomplete
    && issue?.status === "failed" && draftActivity(run, issue.layer)) {
    if (item.target.kind === "catalog" && item.state === "failed" && run.canIsolateDraft && issue.layer === "Queue") {
      return {
        ...result("business", "A draft reached the order queue and was consumed. Propose isolated routing and keep all checks."),
        repair: { tool: "beholder_lab_propose_repair", routing: "draft-only", scope: "one-run", approval: "required",
          enqueued: number(run.baseline.draft?.after?.enqueued), pending: number(run.baseline.draft?.after?.pending) },
      };
    }
    return result("business", issue.layer === "Queue"
      ? "Check draft event routing and cumulative enqueues, even if the queue drained. Preserve the zero-enqueue rule."
      : "Check draft writes to orders and the outbox. Preserve the zero-write rule.");
  }
  if (run?.failureClass === "setup" || run?.baseline?.verifiedAfter === false)
    return result("setup", "Verify services, fixture and starting state before retrying.");
  if (run?.businessIncomplete || issue?.status === "missing")
    return result("evidence", "Collect missing observations before changing expectations.");
  if (issue) return result("business", "Verify the failed layer against an independent business rule.");
  if (item.state === "blocked") return result("blocked", "Check prerequisites and skipped steps.");
  return result(run?.failureClass === "product" ? "product" : "unclassified",
    "Inspect the failed step locally. Propose a separate repair only for a confirmed authoring issue.");
}

function compare(item: CoverageCase) {
  const { timing, evidence: { run } } = item;
  const resources = run?.resources;
  const canCompare = timing?.change != null && timing.count >= 2;
  return {
    state: item.state,
    comparison: !canCompare ? "insufficient" : timing.verified && !timing.partial ? "verified" : "exploratory",
    basis: timing ? (timing.scenario ? "scenario" : "job") : null,
    latestMs: number(timing?.latest), jobMs: number(timing?.jobMs),
    passingSamples: timing?.count ?? 0, p50Ms: number(timing?.p50), p95Ms: number(timing?.p95),
    changePercent: canCompare ? number(timing.change) : null,
    cpuPercent: number(resources?.cpuPercent), previousCpuMedian: number(timing?.priorCpu),
    peakRssBytes: number(resources?.peakRssBytes), previousRssMedianBytes: number(timing?.priorRss),
    requests: number(item.evidence.requests),
  };
}

function repository({ review, clientLine, serviceLine, strategy, retryLimit }: ReportRequest["args"]) {
  try {
    const scope = readScope(JSON.stringify(review));
    if (Object.keys(scope).some((k) => !["version", "parser", "client", "service"].includes(k))
      || [scope.client, scope.service].some((s) => Object.keys(s).some((k) => !["file", "revision", "changed", "lines", "status"].includes(k)))) {
      throw new Error();
    }
    if (!clientLine || !serviceLine || !scope.client.lines.includes(clientLine) || !scope.service.lines.includes(serviceLine)) {
      return { error: "Choose a reviewed line from both the client and service." };
    }
    if ((strategy !== "per-id" && strategy !== "per-request") || !retryLimit) throw new Error();
    const paths = retryModel(strategy, retryLimit);
    const witness = paths.find((path) => path.violated);
    return { report: {
      hypothetical: true, strategy, changed: scope.client.changed || scope.service.changed,
      reproduction: witness ? { version: 1, kind: "retry-fixture", lost: witness.lost, expectedRows: 1 } : null,
      outcomes: paths.map((path) => ({ lostReplies: path.lost, committedRows: path.events[path.events.length - 1].rows, duplicate: path.violated })),
    } };
  } catch {
    return { error: "Use a v1 source review, a service strategy and one to three retries." };
  }
}

export function labReport(lab: Lab, history: Sample[], { kind, args }: Pick<ReportRequest, "kind" | "args">,
  rules?: Record<string, string[]>) {
  if (kind === "repository") return repository(args);
  const cases = coverage(lab, history);
  const current = new Map<string, string>();
  const rows = cases.map((item) => {
    const key = JSON.stringify([lab.dir, item.id]);
    const caseId = identifiers.get(key) ?? crypto.randomUUID();
    current.set(key, caseId);
    return { caseId, item };
  });
  identifiers = current;
  if (kind === "impact") {
    const paths = args.paths?.map((p) => p.trim().replace(/\\/g, "/").replace(/^\.\//, ""));
    if (!paths?.length || paths.length > 256 || paths.some((p) => p.length > 512 || /[:\p{Cc}\p{Cf}]/u.test(p)
      || p.split("/").some((part) => !part || part === ".." || part === "."))) {
      return { error: "Use 1–256 repository-relative file paths." };
    }
    const { affected, unmapped } = changeImpact(cases, paths.join("\n"), rules);
    const indexes = (names: string[]) => paths.flatMap((p, i) => names.includes(p) ? [i] : []);
    const offset = args.offset ?? 0;
    return { report: {
      total: affected.size, unmapped: indexes(unmapped), problems: lab.problems.length,
      nextOffset: offset + 100 < affected.size ? offset + 100 : null,
      cases: rows.filter(({ item }) => affected.has(item.id)).slice(offset, offset + 100)
        .map(({ item, caseId }) => ({ caseId, indexes: indexes(affected.get(item.id)!) })),
    } };
  }
  if (kind === "coverage") {
    if (args.row && !args.file) return { error: "Specify a file when filtering by row." };
    const filtered = rows.filter(({ item }) => (!args.file || item.scenario === args.file || item.suites.includes(args.file))
      && (!args.row || item.row === args.row));
    const offset = args.offset ?? 0;
    const totals: Record<string, number> = {};
    for (const { item } of filtered) totals[item.state] = (totals[item.state] ?? 0) + 1;
    return { report: {
      total: filtered.length, totals, problems: lab.problems.length,
      nextOffset: offset + 100 < filtered.length ? offset + 100 : null,
      cases: filtered.slice(offset, offset + 100).map(({ caseId, item }) => ({
        caseId, kind: item.target.kind, state: item.state,
        passed: number(item.evidence.passed), checks: number(item.evidence.total),
      })),
    } };
  }
  const row = rows.find((r) => r.caseId === args.caseId);
  if (!row) return { error: "Unknown case. Refresh Lab coverage for this session." };
  if (kind === "repair") {
    const { item } = row;
    const module = lab.catalog?.find((m) => m.file === item.scenario);
    if (!module || !item.last?.attempt?.id || !("repair" in diagnose(item))) {
      return { error: "No safe service repair for this case. Check the current diagnosis." };
    }
    return { report: { dir: lab.dir, file: module.file, revision: module.revision, row: item.row, attempt: item.last.attempt.id } };
  }
  if (kind === "diagnose") return { report: diagnose(row.item) };
  return { report: kind === "audit" ? audit(row.item) : compare(row.item) };
}

export async function respondToReport(request: ReportRequest) {
  if (!/^lab-report-[a-f0-9]{64}$/.test(request.reply)) return;
  let response;
  try {
    if (request.kind === "repository") response = repository(request.args);
    else {
      const lab = await invoke<Lab | null>("lab_read");
      const rules = request.kind === "impact"
        ? (await invoke<{ lab?: { impact?: Record<string, string[]> } }>("get_config")).lab?.impact
        : undefined;
      response = lab ? labReport(lab, await invoke<Sample[]>("lab_history", { dir: lab.dir }), request, rules)
        : { error: "Configure the Lab folder first." };
    }
  } catch {
    response = { error: "Cannot load Lab evidence. Inspect the catalog and history locally." };
  }
  await emit(request.reply, response);
}
