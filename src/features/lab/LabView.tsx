import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import clsx from "clsx";
import { ChartNoAxesCombined, ChevronDown, ChevronRight, Copy, ExternalLink, FileText, FlaskConical, FolderOpen, Layers, LayoutDashboard, LogIn, Play, Plus, Search, Settings2, ShieldX, Square, Trash2, Wand2, Waypoints, Wrench } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Input } from "../../components/ui/Input";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { EmptyState } from "../../components/ui/primitives";
import { toast } from "../../components/ui/toast";
import { invoke, isTauri, pickFolder } from "../../lib/tauri";
import { qError } from "../../lib/query";
import { labQueryKey, stopTarget, useLab, useLabCommand, useRunLab, useStopLab } from "../../queries/lab";
import { useTraffic } from "../../store/traffic";
import { ConfirmDialog, NewEnvironmentDialog, NewSuiteDialog, NewTestDialog } from "./LabDialogs";
import { SuitePanel, suiteName, suiteSummary } from "./SuitePanel";
import { EnvironmentPanel } from "./EnvironmentPanel";
import { BeforeEachTest, RunInPicker } from "./BeforeEach";
import { ParallelCheckout } from "./ParallelCheckout";
import { PreviewButton } from "./PreviewCanvas";
import { RestoreButton } from "./RestoreCanvas";
import { ReplayTrace } from "./ReplayTrace";
import { RepositoryAudit } from "./RepositoryAudit";
import { CaseEditor } from "./CaseEditor";
import { LabOverview, type OverviewState, type OverviewTarget } from "./LabOverview";
import { CoveragePanel } from "./CoveragePanel";
import { RunAudit, RunBaseline } from "./RunBaseline";
import { LabSetup } from "./LabSetup";
import { useLabSession, useLabSetup, useRunEnvironment } from "./setupStore";
import { environmentTitle, missingSecrets, recordPrompt, scenarioName, suiteEnvironment, toRecipe } from "./environment";
import { RowsTable } from "./RowsTable";
import { ValuesPanel } from "./ValuesPanel";
import { StartingState, TestPlan } from "./TestPlan";
import { ProposalList } from "./ProposalList";
import { ScenarioAssistant } from "./ScenarioAssistant";
import { proposalBusy, proposalView, type Proposal } from "./proposals";
import { probeResults } from "./ReleaseReport";
import { coverage } from "./coverage";
import { approvedVariants } from "./androidPlan";
import type { CatalogModule } from "./catalog";
import { useLabInventory } from "./useLabInventory";
import { CatalogPanel } from "./CatalogPanel";
import { NewModule } from "./CatalogEditors";
import { resolveApk, useRemoteBuilds } from "./RunSettings";
import {
  counted,
  directTests,
  failedStep,
  failingRows,
  groupTests,
  testLabel,
  isBusyOn,
  isRunActive,
  pickRun,
  lastRunOf,
  matrixName,
  matchesTest,
  matrixStats,
  nextRowName,
  overallState,
  seconds,
  requestFailed,
  resultsIn,
  stepNumber,
  testName,
  visibleSteps,
  testState,
  valueSteps,
  variantValues,
  when,
  type RowState,
} from "./summary";
import type { Lab, LabEnvironment, LabMatrix, LabRow, LabRun, LabRunOptions, LabRunning, LabStep, LabSuite, LabTest } from "./types";

const STATE_DOT: Record<RowState, string> = {
  pass: "bg-ok",
  fail: "bg-danger",
  running: "bg-accent live-pulse",
  queued: "bg-muted",
  never: "bg-line",
};

type Selection = OverviewTarget | { kind: "overview" } | { kind: "environment"; id: string } | null;

type Dialog =
  | { kind: "newEnvironment" }
  | { kind: "newTest"; folder: string }
  | { kind: "newSuite" }
  | { kind: "confirm"; title: string; message: string; label: string; action: () => void }
  | null;

const fail = (fallback: string) => (e: unknown) => toast(qError(e) ?? fallback, "danger");

function stepText(step: LabStep): string {
  return step.kind === "echo" ? (step.message ?? "") : `${step.kind} ${step.target ?? ""}`.trim();
}

const navRow = "focus-ring flex min-h-8 w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-[13px] text-txt hover:bg-surface-2 aria-[current=page]:bg-surface-2 aria-[current=page]:font-medium [&>svg]:shrink-0 [&>svg]:text-muted aria-[current=page]:[&>svg]:text-accent";

function CatalogLinks({ modules, variants, selected, onOpen }: {
  modules: CatalogModule[];
  variants: ReturnType<typeof approvedVariants>;
  selected?: string;
  onOpen: (file: string) => void;
}) {
  const [filter, setFilter] = useState("");
  const activeLink = useRef<HTMLButtonElement>(null);
  const selectedGroup = selected && variants.get(selected)?.probe;
  useEffect(() => {
    activeLink.current?.scrollIntoView({ block: "nearest" });
  }, [selected, selectedGroup]);
  const needle = filter.trim().toLowerCase();
  const entries = modules.map((module) => {
    const variant = variants.get(module.file);
    return { module, name: variant?.title ?? module.name, variant };
  }).filter(({ module, name }) => !needle || [name, module.name, ...module.scenarios.map((s) => s.name)]
    .some((value) => value.toLowerCase().includes(needle)));
  const link = ({ module, name, variant }: (typeof entries)[number]) => (
    <button key={module.file} ref={selected === module.file ? activeLink : undefined} type="button" aria-current={selected === module.file ? "page" : undefined}
      className={clsx(navRow, variant && "pl-8")} onClick={() => onOpen(module.file)}
      title={[name, counted(module.actions.length, "action"), counted(module.scenarios.length, "scenario")].join(" · ")}>
      {!variant && <Waypoints size={15} />}
      <span className="min-w-0 flex-1 break-words leading-[18px]">{name}</span>
    </button>
  );
  return (
    <>
      {(variants.size > 0 || modules.length > 6 || filter) && (
        <div className="mb-1 px-1">
          <Input type="search" aria-label="Search catalog" placeholder="Search catalog" value={filter} trailingIcon={Search}
            onChange={(e) => setFilter(e.target.value)} />
        </div>
      )}
      {entries.filter((e) => !e.variant).map(link)}
      {(["Generated cases", "Fault probes"] as const).map((label, i) => {
        const group = entries.filter((e) => e.variant?.probe === (i === 1)).sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }));
        if (!group.length) return null;
        return (
          <details key={label} className="group" open={!!needle || group.some((e) => e.module.file === selected)}>
            <summary className={clsx(navRow, "cursor-pointer list-none [&::-webkit-details-marker]:hidden")}>
              <ChevronRight size={15} className="group-open:rotate-90" />
              {label}
              <span className="ml-auto text-[12px] tabular-nums text-muted">{group.length}</span>
            </summary>
            {group.map(link)}
          </details>
        );
      })}
      {needle && !entries.length && <p role="status" className="px-2.5 py-2 text-[12px] text-muted">No matches</p>}
    </>
  );
}

