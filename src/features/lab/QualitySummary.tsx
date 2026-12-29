import { ArrowUpRight, CheckCircle2, CircleAlert, CircleDashed } from "lucide-react";
import type { Section } from "./LabWorkspace";
import { ExceptionBadge, RunStatus } from "./LabPieces";
import { counted } from "./summary";
import { scopeName, campaignResult, releaseChecks, triggered } from "./ReleaseReport";
import { Button } from "../../components/ui/Button";
import { approvedVariants, type Inventory, type matrix, type Requirement } from "./androidPlan";
import type { CatalogModule } from "./catalog";
import type { Destination, Sample } from "./coverage";
import { campaigns, coverageGaps, explain, readiness, stability } from "./quality";
import type { LabRun } from "./types";

interface Props {
  onPage?: (page: Section) => void;
  historyOnly?: boolean;
  historyUnavailable?: boolean;
  rows: ReturnType<typeof matrix>;
  catalog: CatalogModule[];
  inventory: Inventory;
  history: Sample[];
  onOpen?: (target: Destination) => void;
  review?: (items: Requirement[]) => void;
}

export function Diagnostic({ run, expected }: { run: LabRun; expected?: boolean }) {
  const reason = explain(run);
  if (!reason) return null;
  return (
    <div className="w-full break-words text-[12px]">
      <p className="flex flex-wrap items-baseline gap-x-2">
        <strong className="font-medium">{reason.layer}</strong>
        {reason.evidence}
        {reason.missing > 0 && <ExceptionBadge>{counted(reason.missing, "missing check")}</ExceptionBadge>}
      </p>
      {!expected && (
        <p className="mt-1 text-muted">
          {reason.cause} {reason.step && "Step " + reason.step + " · "}
          {reason.confidence} confidence
        </p>
      )}
    </div>
  );
}

function Trend({ samples }: { samples: Sample[] }) {
  const stats = stability(samples);
  const delta = (n: number | null) => (n == null ? "—" : (n > 0 ? "+" : "") + n + "%");
  return (
    <p className="text-muted">
      {samples[0].row} · {stats.passed} passed
      {stats.failed > 0 && " · " + stats.failed + " failed"}
      {stats.blocked > 0 && " · " + stats.blocked + " blocked"}
      {stats.unstable && " · Unstable"}
      {stats.passed > 0 && (
        <>
          {" "}
          · P50 {stats.p50} ms · P95 {stats.p95} ms
        </>
      )}
      {stats.timeChange != null && (
        <>
          {" "}
          · Late vs early · duration {delta(stats.timeChange)} · RSS {delta(stats.memoryChange)} · CPU {delta(stats.cpuChange)}
        </>
      )}
    </p>
  );
}

