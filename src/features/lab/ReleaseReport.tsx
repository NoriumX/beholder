import { useState } from "react";
import { Download, FolderOpen } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Select } from "../../components/ui/Select";
import { invoke } from "../../lib/tauri";
import { matrix, probeCases, type Attempt, type Inventory } from "./androidPlan";
import type { Lab } from "./types";
import { score } from "./assurance";
import type { CoverageCase, Sample } from "./coverage";
import { campaigns, explain } from "./quality";
import { counted } from "./summary";
import { ExceptionBadge } from "./LabPieces";

export function probeVerdict(link: ReturnType<typeof matrix>[number]["linked"][number], expected?: string, layers?: string[]) {
  if (link.status === "passed") return "Fault missed";
  const layer = link.item.last && explain(link.item.last)?.layer;
  if (link.status !== "failed" || !layer || (layers && !layers.includes(layer)) || layer === "Setup" || layer === "Step")
    return "Inconclusive";
  return expected && expected !== layer ? "Wrong layer" : "Fault detected";
}

export function probeResults(lab: Lab, cases: CoverageCase[], inventory?: Inventory) {
  const results = new Map<string, string>();
  if (!inventory) return results;
  for (const ref of probeCases(inventory)) results.set(ref, "stale");
  if (!results.size) return results;
  for (const row of matrix(lab, cases, inventory, new Map())) {
    if (!row.probe) continue;
    for (const link of row.linked) {
      const ref = link.item.scenario + "#" + link.item.row;
      const result = ["passed", "failed", "blocked"].includes(link.status) ? probeVerdict(link, row.expected) : link.status;
      if (result !== "Fault detected" || results.get(ref) !== "Wrong layer") results.set(ref, result);
    }
  }
  return results;
}

export function observedProbe(rows: ReturnType<typeof matrix>, attempts: Attempt[], total: number) {
  if (total !== 1 || attempts.length !== 1 || attempts[0].state !== "failed") return false;
  const [attempt] = attempts;
  return rows.some(
    (r) =>
      r.probe &&
      r.linked.some(
        (l) =>
          (!attempt.id || l.item.last?.attempt?.id === attempt.id) &&
          l.draft.file === attempt.file &&
          l.draft.scenario === attempt.scenario &&
          probeVerdict(l, r.expected, attempt.layers) === "Fault detected",
      ),
  );
}

export function releaseChecks(rows: ReturnType<typeof matrix>) {
  const seen = new Set<string>();
  return score(
    rows.flatMap((r) => {
      if (!r.linked.length) return [{ probe: !!r.probe, status: "missing" }];
      return r.linked.flatMap((l) => {
        const key = JSON.stringify([!!r.probe, l.item.id]);
        if (seen.has(key)) return [];
        seen.add(key);
        const incomplete = r.probe && probeVerdict(l, r.expected) === "Inconclusive";
        return [
          {
            probe: !!r.probe,
            expected: r.expected,
            observed: l.item.last ? explain(l.item.last)?.layer : undefined,
            status: incomplete ? "blocked" : l.status,
          },
        ];
      });
    }),
  );
}

export function progressLabel(done: number, total: number, attempts: number) {
  const retries = attempts - done;
  return done + "/" + total + (retries > 0 ? " · " + retries + (retries === 1 ? " retry" : " retries") : "");
}

type Batch = ReturnType<typeof campaigns>[number];
type Entry = Batch["entries"][number];
export function triggered(s: Entry) {
  return !s.ok && !!s.failureLayer && ["UI", "HTTP", "SQL", "SQLite", "Events", "Queue", "Recovery"].includes(s.failureLayer);
}

function outcome(s: Entry) {
  if (s.campaign.mode === "probes" && triggered(s)) return "triggered";
  if (s.blocked) return "blocked";
  if (s.campaign.mode === "probes") return s.ok ? "missed" : "blocked";
  return s.ok ? "passed" : "failed";
}