function SectionTitle({ children, onAdd, addLabel }: { children: string; onAdd?: () => void; addLabel?: string }) {
  return (
    <div className="mt-3 mb-1 flex items-center border-t border-line pt-2 pr-1 pl-2.5 first:mt-0">
      <h3 className="flex-1 text-[12px] font-semibold text-muted">{children}</h3>
      {onAdd && <Button size="icon" icon={Plus} aria-label={addLabel} title={addLabel} onClick={onAdd} />}
    </div>
  );
}

function Card({ title, hint, actions, children }: { title: string; hint?: string; actions?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section className="mb-4 rounded-[10px] bg-surface ring-1 ring-line">
      <header className="flex items-baseline gap-2 border-b border-line px-3.5 py-2.5">
        <h2 className="text-[13px] font-semibold">{title}</h2>
        {hint && <span className="min-w-0 flex-1 truncate text-[12px] text-muted">{hint}</span>}
        {actions && <span className="ml-auto flex shrink-0 gap-1">{actions}</span>}
      </header>
      {children}
    </section>
  );
}

function StepMark({ step }: { step: LabStep }) {
  if (step.status === "skip") return <span className="w-3 text-muted">–</span>;
  if (step.status !== "pass") return <span className="w-3 font-bold text-danger">✕</span>;
  return <span className={clsx("w-3 font-bold", step.shutdown ? "text-accent" : "text-ok")}>{step.shutdown ? "↺" : "✓"}</span>;
}

function StepList({ steps, failedIndex, marked }: { steps: LabStep[]; failedIndex?: number; marked: number[] }) {
  const shown = visibleSteps(steps);
  const list = useRef<HTMLOListElement>(null);
  const markedKey = marked.join();
  useEffect(() => {
    const item = list.current?.querySelector<HTMLElement>("[data-marked]");
    if (!markedKey || !item || !list.current) return;
    list.current.scrollTop = item.offsetTop - list.current.offsetTop;
    list.current.scrollIntoView({ block: "nearest" });
  }, [markedKey]);
  return (
    <ol ref={list} className="max-h-[360px] overflow-auto py-1.5">
      {shown.map((step, position) => (
        <li
          key={step.index}
          data-marked={marked.includes(step.index) || undefined}
          className={clsx(
            "flex flex-col px-3.5 py-1.5 text-[12px]",
            marked.includes(step.index) && "bg-accent/[0.12] shadow-[inset_2px_0_0_var(--accent)]",
            step.index === failedIndex && "bg-danger/[0.08]",
            step.status === "skip" && "opacity-55",
          )}
        >
          <span className="flex items-center gap-2.5">
            <span className="w-6 text-right font-mono text-[11px] text-muted">{position + 1}</span>
            <StepMark step={step} />
            {step.kind === "echo" ? (
              <span className="min-w-0 flex-1 truncate italic text-muted">{step.message}</span>
            ) : (
              <span className="min-w-0 flex-1 truncate">
                <span className="text-muted">{step.kind}</span> <span className="font-mono">{step.target}</span>
              </span>
            )}
            {step.durationMs != null && step.kind !== "echo" && <span className="font-mono text-[11px] text-muted">{seconds(step.durationMs)}</span>}
          </span>
          {(step.status === "fail" || step.status === "error") && step.reason && <span className="ml-[54px] mt-0.5 text-[11px] text-danger">{step.reason}</span>}
          {step.screens?.length ? (
            <span className="ml-[54px] mt-0.5 break-words text-[11px] text-accent">
              Screen signals · {step.screens.join(" → ")}
            </span>
          ) : null}
          {step.requests?.length ? (
            <span className="ml-[54px] mt-0.5 flex flex-col">
              {step.requests.slice(0, 6).map((r, i) => (
                <span key={i} className={clsx("truncate font-mono text-[11px]", requestFailed(r) ? "text-danger" : "text-muted")}>
                  {r}
                </span>
              ))}
              {step.requests.length > 6 && <span className="text-[11px] text-muted">and {step.requests.length - 6} more</span>}
            </span>
          ) : null}
        </li>
      ))}
    </ol>
  );
}

function FailureShot({ step, taken }: { step: LabStep | null; taken: number }) {
  const path = step?.artifacts?.screen;
  const shot = useQuery({
    queryKey: ["lab-artifact", path, taken],
    queryFn: () => invoke<string>("lab_artifact", { path }),
    enabled: Boolean(path),
    staleTime: Infinity,
    retry: 0,
  });
  if (!path || !shot.data) return null;
  return (
    <figure className="w-[150px] shrink-0">
      <img src={shot.data} alt={`The screen when step ${(step?.index ?? 0) + 1} failed`} className="w-full rounded-[8px] ring-1 ring-line" />
      <figcaption className="mt-1 text-center text-[11px] text-muted">Screen at the failure</figcaption>
    </figure>
  );
}

function FailureEvidence({ run }: { run: LabRun }) {
  const { screen = [], crashes = [] } = run.evidence ?? {};
  return [
    { name: "Crash", lines: crashes },
    { name: "Elements on the screen at the failure", lines: screen },
  ]
    .filter((part) => part.lines.length > 0)
    .map((part) => (
      <details key={part.name} className="border-t border-line text-[12px]">
        <summary className="focus-ring cursor-pointer px-3.5 py-2 text-muted">
          {part.name} ({part.lines.length})
        </summary>
        <pre className="max-h-[260px] overflow-auto px-3.5 pb-3 font-mono text-[11px]">{part.lines.join("\n")}</pre>
      </details>
    ));
}

function StepsCard({ title, last, empty, marked }: { title: string; last: LabRun | null; empty: string; marked: number[] }) {
  const broken = failedStep(last);
  return (
    <Card title={title} hint={last ? `last run ${when(last.startedAt)}` : "not run yet"}>
      {last && <RunAudit run={last} />}
      {last && <RunBaseline run={last} />}
      {last?.guard?.length ? (
        <div className="mx-3.5 mt-3 rounded-[8px] bg-warn/10 px-3 py-2 text-[12px] text-warn ring-1 ring-warn/30" role="alert">
          {last.guard.map((line) => (
            <div key={line} className="flex items-center gap-1.5 font-semibold">
              <ShieldX size={13} /> Blocked by Protection: <span className="font-mono">{line}</span>
            </div>
          ))}
          <div className="mt-0.5">These requests never left this Mac. Send them to a local route, or let blocked requests through in the environment.</div>
        </div>
      ) : null}
      {last?.steps?.length ? (
        <div className="flex gap-4 pr-3.5">
          <div className="min-w-0 flex-1">
            <StepList steps={last.steps} failedIndex={broken?.index} marked={marked} />
          </div>
          {broken && (
            <div className="py-3">
              <FailureShot step={broken} taken={last?.startedAt ?? 0} />
            </div>
          )}
        </div>
      ) : (
        <p className="px-3.5 py-3 text-[12px] text-muted">{empty}</p>
      )}
      {last && <FailureEvidence run={last} />}
    </Card>
  );
}