export function QualitySummary({ rows, catalog, inventory, history, onOpen, review, onPage, historyOnly, historyUnavailable }: Props) {
  const gaps = coverageGaps(catalog, inventory.requirements, inventory.proposals);
  const core = rows.filter((r) => !r.probe);
  const open = core.filter((r) => r.status !== "passed");
  const verified = core.length - open.length;
  const unmapped = core.filter((r) => !r.linked.length).length;
  const high = open.filter((r) => r.priority === "high" || r.status === "failed").length;
  const batches = campaigns(history);
  const variants = approvedVariants(catalog, inventory);
  const latest = batches.find((b) => b.mode !== "probes" && b.mode !== "quarantine");
  const checks = releaseChecks(rows);
  const faults = rows.filter((r) => r.probe);
  const probeScore = releaseChecks(faults);
  const status = readiness({
    high: high + checks.missed + checks.wrongLayer,
    verified,
    total: core.length,
    unlinked: gaps.unlinked.length + gaps.missing.length,
    overBudget: latest?.entries.some((s) => s.overBudget),
    incomplete: historyUnavailable || checks.inconclusive > 0 || (!!latest && (!latest.complete || latest.blocked > 0)),
  });
  const links = gaps.unlinked.flatMap((ref, i): Requirement[] => {
    const [file, id] = ref.split("#");
    const module = catalog.find((m) => m.file === file);
    const scenario = module?.scenarios.find((s) => s.id === id);
    if (!scenario || file.startsWith("catalog/plan-")) return [];
    let key = "case-" + (i + 1);
    while (rows.some((r) => r.id.toLowerCase() === key)) key += "-a";
    return [{ id: key, title: scenario.name, priority: "normal", cases: [ref] }];
  });
  const openCase = (id: string, scenario?: string) => onOpen?.({ kind: "catalog", id, scenario });
  const gapLabels = [
    unmapped && counted(unmapped, "requirement") + " without cases",
    gaps.unlinked.length && counted(gaps.unlinked.length, "unlinked case"),
    gaps.unused && counted(gaps.unused, "unused action"),
    gaps.unreachable && counted(gaps.unreachable, "unreachable action"),
    gaps.transitions && counted(gaps.transitions, "missing transition"),
  ].filter(Boolean);
  const affected = core.filter((r) => r.impacted).length;
  const issues = [
    [high, "high risk"],
    [checks.missed, "missed"],
    [checks.wrongLayer, "wrong layer"],
    [checks.inconclusive, "inconclusive"],
  ] as const;
  const changes =
    latest &&
    [
      ["regression", "regression"],
      ["reopened", "reopened"],
      ["fixed", "fixed"],
    ].flatMap(([change, label]) => {
      const n = latest.entries.filter((s) => s.change === change).length;
      return n ? [change === "regression" ? counted(n, label) : n + " " + label] : [];
    });
  const StatusIcon = status === "Verified" ? CheckCircle2 : status === "At risk" ? CircleAlert : CircleDashed;
  const meters = [
    { key: "requirements", title: "Requirements verified", pass: verified, total: core.length },
    {
      key: "coverage",
      title: "Clean cases passed",
      pass: checks.clean,
      total: new Set(core.flatMap((r) => r.linked.map((l) => l.item.id))).size,
    },
    {
      key: "runs",
      title: "Faults detected",
      pass: checks.detected,
      total: probeScore.detected + probeScore.missed + probeScore.wrongLayer + probeScore.inconclusive,
    },
  ] as const;
  return (
    <section aria-label="Quality overview" className="space-y-4">
      {!historyOnly && (
        <>
          <div className="flex flex-wrap items-center gap-3">
            <h3
              className={
                "flex items-center gap-2 text-base font-semibold " +
                (status === "Verified" ? "text-txt" : status === "At risk" ? "text-danger" : "text-warn")
              }
              role="status"
            >
              <StatusIcon size={18} className={status === "Verified" ? "text-ok" : ""} />
              {status}
            </h3>
            {issues.map(
              ([n, label]) =>
                n > 0 && (
                  <ExceptionBadge key={label} danger={label !== "inconclusive"}>
                    {n} {label}
                  </ExceptionBadge>
                ),
            )}
            {affected > 0 && <span className="text-muted">{affected} affected</span>}
          </div>
          <div className="divide-y divide-line border-y border-line empty:hidden">
            {meters
              .filter((meter) => meter.total > 0)
              .map(({ key, title, pass, total }) => (
                <button
                  type="button"
                  key={key}
                  disabled={!onPage}
                  onClick={() => onPage?.(key)}
                  className="focus-ring flex w-full items-center gap-4 px-1 py-3 text-left enabled:hover:bg-surface-2"
                >
                  <span className="w-40 shrink-0 font-medium">{title}</span>
                  <span className="flex h-2 min-w-0 flex-1 gap-[3px]" aria-hidden="true">
                    {Array.from({ length: Math.min(total || 1, 36) }, (_, i) => (
                      <span
                        key={i}
                        className={
                          "min-w-0 flex-1 rounded-sm " +
                          ((i + 1) * total <= pass * Math.min(total, 36) && total ? (key === "runs" ? "bg-accent" : "bg-ok") : "bg-line")
                        }
                      />
                    ))}
                  </span>
                  <strong className="min-w-16 text-right text-[15px] tabular-nums">
                    {pass}/{total}
                  </strong>
                  {onPage && <ArrowUpRight size={14} className="text-muted" />}
                </button>
              ))}
          </div>
          {!core.length && onPage && <Button onClick={() => onPage("requirements")}>Link your first requirement</Button>}
          {open.length > 0 && (
            <section>
              <header className="flex items-center justify-between">
                <h4 className="font-semibold">Review first</h4>
                {onPage && <Button onClick={() => onPage("requirements")}>View all</Button>}
              </header>
              {open.slice(0, 5).map((r) => (
                <div key={r.id} className="flex flex-wrap items-center justify-between gap-2 border-b border-line py-2">
                  <span className="min-w-0 flex-1 break-words">{r.title}</span>
                  <RunStatus status={r.status} />
                </div>
              ))}
            </section>
          )}
          {gapLabels.length > 0 && (
            <details>
              <summary className="focus-ring cursor-pointer">
                Coverage gaps <span className="ml-2 text-muted">{gapLabels.join(" · ")}</span>
              </summary>
              <p className="my-2 text-muted">
                {gaps.linked}/{gaps.total} cases linked. Excludes probes and unapproved drafts.
              </p>
              {links.length > 0 && (
                <Button disabled={!review} onClick={() => review?.(links)}>
                  Review {counted(links.length, "suggested link")}
                </Button>
              )}
              {gaps.unlinked.map((ref) => (
                <p key={ref}>
                  <Button variant="ghost" onClick={() => openCase(ref.split("#")[0], ref.split("#")[1])}>
                    {ref}
                  </Button>
                </p>
              ))}
              {gaps.missing.map((m, i) => (
                <p key={i}>
                  <Button variant="ghost" onClick={() => openCase(m.file)}>
                    {m.kind} · {m.name}
                  </Button>
                </p>
              ))}
            </details>
          )}
          {latest && (
            <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
              <span className="font-medium">Latest regression</span>
              <span>{campaignResult(latest)}</span>
              {changes?.length ? <span>{changes.join(" · ")}</span> : null}
              <span className="ml-auto text-[12px] text-muted">{new Date(latest.at).toLocaleString()}</span>
            </div>
          )}
        </>
      )}
      {(historyOnly || batches.length > 0) && (
        <details open={historyOnly}>
          <summary className="focus-ring cursor-pointer font-medium">Campaign history{!historyOnly && " (" + batches.length + ")"}</summary>
          {batches.map((b) => {
            const probes = b.mode === "probes";
            const groups = new Map<string, Sample[]>();
            for (const s of b.entries) {
              const key = JSON.stringify([s.scenario, s.row, s.profile]);
              groups.set(key, [...(groups.get(key) ?? []), s]);
            }
            return (
              <details key={b.id} className="mt-1 border-t border-line py-2">
                <summary className="focus-ring cursor-pointer">
                  <span className="inline-block min-w-44 text-muted">{new Date(b.at).toLocaleString()}</span>
                  <span className="mr-4 inline-block min-w-36 font-medium">{scopeName(b.mode)}</span>
                  {campaignResult(b)}
                </summary>
                {!probes && [...groups].map(([key, samples]) => samples.length > 1 && <Trend key={key} samples={samples} />)}
                {b.entries.map((s) => (
                  <p key={s.campaign.slot} className="mt-2 break-words pl-5 text-[12px] text-muted">
                    Round {s.campaign.round} ·{" "}
                    {variants.get(s.scenario)?.scenario === s.row && catalog.some((m) => m.file === s.scenario && m.revision === s.revision)
                      ? variants.get(s.scenario)?.title
                      : (catalog.find((m) => m.file === s.scenario)?.name ?? s.scenario) + " · " + s.row}
                    {s.buildNumber && " · Build " + s.buildNumber} ·{" "}
                    {probes && triggered(s)
                      ? "Detected"
                      : s.blocked
                        ? "blocked"
                        : s.ok
                          ? probes
                            ? "No failure detected"
                            : "passed"
                          : "failed"}{" "}
                    {s.failureLayer}
                    {probes && s.blocked && " · excluded from comparison"}
                    {s.overBudget && " · Over budget"}
                    {!s.blocked && !probes && !["stable", "first"].includes(s.change) && " · " + s.change}
                  </p>
                ))}
              </details>
            );
          })}
        </details>
      )}
    </section>
  );
}

