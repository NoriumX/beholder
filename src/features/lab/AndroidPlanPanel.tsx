import { useEffect, useImperativeHandle, useRef, useState, type Ref } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Button } from "../../components/ui/Button";
import { Select } from "../../components/ui/Select";
import { Input } from "../../components/ui/Input";
import { invoke } from "../../lib/tauri";
import { labBusy, labQueryKey } from "../../queries/lab";
import { ArrowUpRight, CircleCheck, Plus, Pencil, Play, Search, ShieldMinus } from "lucide-react";
import { changeImpact } from "./coverage";
import { RequirementEditor } from "./RequirementEditor";
import { scopeName, scopes, ReportPanel, progressLabel, probeVerdict, observedProbe } from "./ReleaseReport";
import type { Section } from "./LabWorkspace";
import { useLabInventory } from "./useLabInventory";
import { ExceptionBadge, RunStatus } from "./LabPieces";
import { activeRuns, counted } from "./summary";
import { BusinessChecks } from "./BusinessCanvas";
import { cpu, memory, time } from "./CoverageCanvas";
import {
  compareBuilds,
  EvidenceError,
  exercises,
  matrix,
  planCases,
  probeCases,
  runPlan,
  soak,
  suggest,
  type Attempt,
  type Inventory,
  type Requirement,
  type Scope,
} from "./androidPlan";
import { AuditSummary, DefectRegister, Rules } from "./AuditSummary";
import { evidenceIdeas, formFields, selectMatrix, type Audit } from "./assurance";
import { Diagnostic, ExplorationMap, QualitySummary } from "./QualitySummary";
import { faultSuggestions } from "./quality";
import type { CoverageCase, Destination, Sample } from "./coverage";
import type { Lab } from "./types";

interface Props {
  resetRegression?: Ref<() => void>;
  page?: Section;
  onPage?: (section: Section) => void;
  onBusy?: (busy: boolean) => void;
  onCompose?: (id: string) => void;
  onModule?: () => void;
  historyUnavailable?: boolean;
  impact?: Record<string, string[]>;
  lab: Lab;
  cases: CoverageCase[];
  history: Sample[];
  affected: Map<string, string[]>;
  onOpen: (target: Destination) => void;
}

type Rows = ReturnType<typeof matrix>;

export function RunReport({
  attempts,
  names,
  title,
  probe,
  detected,
  total,
}: {
  attempts: Attempt[];
  names: Map<string, string>;
  title: string;
  probe?: boolean;
  detected?: boolean;
  total: number;
}) {
  if (!attempts.length) return null;
  if (probe) {
    return (
      <p role="status" className="flex flex-wrap items-center gap-3 font-medium">
        {detected ? "Expected fault detected" : title + " · " + attempts.length + "/" + total + " attempted"}
      </p>
    );
  }
  const passed = attempts.filter((a) => a.state === "passed").length;
  const failed = attempts.filter((a) => a.state === "failed").length;
  const blocked = attempts.length - failed - passed;
  const groups = new Map<string, Attempt[]>();
  for (const a of attempts) {
    const key = a.file + "#" + a.scenario;
    groups.set(key, [...(groups.get(key) ?? []), a]);
  }
  return (
    <details className="flex-1 py-1">
      <summary className="focus-ring cursor-pointer space-x-3 font-medium">
        <span>{title}</span>
        <span>
          {passed}/{attempts.length} passed
        </span>
        {failed > 0 && <ExceptionBadge danger>{failed} failed</ExceptionBadge>}
        {blocked > 0 && <ExceptionBadge>{blocked} blocked</ExceptionBadge>}
      </summary>
      {[...groups].map(([key, list]) => {
        const stats = soak(
          list.filter((a) => a.state === "passed").map((a) => a.ms),
          list.filter((a) => a.state === "failed").length,
          list.filter((a) => a.state === "blocked").length,
        );
        return (
          <div key={key} className="mt-2 flex flex-wrap justify-between gap-1">
            <span className="break-words">{names.get(key) ?? "Scenario"}</span>
            <span>
              {stats.passed}/{list.length} passed
              {stats.failed > 0 && " · " + stats.failed + " failed"}
              {stats.blocked > 0 && " · " + stats.blocked + " blocked"}
              {stats.unstable && " · Unstable"}
              {stats.passed > 0 && " · P50 " + time(stats.p50) + " · P95 " + time(stats.p95)}
            </span>
          </div>
        );
      })}
    </details>
  );
}