export function campaignCsv(history: Sample[]) {
  const ids = new Map<string, number>();
  const lines = ["campaign,case,round,scope,outcome,build,duration_ms,layer,slot"];
  for (const [i, batch] of campaigns(history).reverse().entries()) {
    if (!["all", "affected", "failed", "high", "unstable", "probes", "stability", "changed", "quarantine", "matrix"].includes(batch.mode))
      continue;
    for (const s of batch.entries) {
      const layer = triggered(s) ? s.failureLayer : "none";
      const id = JSON.stringify([s.scenario, s.row]);
      if (!ids.has(id)) ids.set(id, ids.size + 1);
      lines.push(
        [
          i + 1,
          ids.get(id),
          s.campaign.round,
          batch.mode,
          outcome(s),
          s.buildNumber ?? 0,
          s.scenarioMs ?? s.ms,
          layer,
          s.campaign.slot,
        ].join(","),
      );
    }
  }
  return lines.join("\r\n") + "\r\n";
}

export function campaignResult(b: Batch) {
  const probe = b.mode === "probes";
  const detected = b.entries.filter(triggered).length;
  const missed = b.entries.filter((s) => s.ok && !s.blocked).length;
  return [
    probe ? detected + " detected" : b.passed + "/" + b.total + " passed",
    probe && missed && missed + " missed",
    !probe && b.failed && b.failed + " failed",
    b.blocked && b.blocked + (probe ? " excluded from comparison" : " blocked"),
    !b.complete && b.entries.length + "/" + b.total + " attempted",
    b.entries.some((s) => s.overBudget) && "Budget exceeded",
  ]
    .filter(Boolean)
    .join(" · ");
}

export const scopes = {
  all: "Full regression",
  high: "High priority",
  affected: "Affected",
  failed: "Failed only",
  unstable: "Unstable",
  changed: "Changed or unverified",
  quarantine: "Quarantine",
  stability: "Stability",
  probes: "Fault probes",
};

export function scopeName(mode: string) {
  if (mode === "all") return "Regression";
  if (mode === "matrix") return "Profile matrix";
  return Object.prototype.hasOwnProperty.call(scopes, mode) ? scopes[mode as keyof typeof scopes] : mode;
}

function label(b: Batch) {
  return new Date(b.at).toLocaleString() + " · " + scopeName(b.mode) + " · " + counted(b.entries.length, "attempt");
}

function comparison(current: Batch, previous: Batch) {
  const unique = (batch: Batch) => {
    const byCase = new Map<string, Entry | null>();
    for (const s of batch.entries) {
      const key = JSON.stringify([s.scenario, s.row, s.conditions, s.revision, s.campaign.round]);
      byCase.set(key, s.blocked || byCase.has(key) ? null : s);
    }
    return byCase;
  };
  const baseline = unique(previous);
  const matches = [...unique(current)].flatMap(([key, s]) => {
    const before = baseline.get(key);
    return before && s ? [{ before, s }] : [];
  });
  if (!matches.length) return <p className="text-muted">No comparable cases. Match the scenario, revision, profile and conditions.</p>;
  const regressions = matches.filter(({ s, before }) => !s.ok && before.ok).length;
  const fixed = matches.filter(({ s, before }) => s.ok && !before.ok).length;
  const slower = matches.filter(
    ({ s, before }) => s.ok && before.ok && s.scenarioMs != null && before.scenarioMs != null && s.scenarioMs > before.scenarioMs,
  );
  return (
    <div className="space-y-2">
      <p className="flex flex-wrap items-center gap-3">
        {counted(matches.length, "matched case")}
        {regressions > 0 && <ExceptionBadge danger>{counted(regressions, "regression")}</ExceptionBadge>}
        {fixed > 0 && <span>{fixed} fixed</span>}
        {slower.length > 0 && <span>{slower.length} slower</span>}
      </p>
      {matches.map(({ s, before }, i) => (
        <div key={i} className="flex flex-wrap justify-between gap-2 border-t border-line py-2">
          <span>
            Case {i + 1} · Round {s.campaign.round}
          </span>
          <span>{outcome(before) === outcome(s) ? outcome(s) : outcome(before) + " → " + outcome(s)}</span>
          <span>
            {before.scenarioMs ?? "—"} → {s.scenarioMs ?? "—"} ms
          </span>
        </div>
      ))}
    </div>
  );
}