export interface Exploration {
  stop: string;
  screens: {
    filled?: number;
    back?: boolean;
    tap?: boolean;
    small: number;
    unnamed: number;
    lowContrast: number;
    unfocusable: number;
    screen: number;
    buttons: number;
    forms: number;
    protected: number;
    unexplored: number;
    requests: number;
    errors: number;
    rows: number | null;
    enqueued: number;
  }[];
}

export function ExplorationMap({ graph }: { graph: Exploration }) {
  return (
    <div className="space-y-1" aria-live="polite">
      <p>
        {graph.screens.length} observations · {graph.stop}
      </p>
      {graph.screens.map((s, i) => (
        <div key={i} className="rounded-md bg-surface-2 p-2">
          <strong>
            {i ? "→ " : ""}Screen {s.screen}
          </strong>{" "}
          · {s.buttons} buttons · {s.forms} fields · {s.protected} protected · {s.unexplored} unexplored at this step
          {s.filled && " · " + s.filled + " filled"}
          {s.back ? " · Back" : s.tap ? " · Tap" : ""}
          <p className="text-muted">
            HTTP {s.requests} · {s.errors} errors · SQLite rows {s.rows ?? "—"} · Enqueued {s.enqueued}
          </p>
        </div>
      ))}
    </div>
  );
}