function ResultsBar({ states, names, onPick }: { states: RowState[]; names: string[]; onPick: (name: string) => void }) {
  return (
    <div className="flex h-2.5 gap-[3px]" role="list" aria-label="Result of each variant">
      {states.map((state, i) => (
        <button
          key={names[i]}
          type="button"
          role="listitem"
          title={`${names[i]}: ${state === "never" ? "not run" : state}`}
          onClick={() => onPick(names[i])}
          className={clsx("focus-ring flex-1 rounded-[3px] first:rounded-l-full last:rounded-r-full hover:brightness-125", STATE_DOT[state])}
        />
      ))}
    </div>
  );
}

function Verdict({ stats, last }: { stats: ReturnType<typeof matrixStats>; last: LabRun | null }) {
  const running = stats.states.filter((s) => s === "running" || s === "queued").length;
  const headline = running
    ? `Running, ${running} of ${stats.rows} variants left`
    : stats.never === stats.rows
      ? "Not run yet"
      : stats.failing
        ? `${stats.failing} of ${stats.rows} variants failing`
        : stats.never
          ? `${stats.passing} passing, ${stats.never} not run yet`
          : `All ${stats.rows} variants passing`;
  const tone = running ? "text-accent" : stats.failing ? "text-danger" : stats.never === stats.rows ? "text-muted" : stats.never ? "text-warn" : "text-ok";
  return (
    <div className="flex items-baseline gap-3">
      <span className={clsx("text-[15px] font-semibold", tone)}>{headline}</span>
      <span className="text-[12px] text-muted">
        {last ? `Last run ${when(last.startedAt)}${last.device ? ` on ${last.device}` : ""}` : ""}
        {stats.medianMs != null ? `, each takes about ${seconds(stats.medianMs)}` : ""}
      </span>
    </div>
  );
}

function RunLine({ running, many }: { running: LabRunning; many: boolean }) {
  const stop = useStopLab();
  const what = running.catalog ? running.row : running.matrix ? `${matrixName(running.matrix)}, variant ${running.row}${running.test ? `, ${testName(running.test)}` : ""}` : testName(running.test ?? running.row);
  const where = [running.profile, running.serial || running.device].filter(Boolean).join(" · ");
  const target = stopTarget(running);
  if (running.done) {
    if (!running.stopped && !running.error) return null;
    return (
      <div className="flex items-center gap-2 rounded-[10px] bg-surface px-3.5 py-2.5 text-[12px] ring-1 ring-line">
        <Square size={12} className={running.error ? "text-danger" : "text-muted"} />
        <span className="font-semibold">{running.stopped ? "Run stopped" : "Run failed"}</span>
        {(many || running.profile) && where && <span className="font-mono text-muted">{where}</span>}
        <span className="truncate text-muted">{what}</span>
      </div>
    );
  }
  const total = running.total ?? running.queue.length + 1;
  const position = (running.index ?? 0) + 1;
  return (
    <div className="flex items-center gap-3 rounded-[10px] bg-accent/[0.08] px-3.5 py-2.5 text-[12px] ring-1 ring-accent/40" role="status">
      <span className="h-2 w-2 rounded-full bg-accent live-pulse" aria-hidden="true" />
      {(many || running.profile) && where && <span className="font-mono font-semibold">{where}</span>}
      <span className="font-semibold">{running.phase ?? "Running"}</span>
      <span className="min-w-0 flex-1 truncate text-muted">
        {what}
        {total > 1 && ` (${position} of ${total})`}
        {running.step > 0 && `, step ${running.step}`}
        {running.target ? `: ${running.target}` : ""}
        {!many && !running.profile && where ? `, on ${where}` : ""}
      </span>
      <span className="font-mono text-muted">{seconds(Date.now() - running.startedAt)}</span>
      <Button variant="danger" icon={Square} aria-label={running.profile ? `Stop ${running.profile}` : undefined}
        disabled={!target || running.stopped || running.finishing || stop.isPending} onClick={() => target && stop.mutate(target, { onError: fail("Could not stop the run") })}>
        {running.stopped ? "Stopping" : "Stop"}
      </Button>
    </div>
  );
}

export function RunBar({ runs }: { runs: LabRunning[] }) {
  const stop = useStopLab();
  if (runs.length === 0) return null;
  const active = runs.filter(isRunActive).filter((r) => !r.stopped);
  return (
    <div className="mb-4 flex flex-col gap-2">
      {runs.map((run) => (
        <RunLine key={run.runId ?? run.serial ?? run.device ?? "default"} running={run} many={runs.length > 1} />
      ))}
      {active.length > 1 && (
        <div>
          <Button variant="danger" size="sm" icon={Square} disabled={stop.isPending} onClick={() => stop.mutate({}, { onError: fail("Could not stop the runs") })}>
            Stop all
          </Button>
        </div>
      )}
    </div>
  );
}

function remoteApk(options: LabRunOptions): LabRunOptions {
  return options.apk && /^https?:\/\//.test(options.apk) ? { apk: options.apk } : {};
}