export function AndroidPlan({
  resetRegression,
  lab,
  cases,
  history,
  affected,
  onOpen,
  page,
  onPage,
  onBusy,
  onCompose,
  onModule,
  historyUnavailable,
  impact,
}: Props) {
  const client = useQueryClient();
  const query = useLabInventory(lab.dir);
  const [runScope, setScope] = useState<Scope>("all");
  const [requirementScope, setRequirementScope] = useState<Scope>("all");
  const [defectScope, setDefectScope] = useState<Scope>("failed");
  const scope = page === "defects" ? defectScope : page === "requirements" ? requirementScope : runScope;
  const [changes, setChanges] = useState("");
  const [batch, setBatch] = useState({ key: "", title: "", probe: false });
  const [completed, setCompleted] = useState(0);
  const [cancelled, setCancelled] = useState(false);
  const [rounds, setRounds] = useState(1);
  const [searches, setSearches] = useState<Record<string, string>>({});
  const search = searches[page ?? "runs"] ?? "";
  const setSearch = (text: string) => setSearches({ ...searches, [page ?? "runs"]: text });
  const [editor, setEditor] = useState<{ items: Requirement[]; spec: Inventory }>();
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<{ page?: Section; message: string; evidence?: boolean }>();
  const error = failure?.page === page ? failure?.message : undefined;
  const setError = (message: string, origin = page) => setFailure(message ? { page: origin, message } : undefined);
  const [copied, setCopied] = useState(false);
  const [attempts, setAttempts] = useState<Attempt[]>([]);
  const [total, setTotal] = useState(0);
  const [maxMs, setMaxMs] = useState("");
  const [exploration, setExploration] = useState<Audit>();
  const [width, setWidth] = useState(0);
  const [seconds, setSeconds] = useState(0);
  const [retries, setRetries] = useState(0);
  const [holdEditor, setHoldEditor] = useState({ ref: "", reason: "" });
  const [target, setTarget] = useState("");
  const [seed, setSeed] = useState("");
  const controller = useRef<AbortController | null>(null);
  useEffect(() => () => controller.current?.abort(), []);
  const host = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (host.current?.parentElement) host.current.parentElement.scrollTop = 0;
  }, [page]);
  useImperativeHandle(resetRegression, () => () => {
    setScope("all");
    setSearches((current) => ({ ...current, runs: "" }));
    setRounds(1);
    setRetries(0);
    setError("");
    if (host.current?.parentElement) host.current.parentElement.scrollTop = 0;
  });
  const live = labBusy(lab);
  useEffect(() => {
    if (!pending || live || controller.current) return;
    const timer = setInterval(() => void client.invalidateQueries({ queryKey: labQueryKey, exact: true }), 1000);
    return () => clearInterval(timer);
  }, [pending, live, client]);
  const inventory = query.data;
  const standalone = page == null;
  const overview = standalone || page === "overview";
  const requirements = standalone || page === "requirements";
  const scenarios = standalone || page === "scenarios" || page === "generate";
  const runs = standalone || page === "runs";
  const defects = page === "defects";
  const reports = page === "reports";
  const review = (items: Requirement[]) => setEditor({ items, spec: inventory! });
  if (!overview && !requirements && !scenarios && !runs && !defects && !reports && !editor) return null;
  if (query.error)
    return (
      <p role="alert" className="text-danger">
        {String(query.error)}
      </p>
    );
  if (!inventory) return <p role="status">Reading requirements…</p>;
  const busy = pending || labBusy(lab) || activeRuns(lab).length > 0;
  const change = changeImpact(cases, changes, impact);
  const rows = matrix(lab, cases, inventory, changes.trim() ? change.affected : affected);
  const names = new Map(
    rows.flatMap((r) =>
      r.linked.map((l) => [l.draft.file + "#" + l.draft.scenario, r.title + (r.linked.length > 1 ? " · " + l.draft.profile : "")] as const),
    ),
  );
  const core = rows.filter((r) => !r.probe);
  const selected = rows.filter(
    (r) =>
      (r.id + " " + r.title).toLowerCase().includes(search.trim().toLowerCase()) &&
      !!r.probe === (scope === "probes") &&
      (scope !== "high" || r.priority === "high") &&
      (scope !== "affected" || r.impacted) &&
      (scope !== "quarantine" || r.linked.some((l) => l.hold)) &&
      (scope !== "changed" || r.status !== "passed" || r.impacted) &&
      (scope !== "failed" || r.status === "failed") &&
      (scope !== "unstable" || r.linked.some((l) => l.item.timing?.mixed)),
  );
  const list = planCases(selected, scope);
  const profileCount = new Set(list.map((d) => d.profile)).size;
  const stress = scope === "stability";
  const filterKey = JSON.stringify([scope, search, rounds, changes, retries, maxMs, inventory.revision]);
  const showBatch = !!controller.current || batch.key === filterKey;
  const drafts = planCases(core, "all").filter((d) => !lab.catalog?.find((m) => m.file === d.file)?.fresh_install?.exercise);
  const explore = drafts.find((d) => d.file + "#" + d.scenario === target) ?? drafts[0];
  const base = lab.catalog?.find((m) => m.file === explore?.file);
  const profiles = base && explore ? selectMatrix(lab.catalog ?? [], explore.scenario, base) : [];
  const devices = drafts.filter((d) => d.scenario === explore?.scenario && profiles.some((m) => m.file === d.file));
  const mayRetry = !["quarantine", "probes", "stability"].includes(scope);
  const proposals = selected.filter((r) => r.status === "proposed");
  const probes = probeCases(inventory);
  const seeds =
    lab.catalog?.flatMap(
      (m) =>
        m.regressions?.flatMap((id) => {
          if (m.file.startsWith("catalog/plan-") || probes.has(m.file + "#" + id)) return [];
          const additions = [
            ...faultSuggestions(m.file + "#" + id, inventory.variations ?? [], inventory.requirements),
            ...suggest(m, id, inventory.requirements),
          ];
          const evidence = evidenceIdeas(m, id, inventory.variations ?? [], inventory.requirements);
          return additions.length || formFields(m, id).inputs.length
            ? [
                {
                  name: m.name + " · " + (m.scenarios.find((s) => s.id === id)?.name ?? id),
                  ref: m.file + "#" + id,
                  additions,
                  evidence,
                  module: m,
                  id,
                },
              ]
            : [];
        }) ?? [],
    ) ?? [];
  const source = seeds.find((s) => s.ref === seed) ?? seeds.find((s) => s.additions.some((r) => r.generate?.fixture)) ?? seeds[0];
  const modules = lab.catalog?.filter((m) => !m.file.startsWith("catalog/plan-")) ?? [];
  const commonScenario =
    modules.length > 1 && modules.every((m) => m.scenarios.length === 1 && m.scenarios[0].name === modules[0].scenarios[0].name);
  const refresh = () => void client.invalidateQueries({ queryKey: labQueryKey });
  async function perform(action: () => Promise<void>) {
    setPending(true);
    onBusy?.(true);
    setError("");
    const origin = controller.current && page ? "runs" : page;
    try {
      await action();
    } catch (e) {
      setFailure({ page: origin, message: e instanceof Error ? e.message : String(e), evidence: e instanceof EvidenceError });
    } finally {
      setPending(false);
      onBusy?.(false);
      refresh();
    }
  }
  function approve(batch: Rows) {
    void perform(async () => {
      for (const r of batch) {
        await invoke("lab_requirements", {
          dir: lab.dir,
          revision: inventory!.revision,
          approve: r.id,
          proposalRevision: r.proposal!.revision,
        });
      }
    });
  }
  function run(batch: typeof list, count: number, mode: Scope = scope) {
    const control = new AbortController();
    controller.current = control;
    setCopied(false);
    setTotal(batch.length * count);
    setCompleted(0);
    setCancelled(false);
    const targetScope = mode === "matrix" ? "all" : mode;
    const key =
      page && page !== "runs" ? JSON.stringify([targetScope, search, count, changes, retries, maxMs, inventory!.revision]) : filterKey;
    setBatch({ key, probe: mode === "probes", title: scopeName(mode) });
    if (page && page !== "runs") {
      setScope(mode === "matrix" ? "all" : mode);
      setSearches({ ...searches, runs: search });
      setRounds(count);
      onPage?.("runs");
    }
    setAttempts([]);
    void perform(async () => {
      try {
        await invoke("reload_routes");
        await runPlan(
          lab.dir,
          inventory!.revision,
          batch,
          count,
          control.signal,
          (data) => {
            setAttempts(data);
            refresh();
          },
          {
            advanced: setCompleted,
            mode: mode === "stability" && count === 1 ? "all" : mode,
            retries: mayRetry && !["matrix", "quarantine", "probes", "stability"].includes(mode) ? retries : 0,
            maxMs: mode === "stability" && count > 1 && maxMs ? Number(maxMs) : undefined,
          },
        );
      } finally {
        controller.current = null;
      }
    });
  }
  const current = activeRuns(lab);
  const detected = runs && showBatch && batch.probe && observedProbe(selected, attempts, total);
  const showOverview = (target: Section) => {
    if (target === "runs") {
      setScope("probes");
      setRounds(1);
      setSearches({ ...searches, runs: "" });
      setError("");
    }
    if (target === "requirements") {
      setRequirementScope("all");
      setSearches({ ...searches, requirements: "" });
    }
    onPage?.(target);
  };
  return (
    <div ref={host} className="space-y-4">
      {editor && (
        <RequirementEditor
          lab={lab}
          inventory={editor.spec}
          initial={editor.items}
          busy={busy}
          onClose={() => setEditor(undefined)}
          onSave={async (items) => {
            setPending(true);
            try {
              await invoke("lab_requirements", { dir: lab.dir, revision: editor.spec.revision, requirements: items });
              await client.invalidateQueries({ queryKey: labQueryKey });
              setEditor(undefined);
              if (page === "generate" || page === "scenarios") {
                setRequirementScope(editor.items.every((i) => i.probe) ? "probes" : "all");
                setSearches({ ...searches, requirements: "" });
                onPage?.("requirements");
              }
            } finally {
              setPending(false);
            }
          }}
        />
      )}
      {error && !(detected && failure?.evidence) && (
        <p role="alert" className="break-words rounded-lg bg-danger/10 p-3 text-danger">
          {error}
        </p>
      )}
      {overview && (
        <QualitySummary
          rows={rows}
          catalog={lab.catalog ?? []}
          inventory={inventory}
          history={history}
          onOpen={onOpen}
          historyUnavailable={historyUnavailable}
          onPage={onPage ? showOverview : undefined}
          review={busy || editor ? undefined : review}
        />
      )}
      {defects && (
        <DefectRegister
          history={history}
          rows={rows}
          expanded
          onReview={(file, id) => onOpen({ kind: "catalog", id: file, scenario: id })}
        />
      )}
      {reports && (
        <>
          <ReportPanel history={history} dir={lab.dir} />
          <QualitySummary
            rows={rows}
            catalog={lab.catalog ?? []}
            inventory={inventory}
            history={history}
            historyUnavailable={historyUnavailable}
            onOpen={onOpen}
            historyOnly
          />
        </>
      )}
      {requirements && (
        <div className="flex flex-wrap items-center gap-2">
          <p className="mr-auto tabular-nums">
            {core.filter((r) => r.status === "passed").length} of {core.length} verified
          </p>
          <Button icon={Plus} disabled={busy || !!editor} onClick={() => review([{ id: "", title: "", priority: "normal", cases: [] }])}>
            Add requirement
          </Button>
        </div>
      )}
      {scenarios && page !== "generate" && explore && (
        <details className="space-y-2 border-b border-line pb-3">
          <summary className="focus-ring cursor-pointer font-medium">Explore APK</summary>
          <p className="text-muted">Only approved paths and numeric fields. Protected controls stay untouched.</p>
          <div className="flex items-center gap-2">
            <Select
              aria-label="Exploration draft"
              value={explore.file + "#" + explore.scenario}
              disabled={busy}
              onChange={(e) => {
                setTarget(e.target.value);
                setExploration(undefined);
              }}
            >
              {drafts.map((d) => (
                <option key={d.file + "#" + d.scenario} value={d.file + "#" + d.scenario}>
                  {lab.catalog?.find((m) => m.file === d.file)?.name} · {d.scenario}
                </option>
              ))}
            </Select>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <label>
              Display
              <Select
                aria-label="Display"
                value={width}
                disabled={busy}
                onChange={(e) => {
                  setWidth(Number(e.target.value));
                  setExploration(undefined);
                }}
              >
                <option value={0}>Profile default</option>
                <option value={720}>720 × 1280</option>
                <option value={1080}>1080 × 1920</option>
              </Select>
            </label>
            <label>
              In-process stress
              <Select aria-label="In-process stress" value={seconds} disabled={busy} onChange={(e) => setSeconds(Number(e.target.value))}>
                {[0, 1, 30, 60, 120].map((n) => (
                  <option key={n} value={n * 60}>
                    {n ? n + " min" : "Off"}
                  </option>
                ))}
              </Select>
            </label>
            {["Explore APK", "Capture reference"].map((label, index) => (
              <Button
                key={label}
                disabled={busy || !!editor || (!!index && seconds > 0)}
                onClick={() =>
                  void perform(async () => {
                    setExploration(undefined);
                    await invoke("reload_routes");
                    setExploration(
                      await invoke<Audit>("lab_explore_apk", {
                        dir: lab.dir,
                        planRevision: inventory.revision,
                        width,
                        seconds,
                        reference: index === 1,
                        file: explore.file,
                        scenario: explore.scenario,
                        revision: explore.revision,
                      }),
                    );
                  })
                }
              >
                {label}
              </Button>
            ))}
            {devices.length > 1 && (
              <Button disabled={busy || !!editor} onClick={() => run(devices, 1, "matrix")}>
                Run matrix · {devices.length} profiles
              </Button>
            )}
          </div>
          {exploration && (
            <>
              <ExplorationMap graph={exploration} />
              <AuditSummary graph={exploration} />
            </>
          )}
        </details>
      )}
      {(standalone || page === "generate") && source && (
        <section className="space-y-3">
          <div className="flex flex-wrap items-end gap-3">
            <div className="min-w-48 flex-1">
              <Select label="Source case" value={source.ref} onChange={(e) => setSeed(e.target.value)}>
                {seeds.map((s) => (
                  <option key={s.ref} value={s.ref}>
                    {s.name}
                  </option>
                ))}
              </Select>
            </div>
            {source.additions.length > 0 && (
              <Button variant="primary" disabled={busy} onClick={() => review(source.additions)}>
                Review {counted(source.additions.length, "suggestion")}
              </Button>
            )}
          </div>
          {source.additions.length > 0 && (
            <ul aria-label="Suggested scenarios" className="divide-y divide-line border-y border-line">
              {source.additions.map((suggestion) => (
                <li key={suggestion.id} className="flex flex-wrap items-baseline gap-2 py-3">
                  <span className="min-w-32 flex-1 break-words font-medium">
                    {suggestion.generate?.exercise ? exercises[suggestion.generate.exercise] : suggestion.title}
                  </span>
                  {suggestion.probe && (
                    <span className="text-[12px] text-muted">Fault probe{suggestion.expected && " · " + suggestion.expected}</span>
                  )}
                </li>
              ))}
            </ul>
          )}
          {source.evidence.length > 0 && (
            <Button disabled={busy} onClick={() => review(source.evidence)}>
              Review {counted(source.evidence.length, "evidence-based case")}
            </Button>
          )}
          <Rules key={source.ref} module={source.module} id={source.id} spec={inventory} disabled={busy} review={review} />
        </section>
      )}
      {page === "generate" && !source && (
        <p className="rounded-lg border border-dashed border-line p-4 text-muted">
          Choose a clean install with pinned services and draft checks.
        </p>
      )}
      {scenarios && !standalone && (page !== "generate" || !source) && (
        <section>
          <header className="mb-2 flex items-center justify-between">
            <h3 className="font-semibold">Action catalog</h3>
            <Button icon={Plus} onClick={onModule} disabled={busy}>
              New module
            </Button>
          </header>
          {commonScenario && <p className="mb-3 text-[12px] text-muted">{modules[0].scenarios[0].name}</p>}
          {modules.map((m) => (
            <div key={m.file} className="flex flex-wrap items-center gap-2 border-t border-line py-3">
              <button
                type="button"
                className="focus-ring mr-auto min-w-32 flex-1 break-words text-left hover:text-accent"
                title={counted(m.actions?.length ?? 0, "action") + " · " + counted(m.scenarios.length, "scenario")}
                disabled={busy}
                onClick={() => onOpen({ kind: "catalog", id: m.file })}
              >
                <span className="inline-flex max-w-full items-center gap-1 font-medium">
                  <span className="min-w-0">{m.name}</span>
                  <ArrowUpRight size={13} className="shrink-0 text-muted" />
                </span>
                {!commonScenario && m.scenarios.length > 0 && (
                  <span className="mt-0.5 block break-words text-[12px] text-muted">
                    {m.scenarios.length === 1 ? m.scenarios[0].name : counted(m.scenarios.length, "scenario")}
                  </span>
                )}
              </button>
              <Button
                icon={Plus}
                className="shadow-none"
                disabled={busy}
                aria-label={"New scenario in " + m.name}
                onClick={() => onCompose?.(m.file)}
              >
                New scenario
              </Button>
            </div>
          ))}
        </section>
      )}
      {runs && !standalone && (
        <div className="space-y-3">
          {!onPage &&
            current.map((job, i) => (
              <p key={job.runId ?? i} role="status" className="flex flex-wrap items-center gap-3">
                <span className="font-medium">{names.get(job.catalog + "#" + job.row) ?? job.row}</span>
                {job.profile} · {job.serial ?? job.device ?? "Preparing device"} · {job.phase ?? "Running"}
              </p>
            ))}
          {controller.current && total > 1 && (
            <progress
              className="block h-1.5 w-full overflow-hidden rounded-full accent-accent [&::-webkit-progress-bar]:bg-surface-2 [&::-webkit-progress-value]:bg-accent"
              aria-label="Completed installations"
              value={completed}
              max={total}
            />
          )}
          {!list.length && !rows.length && (
            <p className="text-muted">Add a requirement and link a guarded scenario to start a regression.</p>
          )}
          {!controller.current && (
            <div className="flex flex-wrap items-start justify-between gap-2 text-[12px]">
              <span className="text-muted">
                {list.length} selected · {counted(profileCount, "profile")}
              </span>
              <details open={scope === "affected"} className="max-w-full open:w-full">
                <summary className="focus-ring cursor-pointer text-muted">
                  Change impact{changes.trim() && " (" + rows.filter((r) => r.impacted).length + " affected)"}
                </summary>
                <textarea
                  className="focus-ring mt-2 w-full rounded-lg bg-surface-2 p-2 font-mono"
                  aria-label="Changed files"
                  placeholder="Paste relative paths, one per line"
                  disabled={pending}
                  rows={3}
                  maxLength={32768}
                  value={changes}
                  onChange={(e) => setChanges(e.target.value)}
                />
                {!!change.unmapped.length && <p className="text-warn">{change.unmapped.length} paths have no case mapping.</p>}
              </details>
            </div>
          )}
        </div>
      )}
      {(requirements || runs || defects) && (
        <>
          {runs && controller.current ? (
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-[12px] text-muted">Leaving Lab cancels remaining cases.</span>
              <Button
                disabled={cancelled}
                onClick={() => {
                  controller.current?.abort();
                  setCancelled(true);
                }}
              >
                Cancel remaining · {progressLabel(completed, total, attempts.length)}
              </Button>
            </div>
          ) : (
            <div className="flex flex-wrap items-center gap-2">
              <div className="w-44">
                <Select
                  aria-label={defects ? "Defect cases" : page === "requirements" ? "Requirement scope" : "Regression scope"}
                  value={scope}
                  disabled={pending}
                  onChange={(e) => {
                    setError("");
                    const next = e.target.value as Scope;
                    if (defects) setDefectScope(next);
                    else if (page === "requirements") setRequirementScope(next);
                    else {
                      setScope(next);
                      setRounds(next === "stability" ? 2 : 1);
                    }
                  }}
                >
                  {Object.entries(scopes)
                    .filter(
                      ([id]) =>
                        runs || (defects ? ["failed", "unstable", "quarantine", "all"] : ["all", "probes", "high", "changed"]).includes(id),
                    )
                    .map(([value, title]) => (
                      <option key={value} value={value}>
                        {value === "all" && !runs ? "All requirements" : title}
                      </option>
                    ))}
                </Select>
              </div>
              <div className="min-w-32 flex-1">
                <Input
                  type="search"
                  trailingIcon={Search}
                  aria-label="Filter requirements"
                  placeholder="Find a requirement"
                  value={search}
                  onChange={(e) => {
                    setError("");
                    setSearch(e.target.value);
                  }}
                  disabled={pending}
                />
              </div>
              {runs && (
                <>
                  <label className="flex items-center gap-2">
                    Rounds
                    <input
                      className="focus-ring w-14 rounded-md bg-surface-2 p-1.5"
                      type="number"
                      min={stress ? 2 : 1}
                      max={stress ? 100 : 20}
                      value={rounds}
                      disabled={busy}
                      onChange={(e) => setRounds(Number(e.target.value))}
                    />
                  </label>
                  {mayRetry && (
                    <label className="flex items-center gap-2">
                      Retries
                      <select
                        aria-label="Retries"
                        className="rounded-md bg-surface-2 p-1.5"
                        value={retries}
                        disabled={busy}
                        onChange={(e) => setRetries(Number(e.target.value))}
                      >
                        {[0, 1, 2].map((n) => (
                          <option key={n}>{n}</option>
                        ))}
                      </select>
                    </label>
                  )}
                  {stress && (
                    <label className="flex items-center gap-2">
                      Budget per run (ms)
                      <input
                        className="focus-ring w-24 rounded-md bg-surface-2 p-1.5"
                        type="number"
                        min={1}
                        value={maxMs}
                        placeholder="Optional"
                        disabled={busy}
                        onChange={(e) => setMaxMs(e.target.value)}
                      />
                    </label>
                  )}
                  <Button
                    variant="primary"
                    disabled={
                      busy ||
                      !!editor ||
                      !list.length ||
                      rounds < (stress ? 2 : 1) ||
                      rounds > (stress ? 100 : 20) ||
                      !Number.isInteger(rounds) ||
                      (stress && !!maxMs && (!Number.isSafeInteger(Number(maxMs)) || Number(maxMs) < 1))
                    }
                    icon={Play}
                    onClick={() => run(list, rounds)}
                  >
                    Run {counted(list.length * rounds, scope === "probes" ? "fault probe" : "clean install")}
                  </Button>
                </>
              )}
              {proposals.length > 0 && (
                <Button disabled={busy || !!editor} onClick={() => approve(proposals)}>
                  Approve {proposals.length} {proposals.length === 1 ? "variant" : "variants"}
                </Button>
              )}
            </div>
          )}
          {cancelled && runs && (
            <p role="status" className="text-warn">
              Remaining cases cancelled. Check the active device separately.
            </p>
          )}
          {runs && (
            <>
              {showBatch && attempts.length > 0 && (
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <RunReport attempts={attempts} names={names} title={batch.title} probe={batch.probe} detected={detected} total={total} />
                  {detected && failure?.evidence && <span className="mr-auto text-[12px] text-muted">Excluded from comparison</span>}
                  {!pending && (
                    <Button
                      onClick={() => {
                        const keys = new Map<string, number>();
                        const report = attempts.map(({ file, scenario, state, ms, layers }) => {
                          const key = file + "#" + scenario;
                          if (!keys.has(key)) keys.set(key, keys.size + 1);
                          return { case: keys.get(key), state, ms, layers };
                        });
                        void navigator.clipboard.writeText(JSON.stringify({ scheduled: total, attempts: report }, null, 2)).then(
                          () => setCopied(true),
                          (e) => setError(String(e)),
                        );
                      }}
                    >
                      {copied ? "Copied" : "Copy anonymous report"}
                    </Button>
                  )}
                </div>
              )}
            </>
          )}
          {!selected.length && (!defects || search || scope !== "failed") && <p className="py-4 text-muted">No matching requirements.</p>}
          <div className={selected.length ? "divide-y divide-line border-t border-line" : undefined}>
            {selected.map((r) => {
              const seed = lab.catalog?.find((m) => m.file === r.generate?.from.split("#")[0]);
              const variant = r.linked.find((l) => !r.cases.includes(l.item.scenario + "#" + l.item.row));
              const candidate = lab.catalog?.find((m) => m.file === variant?.item.scenario);
              const comparison = r.generate?.apk && seed && candidate && variant ? compareBuilds(seed, candidate, variant.item.row) : null;
              const single = r.linked.length === 1;
              const probeResult = (link: Rows[number]["linked"][number]) =>
                r.probe && ["passed", "failed", "blocked"].includes(link.status) ? probeVerdict(link, r.expected) : undefined;
              const verdict = (single && r.status === r.linked[0].status && probeResult(r.linked[0])) || r.status;
              const showAdvice = verdict === "running" ? standalone : !["passed", "failed", "Fault detected", "Fault missed", "Wrong layer", "quarantined"].includes(verdict);
              const recipe =
                r.generate &&
                [
                  r.generate.exercise,
                  ...Object.entries(r.generate.values ?? {}).map(([k, v]) => k + " " + v),
                  r.generate.retryPath && "Retry GET " + r.generate.retryPath + " after 503",
                  r.generate.apk,
                ]
                  .filter(Boolean)
                  .join(" · ");
              return (
                <article key={r.id} className="py-3">
                  <div className="flex flex-wrap items-center gap-2">
                    <h4 className="min-w-32 flex-1 break-words font-medium" title={r.id + " · " + r.priority + " priority"}>
                      {r.title}
                    </h4>
                    {r.impacted && <span className="text-[12px] text-muted">Affected</span>}
                    {(single || verdict !== "running") &&
                      !(detected && selected.length === 1 && verdict === "Fault detected") &&
                      (!r.probe || single || !r.linked.length || !["passed", "failed", "blocked"].includes(r.status)) &&
                      (verdict === "passed" ? (
                        <CircleCheck role="img" aria-label="Passed" size={15} className="text-ok" />
                      ) : (
                        <RunStatus status={verdict} />
                      ))}
                    {requirements && (
                      <Button
                        size="icon"
                        icon={Pencil}
                        title="Edit requirement"
                        disabled={busy || !!editor}
                        aria-label={"Edit " + r.title}
                        onClick={() => review([r])}
                      />
                    )}
                    {r.status === "proposed" && (
                      <Button disabled={busy || !!editor} aria-label={"Approve " + r.title} onClick={() => approve([r])}>
                        Approve
                      </Button>
                    )}
                  </div>
                  {showAdvice && <p className="mt-1 break-words text-[12px] text-muted">{r.advice}</p>}
                  {r.probe && verdict !== "Fault detected" && (
                    <p className="mt-1 text-[12px] text-muted">Expected fault in {r.expected ?? "any layer"}</p>
                  )}
                  {r.status === "proposed" && (
                    <p className="mt-1 break-words text-[12px] text-muted">
                      {[seed?.name ?? "Source unavailable", recipe].filter(Boolean).join(" · ")}
                    </p>
                  )}
                  {r.generate?.apk &&
                    verdict !== "Fault detected" &&
                    variant?.status !== "running" &&
                    !cases.some((item) => item.state === "running" && item.scenario + "#" + item.row === r.generate?.from) && (
                      <p className="mt-1">
                        {comparison
                          ? "Build A → B · " +
                            comparison.outcome +
                            (comparison.change === null
                              ? " · Timing excluded after failure"
                              : " · " + time(comparison.from) + " → " + time(comparison.to) + " (" + comparison.change + "%)")
                          : "Two different verified builds under matching conditions required."}
                      </p>
                    )}
                  {r.linked.map((link) => {
                    const { item, status, eligible, draft, hold } = link;
                    const evidence = status !== "stale" && status !== "running" ? item.evidence.run : undefined;
                    const probe = probeResult(link);
                    const timing = item.timing;
                    return (
                      <div key={item.id} className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1">
                        <button
                          type="button"
                          className="focus-ring mr-auto flex min-w-32 flex-1 items-center gap-1 text-left text-[12px] text-muted hover:text-accent"
                          disabled={pending}
                          title={[r.id, seed?.name, recipe].filter(Boolean).join(" · ")}
                          onClick={() => onOpen(item.target)}
                        >
                          <span className="break-words">
                            {draft.profile ?? item.group}
                            {item.name !== r.title && " · " + item.name}
                          </span>
                          <ArrowUpRight size={12} className="shrink-0" />
                        </button>
                        {!single && (probe || status !== "passed") && <RunStatus status={probe ?? status} />}
                        {evidence && (timing || evidence.resources) && (
                          <details className="text-[12px] tabular-nums text-muted">
                            <summary
                              className="focus-ring cursor-pointer"
                              aria-label={"Performance for " + r.title + " · " + (draft.profile ?? item.name)}
                            >
                              {time(evidence.durationMs)}
                              {(timing?.change ?? 0) >= 20 && <span className="ml-1 text-warn">+{timing?.change}%</span>}
                            </summary>
                            {timing && (
                              <p>
                                P50 {time(timing.p50)} · P95 {time(timing.p95)} · {timing.count} {timing.count === 1 ? "pass" : "passes"}
                              </p>
                            )}
                            {evidence.resources && (
                              <p>
                                CPU {cpu(evidence.resources.cpuPercent)} · RSS {memory(evidence.resources.peakRssBytes)}
                              </p>
                            )}
                          </details>
                        )}
                        {evidence && <BusinessChecks key={evidence.startedAt} name={r.title} run={evidence} probe={probe} compact />}
                        {eligible && !r.probe && (standalone || !requirements) && (
                          <div className="flex flex-wrap items-center gap-2">
                            {!hold && holdEditor.ref !== item.id ? (
                              <Button
                                size="icon"
                                icon={ShieldMinus}
                                disabled={busy || !!editor}
                                title="Quarantine"
                                aria-label={"Quarantine " + r.title + " · " + (draft.profile ?? item.name)}
                                onClick={() => setHoldEditor({ ref: item.id, reason: "" })}
                              />
                            ) : (
                              <>
                                {!hold && (
                                  <Input
                                    aria-label="Quarantine reason"
                                    placeholder="Reason"
                                    value={holdEditor.reason}
                                    onChange={(e) => setHoldEditor({ ...holdEditor, reason: e.target.value })}
                                  />
                                )}
                                <Button
                                  disabled={busy || !!editor || (!hold && !holdEditor.reason.trim())}
                                  onClick={() =>
                                    void perform(async () => {
                                      const ref = draft.file + "#" + draft.scenario;
                                      const quarantine = (inventory.quarantine ?? []).filter((h) => h.ref !== ref);
                                      if (!hold) quarantine.push({ ref, revision: draft.revision, reason: holdEditor.reason.trim() });
                                      await invoke("lab_requirements", { dir: lab.dir, revision: inventory.revision, quarantine });
                                      setHoldEditor({ ref: "", reason: "" });
                                    })
                                  }
                                >
                                  {hold ? "Release quarantine" : "Confirm quarantine"}
                                </Button>
                              </>
                            )}
                          </div>
                        )}
                        {(runs || defects) &&
                          (eligible ? (
                            <Button
                              icon={Play}
                              size="sm"
                              aria-label={"Run " + r.title + (single ? "" : " · " + (draft.profile ?? item.name))}
                              disabled={busy || !!editor}
                              onClick={() => run([draft], 1, hold ? "quarantine" : scope === "quarantine" ? "all" : scope)}
                            >
                              Run
                            </Button>
                          ) : (
                            <span>Manual only</span>
                          ))}
                        {hold && <span className="w-full break-words text-[12px] text-muted">{hold.reason}</span>}
                        {evidence && <Diagnostic run={evidence} expected={probe === "Fault detected"} />}
                      </div>
                    );
                  })}
                </article>
              );
            })}
          </div>
        </>
      )}
    </div>
  );
}