export function ReportPanel({ history, dir }: { history: Sample[]; dir?: string }) {
  const batches = campaigns(history);
  const clean = batches.filter((b) => b.mode !== "probes" && b.mode !== "quarantine" && b.complete);
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const latest = clean.find((b) => b.id === to) ?? clean[0];
  const earlier = clean.filter((b) => b.at < latest.at);
  const baseline = earlier.find((b) => b.id === from) ?? earlier[0];
  const [saved, setSaved] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function save() {
    setBusy(true);
    setSaved("");
    setError("");
    try {
      setSaved(await invoke<string>("lab_export_report", { dir, csv: campaignCsv(history) }));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h3 className="font-medium">{counted(batches.length, "campaign")}</h3>
        <Button
          icon={Download}
          title="Save anonymous measurements in the Lab folder"
          onClick={() => void save()}
          disabled={busy || !dir || !batches.length}
        >
          Export CSV
        </Button>
      </div>
      {saved && (
        <div role="status" className="flex flex-wrap items-center gap-2">
          <span className="break-all">Saved {saved}</span>
          <Button icon={FolderOpen} onClick={() => void invoke("lab_open", { path: "" }).catch((e) => setError(String(e)))}>
            Show folder
          </Button>
        </div>
      )}
      {error && (
        <p role="alert" className="text-danger">
          {error}
        </p>
      )}
      {batches.length > 0 && (
        <div className="space-y-1">
          <div className="flex gap-1" aria-label="Campaign outcomes, oldest first">
            {batches
              .slice(0, 20)
              .reverse()
              .map((b) => {
                const probe = b.mode === "probes";
                const missed = probe && b.entries.some((s) => s.ok && !s.blocked);
                const issue = !b.complete || (probe ? !b.entries.every(triggered) : b.blocked > 0);
                const color = missed || (!probe && b.failed) ? "bg-danger" : issue ? "bg-warn" : probe ? "bg-accent" : "bg-ok";
                const text = label(b) + " · " + campaignResult(b);
                return (
                  <span className={"h-2 min-w-1 flex-1 rounded-sm " + color} title={text} key={b.id}>
                    <span className="sr-only">{text}</span>
                  </span>
                );
              })}
          </div>
          <div className="flex items-center justify-between text-[11px] text-muted">
            <span>{batches.length > 20 ? "Last 20" : "Oldest"}</span>
            {batches.some((b) => b.mode === "probes") && (
              <span className="flex items-center gap-1.5">
                <span className="size-2 rounded-sm bg-accent" />
                Fault probes
              </span>
            )}
            <span>Latest</span>
          </div>
        </div>
      )}
      <h3 className="font-semibold">Compare campaigns</h3>
      {latest && earlier.length ? (
        <>
          <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,260px),1fr))] gap-3">
            <Select label="Baseline" value={baseline.id} onChange={(e) => setFrom(e.target.value)}>
              {earlier.map((b) => (
                <option key={b.id} value={b.id}>
                  {label(b)}
                </option>
              ))}
            </Select>
            <Select label="Candidate" value={latest.id} onChange={(e) => setTo(e.target.value)}>
              {clean
                .filter((b) => b.at > clean[clean.length - 1].at)
                .map((b) => (
                  <option key={b.id} value={b.id}>
                    {label(b)}
                  </option>
                ))}
            </Select>
          </div>
          {comparison(latest, baseline)}
        </>
      ) : (
        <p className="text-muted">Run two regressions to compare results.</p>
      )}
    </section>
  );
}