function useStartRun(serial: string | null) {
  const run = useRunLab();
  const builds = useRemoteBuilds();
  const [downloading, setDownloading] = useState(false);
  const allowWrites = useLabSession((s) => s.allowWrites);
  const env = useRunEnvironment(useLab().data?.environments ?? []);
  async function start(target: { matrix?: string; matrices?: string[]; suite?: string; test?: string; rows: string[]; environment?: string | null }, options: LabRunOptions) {
    try {
      setDownloading(Boolean(options.apk && /^https?:\/\//.test(options.apk)));
      const apk = await resolveApk(options.apk, builds);
      setDownloading(false);
      await run.mutateAsync({ ...target, environment: target.environment ?? env?.file ?? "", serial, options: { ...options, apk }, allowWrites: allowWrites || undefined });
    } catch (e) {
      setDownloading(false);
      fail("Could not start the run")(e);
    }
  }
  return { start, pending: run.isPending || downloading, downloading };
}

function Header({
  title,
  subtitle,
  children,
}: {
  title: string;
  subtitle: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <div className="mb-4 flex flex-wrap items-start gap-x-4 gap-y-2">
      <div className="min-w-[180px] flex-1">
        <h1 className="truncate text-[22px] font-semibold tracking-tight">{title}</h1>
        <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-[12px] text-muted">{subtitle}</div>
      </div>
      <div className="ml-auto flex shrink-0 items-center gap-1.5">{children}</div>
    </div>
  );
}

function RecordCard({ dir, test, env }: { dir: string; test: string; env?: LabEnvironment }) {
  const prompt = recordPrompt(dir, test, env);
  return (
    <Card title="No steps yet" hint="record them once, then run them as often as you like">
      <div className="flex flex-col gap-2 px-3.5 py-3 text-[12px]">
        <p className="text-muted">
          Use Case editor for experimental tap plans. For this Argent test, start the emulator and ask your agent to record it:
        </p>
        <pre className="whitespace-pre-wrap rounded-[8px] bg-surface-2 px-3 py-2 font-mono text-[12px] text-txt ring-1 ring-line">{prompt}</pre>
        <div>
          <Button size="sm" icon={Copy} onClick={() => navigator.clipboard.writeText(prompt).then(() => toast("Prompt copied"))}>
            Copy prompt
          </Button>
        </div>
      </div>
    </Card>
  );
}

function useMakeValue(test: LabTest, matrix?: LabMatrix) {
  const makeValue = useLabCommand<{ test: string; literal: string; name: string }>("lab_make_value");
  const createMatrix = useLabCommand<{ name: string; test: string }, string>("lab_create_matrix");
  return (literal: string, name: string) =>
    makeValue
      .mutateAsync({ test: test.path, literal, name })
      .then(() => matrix?.file ?? createMatrix.mutateAsync({ name: scenarioName(test.path, []), test: test.path }))
      .catch(fail("Could not vary this text"));
}

function VariantsCard({ test, matrix, states, running, busy, selected, onSelect, onRun }: {
  test: LabTest;
  matrix?: LabMatrix;
  states: RowState[];
  running: LabRunning | null;
  busy: boolean;
  selected?: string;
  onSelect: (name: string) => void;
  onRun: (row: string) => void;
}) {
  const setRows = useLabCommand<{ file: string; rows: LabRow[] }>("lab_set_rows");
  const client = useQueryClient();
  const createMatrix = useLabCommand<{ name: string; test: string }, string>("lab_create_matrix");
  const rows = matrix?.rows ?? [];
  const write = (file: string, next: LabRow[]) => setRows.mutateAsync({ file, rows: next.map(({ name, vars }) => ({ name, vars, last: null })) });
  const save = (file: string, next: LabRow[]) => {
    void client.cancelQueries({ queryKey: labQueryKey, exact: true });
    client.setQueryData<Lab | null>(labQueryKey, (lab) => lab && { ...lab, matrices: lab.matrices.map((m) => (m.file === file ? { ...m, rows: next } : m)) });
    write(file, next).catch(fail("Could not save the variants"));
  };
  const first = [{ name: "default", vars: {}, last: null }];
  const addFirst = () => {
    const name = nextRowName(first);
    createMatrix
      .mutateAsync({ name: scenarioName(test.path, []), test: test.path })
      .then((file) => write(file, [...first, { name, vars: {}, last: null }]))
      .then(() => onSelect(name))
      .catch(fail("Could not add a variant"));
  };
  if (!matrix) {
    const varies = variantValues(test, []).length > 0;
    return (
      <Card title="Variants" hint="the same test, run with other values">
        <div className="flex items-center gap-3 px-3.5 py-3 text-[12px]">
          <span className="flex-1 text-muted">
            {varies ? "This test runs once, with its default values. Add a variant to also run it with others." : "To run this test with other values, choose Vary next to a fixed text in Values."}
          </span>
          {varies && (
            <Button size="sm" icon={Plus} onClick={addFirst}>
              Add variant
            </Button>
          )}
        </div>
      </Card>
    );
  }
  return (
    <Card title="Variants" hint={`${rows.length}, one run each; pick one to edit its values`}>
      <RowsTable rows={rows} test={test} states={states} running={running} selected={selected} busy={busy} onSelect={onSelect} onRun={onRun} onSave={(next) => save(matrix.file, next)} />
    </Card>
  );
}

function TestPanel({
  initialVariant,
  matrixFile,
  test,
  lab,
  env,
  suiteEnv,
  serial,
  openDialog,
  onDeleted,
  onEditEnvironment,
}: {
  initialVariant?: string;
  matrixFile?: string;
  test: LabTest;
  lab: Lab;
  env?: LabEnvironment;
  suiteEnv?: string;
  serial: string | null;
  openDialog: (d: Dialog) => void;
  onDeleted: () => void;
  onEditEnvironment: () => void;
}) {
  const { start: startRun, pending, downloading } = useStartRun(serial);
  const start = (target: Parameters<typeof startRun>[0], options: LabRunOptions) => startRun({ ...target, environment: suiteEnv }, options);
  const remove = useLabCommand<{ test: string }>("lab_delete_test");
  const removeMatrix = useLabCommand<{ file: string }>("lab_delete_matrix");
  const open = useLabCommand<{ path: string }>("lab_open");
  const matrix = lab.matrices.find((m) => matrixFile ? m.file === matrixFile : m.test === test.path);
  const running = pickRun(lab, matrix?.file, test.path);
  const rows = matrix?.rows ?? [];
  const [selected, setSelected] = useState<string | null>(initialVariant ?? null);
  const [value, setValue] = useState<string | null>(null);
  const make = useMakeValue(test, matrix);
  const stats = matrix ? matrixStats(matrix, running) : null;
  const busy = isBusyOn(lab, serial);
  const empty = test.steps === 0;
  const failing = stats ? rows.find((_, i) => stats.states[i] === "fail") : undefined;
  const retries = matrix ? failingRows(matrix, running) : [];
  const current = rows.find((r) => r.name === selected) ?? failing ?? rows.find((r) => r.last) ?? rows[0];
  const last = matrix ? (current?.last ?? null) : test.last;
  const picked = (test.values ?? []).find((v) => `${v.kind}:${v.name}` === value);
  const broken = failedStep(matrix ? (failing?.last ?? null) : test.last);
  const state = testState(test, running);
  const apk = env ? remoteApk(toRecipe(env)) : {};
  const app = env?.app ?? matrix?.app ?? test.app ?? undefined;
  const runAll = () => (matrix ? start({ matrix: matrix.file, rows: rows.map((r) => r.name) }, apk) : start({ test: test.path, rows: [test.path] }, env ? apk : { app }));
  const runLabel = downloading ? "Downloading app" : matrix && rows.length > 1 ? `Run ${rows.length} variants` : "Run test";

  return (
    <div className="anim-view-enter min-w-0 flex-1 overflow-auto px-6 py-5">
      <RunBar runs={lab.runs ?? []} />
      <Header
        title={testName(test.path).split("/").pop() ?? test.path}
        subtitle={
          <>
            {suiteEnv ? (
              <span className={clsx("shrink-0", !env && "text-danger")}>{env ? `Runs in ${environmentTitle(env)}, set by its suite` : `${suiteEnv} does not exist`}</span>
            ) : (
              <RunInPicker environments={lab.environments ?? []} value={env} />
            )}
            <span className="truncate">{serial ? `on ${serial}` : "no device connected"}{app ? ` · ${app}` : ""}</span>
          </>
        }
      >
        <Button icon={FileText} onClick={() => open.mutate({ path: test.path }, { onError: fail("Could not open the file") })}>
          Open test
        </Button>
        {matrix && (
          <Button icon={FileText} title="Variants and live value rules" onClick={() => open.mutate({ path: matrix.file }, { onError: fail("Could not open the file") })}>
            Open variants
          </Button>
        )}
        <Button
          variant="danger"
          icon={Trash2}
          disabled={busy}
          onClick={() =>
            openDialog({
              kind: "confirm",
              title: "Delete test",
              label: "Delete",
              message: matrix ? `Delete ${test.path} and its variants in ${matrix.file}? Past results under runs/ stay on disk.` : `Delete ${test.path}? The file is removed from disk.`,
              action: () =>
                (matrix ? removeMatrix.mutateAsync({ file: matrix.file }) : Promise.resolve())
                  .then(() => remove.mutateAsync({ test: test.path }))
                  .then(onDeleted)
                  .catch(fail("Could not delete the test")),
            })
          }
        >
          Delete
        </Button>
        <Button variant="primary" icon={Play} disabled={busy || pending || empty} title={empty ? "Record its steps first" : undefined} onClick={runAll}>
          {runLabel}
        </Button>
      </Header>

      {env && test.app && env.app !== test.app && (
        <p className="mb-4 rounded-lg bg-warn/10 px-3 py-2 text-[12px] text-warn" role="alert">
          This test launches {test.app}. The selected environment prepares {env.app}. Check Run in before starting.
        </p>
      )}
      <div className="mb-4 flex flex-col gap-2.5 rounded-[10px] bg-surface px-4 py-3.5 ring-1 ring-line">
        {stats && rows.length > 1 ? (
          <>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <Verdict stats={stats} last={lastRunOf(rows)} />
              {matrix && retries.length > 0 && !busy && (
                <Button size="sm" icon={Play} disabled={pending} onClick={() => start({ matrix: matrix.file, rows: retries }, apk)}>
                  Rerun {retries.length} failed
                </Button>
              )}
            </div>
            <ResultsBar states={stats.states} names={rows.map((r) => r.name)} onPick={setSelected} />
          </>
        ) : (
          <span className={clsx("text-[15px] font-semibold", { pass: "text-ok", fail: "text-danger", running: "text-accent", queued: "text-muted", never: "text-muted" }[stats ? stats.states[0] ?? "never" : state])}>
            {{ pass: "Passed", fail: "Failed", running: running?.phase ?? "Running", queued: "Queued", never: "Not run yet" }[stats ? stats.states[0] ?? "never" : state]}
            {last && <span className="ml-3 text-[12px] font-normal text-muted">Last run {when(last.startedAt)} in {seconds(last.durationMs)}</span>}
          </span>
        )}
        {broken && !busy && (
          <div className="flex items-center gap-3 rounded-[8px] bg-danger/[0.08] px-3 py-2 text-[12px]">
            <span className="min-w-0 flex-1 truncate">
              {failing && rows.length > 1 && <b className="font-semibold text-danger">{failing.name} </b>}
              <span className="text-muted">stopped at step {stepNumber((failing?.last ?? test.last)?.steps, broken.index)}: </span>
              <span className="font-mono">{stepText(broken)}</span>
              {broken.reason && <span className="block truncate text-[11px] text-muted">{broken.reason}</span>}
            </span>
            {failing && rows.length > 1 && current !== failing && (
              <Button size="sm" onClick={() => setSelected(failing.name)}>
                Show failure
              </Button>
            )}
          </div>
        )}
      </div>

      {running?.error && (running.environment ?? "") === (suiteEnv ?? env?.file ?? "") && (running.test === test.path || (matrix && running.matrix === matrix.file)) && <ErrorBox className="mb-4" message={running.error} />}

      {empty && <RecordCard dir={lab.dir} test={test.path} env={env} />}

      <StartingState test={test} variant={matrix?.prerequisite} clearData={env?.clear_data} />

      <BeforeEachTest env={env} onEdit={onEditEnvironment} />

      {Boolean(test.plan?.length) && (
        <details open={!last} className="group mb-4 rounded-[10px] bg-surface ring-1 ring-line">
          <summary className="focus-ring cursor-pointer px-3.5 py-2.5 text-[13px] font-semibold group-open:border-b group-open:border-line">
            Test plan
            <span className="ml-2 text-[12px] font-normal text-muted">Review steps before running</span>
          </summary>
          <TestPlan test={test} />
        </details>
      )}

      {!empty && Boolean(test.values?.length) && (
        <Card title={rows.length > 1 && current ? `Values · ${current.name}` : "Values"} hint={last ? "what this test uses; click one to see its steps" : "what this test uses; run it once to see the steps"}>
          <ValuesPanel test={test} row={current} last={last} selected={value} onSelect={setValue} onMakeValue={make} />
        </Card>
      )}

      {!empty && (matrix || Boolean(test.values?.length)) && (
        <VariantsCard
          test={test}
          matrix={matrix}
          states={stats?.states ?? []}
          running={running}
          busy={busy || pending}
          selected={current?.name}
          onSelect={setSelected}
          onRun={(row) => matrix && start({ matrix: matrix.file, rows: [row] }, apk)}
        />
      )}

      {(last || !test.plan?.length) && (
        <StepsCard title={matrix && rows.length > 1 && current ? `Steps · ${current.name}` : "Steps"} last={last} empty="Run the test to see its steps and the requests each one sent." marked={picked ? valueSteps(picked, last) : []} />
      )}
    </div>
  );
}

export function FolderCard({ dir, compact }: { dir?: string; compact?: boolean }) {
  const setDir = useLabCommand<{ dir: string }>("lab_set_dir");
  const open = useLabCommand<{ path: string }>("lab_open");
  async function choose() {
    const picked = await pickFolder();
    if (picked) setDir.mutate({ dir: picked }, { onError: fail("Could not use that folder") });
  }
  return (
    <div className="flex items-center gap-1">
      <button
        type="button"
        onClick={choose}
        title={dir ? `${dir}\nClick to choose another folder` : "Choose the lab folder"}
        className={clsx("focus-ring flex min-w-0 flex-1 items-center gap-2 rounded-lg px-2.5 text-left text-txt hover:bg-surface-2",
          compact ? "h-8 text-[13px] font-medium" : "py-2 text-[12px] ring-1 ring-dashed ring-line")}
      >
        <FolderOpen size={15} className="shrink-0 text-muted" />
        <span className="truncate">{dir ? dir.split("/").pop() : "Choose a folder"}</span>
        {compact && <ChevronDown size={13} className="shrink-0 text-muted" />}
      </button>
      {dir && <Button size="icon" icon={ExternalLink} aria-label="Show the lab folder in Finder" title="Show in Finder" onClick={() => open.mutate({ path: "" }, { onError: fail("Could not open the folder") })} />}
    </div>
  );
}

export type LibraryAction = "newSuite" | "newTest" | "newModule" | "newEnvironment";

export function LabView({initial=null,action}:{initial?:Selection;action?:LibraryAction}={}) {
  const lab = useLab(true);
  const serial = useTraffic((s) => s.targetSerial);
  const impact = useTraffic((s) => s.uiConfig?.lab?.impact);
  const [selection, setSelection] = useState<Selection>(initial);
  const [search, setSearch] = useState("");
  const [newModule, setNewModule] = useState(action==="newModule");
  const [overview, setOverview] = useState<OverviewState>({});
  const [filter, setFilter] = useState<"all" | "fail" | "never">("all");
  const setView = useTraffic((s) => s.setActiveView);
  useEffect(() => {
    const { pendingTest, selectTest } = useLabSession.getState();
    if (pendingTest) {
      setSelection({ kind: pendingTest.startsWith("environments/") ? "environment" : "test", id: pendingTest });
      selectTest(null);
    }
  }, []);
  const [dialog, setDialog] = useState<Dialog>(action==="newTest"?{kind:action,folder:""}:action && action!=="newModule"?{kind:action}:null);
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const createTest = useLabCommand<{ name: string; app: string | null }, string>("lab_create_test");
  const createEnv = useLabCommand<{ name: string; app: string }, string>("lab_create_environment");
  const createSuite = useLabCommand<{ name: string }, string>("lab_create_suite");
  const removeSuite = useLabCommand<{ file: string }>("lab_delete_suite");
  const runEnvFile = useLabSession((s) => s.environment);
  const removeEnv = useLabCommand<{ file: string }>("lab_delete_environment");
  const showSetup = useLabSetup((s) => s.show);
  const data = lab.data;
  const inventory = useLabInventory(data?.dir ?? "", !!data?.catalog?.length);
  const proposals = useQuery({
    queryKey: [...labQueryKey, "proposals", data?.dir],
    queryFn: () => invoke<Proposal[]>("lab_proposals", { dir: data?.dir }),
    enabled: isTauri && !!data, retry: false,
  });
  const noLab = lab.isSuccess && !lab.data;
  useEffect(() => {
    if (noLab) showSetup();
  }, [noLab, showSetup]);

  if (lab.error) return <ErrorBox className="m-6" message={qError(lab.error) ?? "Could not read the lab"} />;
  if (!data) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 overflow-y-auto p-5">
        <EmptyState
          icon={<FlaskConical size={18} />}
          title="Set up your test lab"
          hint="Connect an Android emulator, choose a Lab folder and prepare your first test account."
        />
        <Button variant="primary" icon={Wand2} onClick={showSetup}>
          Set up Lab
        </Button>
        <div className="w-[320px]">
          <FolderCard />
        </div>
        <ReplayTrace />
        <details className="w-[320px] space-y-2 text-[13px]">
          <summary className="focus-ring cursor-pointer rounded text-center">More testing tools</summary>
          <ParallelCheckout />
          <PreviewButton />
          <RestoreButton />
          <CaseEditor />
          <RepositoryAudit />
        </details>
        <LabSetup />
      </div>
    );
  }

  const running = data.running;
  const modules = data.catalog ?? [];
  const variants = approvedVariants(modules, inventory.data);
  const { pending, showCoverage: coverageSelected } = proposalView(selection, proposals.data);
  const showCoverage = coverageSelected || (!selection && !!modules.length && !data.tests.length && !data.suites?.length);
  const owner = modules.find((m) => m.file === pending?.draft.file);
  const compose = selection?.kind === "compose" ? modules.find((m) => m.file === selection.id) : undefined;
  const catalog = selection?.kind === "catalog" ? modules.find((m) => m.file === selection.id) : undefined;
  const environments = data.environments ?? [];
  const suites = data.suites ?? [];
  const activeSuite = data.runs?.find((r) => !r.done && r.suite)?.suite;
  const suite = selection?.kind === "suite" ? suites.find((x) => x.file === selection.id)
    : selection == null ? (suites.find((x) => x.file === activeSuite) ?? suites[0]) : undefined;
  const environment = selection?.kind === "environment" ? environments.find((e) => e.file === selection.id) : undefined;
  const signIns = new Set(environments.map((e) => e.sign_in).filter((x): x is string => Boolean(x)));
  const runEnv = environments.find((e) => e.file === runEnvFile) ?? (runEnvFile === "" ? undefined : environments[0]);
  const inSuite = (x: LabSuite) => resultsIn(data, () => x.environment ?? runEnv?.file ?? "");
  const shown = resultsIn(data, (path) => suiteEnvironment(suites, path) ?? runEnv?.file ?? "");
  const matrices = new Map(shown.matrices.map((m) => [m.test, m]));
  const filtered = shown.tests.filter((t) => {
    const matrix = matrices.get(t.path);
    return !signIns.has(t.path) && matchesTest(t, matrix, search) && (filter === "all" || overallState(t, pickRun(data, matrix?.file, t.path), matrix) === filter);
  });
  const test =
    selection?.kind === "test"
      ? shown.tests.find((t) => t.path === selection.id)
      : selection == null && !suite
        ? (shown.tests.find((t) => !signIns.has(t.path)) ?? shown.tests[0])
        : undefined;
  const clear = () => setSelection(null);
  const openScenario = (scenario: string) => {
    const path = data.matrices.find((m) => m.file === scenario)?.test ?? scenario;
    const inFolder = directTests(shown.tests, path.replace(/\/$/, ""));
    setSelection({ kind: "test", id: (inFolder.find((t) => t.last && !t.last.ok) ?? inFolder[0])?.path ?? path });
  };
  const suiteEnv = suite?.environment ? environments.find((e) => e.file === suite.environment) : runEnv;
  const testEnvFile = test ? suiteEnvironment(data.suites, test.path) : undefined;
  const testEnv = testEnvFile ? environments.find((e) => e.file === testEnvFile) : runEnv;
  const editEnvironment = (env = runEnv) => env && setSelection({ kind: "environment", id: env.file });

  const home = () => setSelection({ kind: "overview" });
  if (selection?.kind === "overview") return (
    <div className="flex h-full min-h-0 flex-col">
      <RunBar runs={data.runs ?? []} />
      <LabOverview key={data.dir} lab={data} serial={serial} proposals={proposals.data ?? []}
        state={overview.dir === data.dir ? overview : {}} update={(next) => setOverview({ ...next, dir: data.dir })}
        proposalError={proposals.isError} open={setSelection} view={setView}
        library={clear} setup={showSetup} createModule={() => setNewModule(true)} />
      {newModule && <NewModule modules={modules} onClose={() => setNewModule(false)} onCreated={(id) => { setNewModule(false); setSelection({ kind: "catalog", id }); }} />}
      <LabSetup />
    </div>
  );

  return (
    <div className="flex h-full min-h-0">
      {!compose && <aside aria-label="Lab library" className="flex w-[260px] shrink-0 flex-col border-r border-line text-[13px]">
        <div className="mx-2 flex items-center gap-1 border-b border-line py-2">
          <div className="min-w-0 flex-1"><FolderCard dir={data.dir} compact /></div>
          <Button size="icon" icon={Settings2} aria-label="Set up Lab" title="Set up Lab" onClick={showSetup} />
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto px-2 py-2">
          <button type="button" className={navRow} onClick={home}>
            <LayoutDashboard size={15} /> Catalog overview
          </button>
          <button type="button" className={navRow} aria-current={showCoverage ? "page" : undefined}
            onClick={() => setSelection({ kind: "coverage" })}>
            <ChartNoAxesCombined size={15} /> Coverage
          </button>
          <details className="group">
            <summary className={clsx(navRow, "cursor-pointer list-none [&::-webkit-details-marker]:hidden")}>
              <Wrench size={15} /> Testing tools
              <ChevronRight size={14} className="ml-auto group-open:rotate-90" />
            </summary>
            <div className="ml-4 space-y-0.5 border-l border-line pl-1 [&>button]:h-8 [&>button]:gap-2 [&>button]:shadow-none">
              <ReplayTrace />
              <ParallelCheckout />
              <PreviewButton sidebar />
              <RestoreButton />
              <CaseEditor />
              <RepositoryAudit />
            </div>
          </details>
          {proposals.error != null && <p role="alert" className="text-danger">{qError(proposals.error)}</p>}
          <ProposalList items={proposals.data ?? []} modules={modules} selected={pending?.id}
            open={(id) => setSelection({ kind: "proposal", id })} />
          {!!suites.length && <SectionTitle onAdd={() => setDialog({ kind: "newSuite" })} addLabel="New suite">Suites</SectionTitle>}
          {suites.map((x) => {
            const sum = suiteSummary(inSuite(x), x);
            return (
              <button
                key={x.file}
                type="button"
                aria-current={x === suite ? "page" : undefined}
                onClick={() => setSelection({ kind: "suite", id: x.file })}
                className={clsx(
                  "focus-ring flex w-full items-center gap-2 rounded-[8px] px-2.5 py-2 text-left text-[13px] hover:bg-surface-2",
                  x.file === suite?.file && "bg-surface-2 shadow-[inset_2px_0_0_var(--accent)]",
                )}
              >
                <Layers size={13} className="shrink-0 text-muted" />
                <span className="min-w-0 flex-1 truncate">{suiteName(x.file)}</span>
                <span className={clsx("text-[11px]", sum.failing ? "text-danger" : "text-muted")}>{sum.text}</span>
              </button>
            );
          })}

          {!!modules.length && <>
            <SectionTitle onAdd={() => setNewModule(true)} addLabel="New module">Action catalog</SectionTitle>
            <CatalogLinks key={data.dir} modules={modules} variants={variants} selected={catalog?.file}
              onOpen={(id) => setSelection({ kind: "catalog", id })} />
          </>}
          {!!environments.length && <SectionTitle onAdd={() => setDialog({ kind: "newEnvironment" })} addLabel="New environment">Environments</SectionTitle>}
          {environments.map((e) => {
            const active = e.file === runEnv?.file;
            const missing = missingSecrets(e, data.secretsSet).length > 0;
            return (
              <button
                key={e.file}
                type="button"
                onClick={() => setSelection({ kind: "environment", id: e.file })}
                className={clsx(
                  "focus-ring flex w-full items-center gap-2 rounded-[8px] px-2.5 py-1.5 text-left text-[13px] hover:bg-surface-2",
                  e.file === environment?.file && "bg-surface-2 shadow-[inset_2px_0_0_var(--accent)]",
                )}
              >
                <span className={clsx("h-[7px] w-[7px] shrink-0 rounded-full", missing ? "bg-warn" : "bg-ok")} aria-hidden="true" />
                <span className="min-w-0 flex-1 truncate">{environmentTitle(e)}</span>
                <span className={clsx("text-[11px]", missing ? "text-warn" : "text-muted")}>{missing ? "secret missing" : active ? "running in" : ""}</span>
              </button>
            );
          })}

          {!!data.tests.length && <SectionTitle onAdd={() => setDialog({ kind: "newTest", folder: "" })} addLabel="New test">Tests</SectionTitle>}
          {data.tests.length > 0 && (
            <div className="mb-2 flex flex-col gap-2">
              <Input type="search" aria-label="Search tests" placeholder="Find test, variant or ID" value={search} trailingIcon={Search} onChange={(e) => setSearch(e.target.value)} />
              <SegmentedControl ariaLabel="Filter tests" className="justify-evenly" value={filter} onChange={setFilter}
                options={[{ value: "all", label: "All" }, { value: "fail", label: "Failed" }, { value: "never", label: "Not run" }]} />
            </div>
          )}
          {!filtered.length && (search || filter !== "all") && <p className="px-2.5 py-1 text-[12px] text-muted">No matching tests</p>}
          {groupTests(filtered).map((group) => (
            <div key={group.folder || "."}>
              {group.folder && (
                <button
                  type="button"
                  aria-expanded={!collapsed[group.folder]}
                  onClick={() => setCollapsed((c) => ({ ...c, [group.folder]: !c[group.folder] }))}
                  className="focus-ring flex w-full min-w-0 items-center gap-1.5 rounded-[8px] px-2.5 py-1.5 text-left text-[12px] text-muted hover:bg-surface-2"
                >
                  <FolderOpen size={13} className="shrink-0" />
                  <span className="truncate">{group.folder}</span>
                </button>
              )}
              {!collapsed[group.folder] &&
                group.tests.map((t) => {
                  const matrix = matrices.get(t.path);
                  const label = testLabel(t, pickRun(data, matrix?.file, t.path), undefined, matrix);
                  return (
                    <button
                      key={t.path}
                      type="button"
                      title={t.path}
                      onClick={() => setSelection({ kind: "test", id: t.path })}
                      className={clsx(
                        "focus-ring flex w-full items-center gap-2 rounded-[8px] py-1.5 pr-2.5 text-left text-[13px] hover:bg-surface-2",
                        group.folder ? "pl-7" : "pl-2.5",
                        t.path === test?.path && "bg-surface-2 shadow-[inset_2px_0_0_var(--accent)]",
                      )}
                    >
                      <span className={clsx("h-[7px] w-[7px] shrink-0 rounded-full", t.steps === 0 ? "ring-1 ring-muted" : STATE_DOT[overallState(t, pickRun(data, matrix?.file, t.path), matrix)])} aria-hidden="true" />
                      <span className="min-w-0 flex-1 truncate">{testName(t.path).split("/").pop()}</span>
                      <span className={clsx("text-[11px]", label.tone)}>{label.text}</span>
                    </button>
                  );
                })}
            </div>
          ))}
          {signIns.size > 0 && (
            <>
              <p className="mt-2 px-2.5 text-[11px] text-muted">Used by environments to sign in</p>
              {data.tests
                .filter((t) => signIns.has(t.path))
                .map((t) => (
                  <button
                    key={t.path}
                    type="button"
                    title={t.path}
                    onClick={() => setSelection({ kind: "test", id: t.path })}
                    className={clsx(
                      "focus-ring flex w-full items-center gap-2 rounded-[8px] px-2.5 py-1 text-left text-[12px] text-muted hover:bg-surface-2",
                      t.path === test?.path && "bg-surface-2 text-txt shadow-[inset_2px_0_0_var(--accent)]",
                    )}
                  >
                    <LogIn size={12} className="shrink-0" />
                    <span className="min-w-0 flex-1 truncate">{testName(t.path).split("/").pop()}</span>
                  </button>
                ))}
            </>
          )}

          <div className="mt-3 border-t border-line pt-2">
            {!modules.length && <button type="button" className={navRow} onClick={() => setNewModule(true)}><Plus size={15} />New module</button>}
            {!suites.length && <button type="button" className={navRow} onClick={() => setDialog({ kind: "newSuite" })}><Plus size={15} />New suite</button>}
            {!environments.length && <button type="button" className={navRow} onClick={() => setDialog({ kind: "newEnvironment" })}><Plus size={15} />New environment</button>}
            {!data.tests.length && <button type="button" className={navRow} onClick={() => setDialog({ kind: "newTest", folder: "" })}><Plus size={15} />New test</button>}
            <button type="button" className={navRow} onClick={() => setView("screenmap")}><Waypoints size={15} />Create from screen map</button>
          </div>
          {data.problems.map((p) => (
            <p key={p.file} className="px-2.5 py-1 text-[11px] text-danger" title={p.error}>
              {p.file}: {p.error.includes("[run]") ? "has old run settings" : "has a syntax error"}
            </p>
          ))}
        </div>
      </aside>}

      {newModule && <NewModule modules={modules} onClose={() => setNewModule(false)} onCreated={(id) => { setNewModule(false); setSelection({ kind: "catalog", id }); }} />}
      {compose && selection?.kind === "compose" ? (
        <ScenarioAssistant key={compose.file} module={compose} serial={serial} busy={proposalBusy(data)}
          templateId={selection.template} suggestion={selection.suggestion} backLabel="Back to catalog" onClose={home}
          onSaved={(scenario) => {
            setOverview({ ...overview, dir: data.dir, file: compose.file, scenario, page: "canvas" });
            setSelection({ kind: "catalog", id: compose.file, scenario });
          }} />
      ) : pending && owner && owner.revision === pending.draft.revision ? (
        <ScenarioAssistant key={pending.id + pending.draft.revision} module={owner} serial={serial}
          proposal={pending} busy={proposalBusy(data)}
          onClose={() => setSelection({ kind: "catalog", id: owner.file })}
          onSaved={(scenario) => setSelection(pending.draft.serviceRepair
            ? { kind: "coverage" } : { kind: "catalog", id: owner.file, scenario })} />
      ) : pending ? (
        <p role="status" className="m-auto max-w-xs text-muted">The catalog changed. Revalidate the proposal in the sidebar or dismiss it.</p>
      ) : showCoverage ? (
        <div className="flex min-w-0 flex-1 flex-col"><RunBar runs={data.runs ?? []} /><CoveragePanel key={data.dir} lab={data} impact={impact} onOpen={setSelection} /></div>
      ) : catalog ? (
        <CatalogPanel key={catalog.file} title={variants.get(catalog.file)?.title}
          probes={probeResults(data, coverage(data, []), inventory.data)} initialScenario={selection?.kind === "catalog" ? selection.scenario : undefined} module={catalog} serial={serial} runs={data.runs ?? (running ? [running] : [])} runBar={<RunBar runs={data.runs ?? []} />}
          renderResult={(last) => <StepsCard title="Run evidence" last={last} empty="Run a scenario to see the results." marked={[]} />} />
      ) : suite ? (
        <SuitePanel
          key={data.dir + suite.file}
          suite={suite}
          lab={inSuite(suite)}
          env={suiteEnv}
          onOpen={openScenario}
          onEditEnvironment={() => editEnvironment(suiteEnv)}
          onDelete={() =>
            setDialog({
              kind: "confirm",
              title: "Delete suite",
              label: "Delete",
              message: `Delete ${suite.file}? Its tests and their data stay.`,
              action: () => removeSuite.mutate({ file: suite.file }, { onSuccess: clear, onError: fail("Could not delete the suite") }),
            })
          }
        />
      ) : environment ? (
        <EnvironmentPanel
          key={environment.file}
          env={environment}
          lab={data}
          serial={serial}
          runBar={<RunBar runs={data.runs ?? []} />}
          busy={isBusyOn(data, serial)}
          onDelete={() =>
            setDialog({
              kind: "confirm",
              title: "Delete environment",
              label: "Delete",
              message: `Delete ${environment.file}? Tests and their data stay. Secrets stay in .argent/secrets.env.`,
              action: () => removeEnv.mutate({ file: environment.file }, { onSuccess: clear, onError: fail("Could not delete the environment") }),
            })
          }
        />
      ) : test ? (
        <TestPanel key={test.path} initialVariant={selection?.kind === "test" ? selection.variant : undefined}
          matrixFile={selection?.kind === "test" ? selection.matrix : undefined} test={test} lab={shown} env={testEnv} suiteEnv={testEnvFile} serial={serial} openDialog={setDialog} onDeleted={clear} onEditEnvironment={() => editEnvironment(testEnv)} />
      ) : (
        <div className="min-w-0 flex-1 px-6 py-5">
          <RunBar runs={data.runs ?? []} />
          <EmptyState icon={<FlaskConical size={18} />} title="Choose or create a test" />
        </div>
      )}

      {dialog?.kind === "newSuite" && (
        <NewSuiteDialog
          onClose={() => setDialog(null)}
          onCreate={(name) =>
            createSuite.mutate(
              { name },
              {
                onSuccess: (file) => {
                  setDialog(null);
                  setSelection({ kind: "suite", id: file });
                },
                onError: fail("Could not create the suite"),
              },
            )
          }
        />
      )}
      {dialog?.kind === "newEnvironment" && (
        <NewEnvironmentDialog
          appHint={data.tests.find((t) => t.app)?.app ?? ""}
          onClose={() => setDialog(null)}
          onCreate={(name, app) =>
            createEnv.mutate(
              { name, app },
              {
                onSuccess: (file) => {
                  setDialog(null);
                  setSelection({ kind: "environment", id: file });
                },
                onError: fail("Could not create the environment"),
              },
            )
          }
        />
      )}
      {dialog?.kind === "newTest" && (
        <NewTestDialog
          folder={dialog.folder}
          onClose={() => setDialog(null)}
          onCreate={(name, app) =>
            createTest.mutate(
              { name, app: app || null },
              {
                onSuccess: (path) => {
                  setDialog(null);
                  setSelection({ kind: "test", id: path });
                },
                onError: fail("Could not create the test"),
              },
            )
          }
        />
      )}
      {dialog?.kind === "confirm" && (
        <ConfirmDialog
          title={dialog.title}
          message={dialog.message}
          confirmLabel={dialog.label}
          onClose={() => setDialog(null)}
          onConfirm={() => {
            dialog.action();
            setDialog(null);
          }}
        />
      )}
      <LabSetup />
    </div>
  );
}
