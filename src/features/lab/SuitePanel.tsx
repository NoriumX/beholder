import clsx from "clsx";
import { Ellipsis, FileText, Play, Plus, Trash2, X } from "lucide-react";
import { BeforeEachTest, RunInPicker } from "./BeforeEach";
import { environmentTitle } from "./environment";
import { SuiteDevices } from "./SuiteDevices";
import { useSuiteDevices } from "./useSuiteDevices";
import { Button } from "../../components/ui/Button";
import { Menu } from "../../components/ui/Menu";
import { toast } from "../../components/ui/toast";
import { qError } from "../../lib/query";
import { useLabCommand } from "../../queries/lab";
import { failedStep, directTests, matrixStats, pickRun, stepNumber, suiteName, testName } from "./summary";
import type { Lab, LabEnvironment, LabRun, LabRunning, LabSuite } from "./types";

type LabResult = NonNullable<LabRunning["results"]>[number];

const fail = (fallback: string) => (e: unknown) => toast(qError(e) ?? fallback, "danger");

export { suiteName };

interface Item {
  scenario: string;
  title: string;
  detail: string;
  passing: number;
  total: number;
  empty: boolean;
  error: string | null;
}

function stepError(run: LabRun | null | undefined): string | null {
  const step = failedStep(run ?? null);
  if (!step) return run && !run.ok ? "Failed" : null;
  return `${step.test ? testName(step.test) : `Step ${stepNumber(run?.steps, step.index)}`}: ${step.message ?? step.reason ?? `${step.kind} ${step.target ?? ""}`.trim()}`;
}

function describe(lab: Lab, scenario: string, results: LabResult[] | null): Item {
  const mine = results?.filter((r) => r.scenario === scenario) ?? null;
  const matrix = lab.matrices.find((m) => m.file === scenario);
  if (matrix) {
    const stats = matrixStats(matrix, pickRun(lab, matrix.file));
    const chained = directTests(lab.tests, matrix.test.replace(/\/$/, "")).length;
    const failing = (matrix.rows ?? []).find((r) => r.last && !r.last.ok);
    const fromRun = mine?.find((r) => !r.ok);
    return {
      scenario,
      title: testName(matrix.test),
      detail: `${stats.rows} ${stats.rows === 1 ? "variant" : "variants"}${chained ? ` of ${chained} tests in order` : ""}`,
      passing: stats.passing,
      total: stats.rows,
      empty: stats.rows === 0,
      error: fromRun ? `${fromRun.row}: ${fromRun.error ?? stepError(matrix.rows?.find((r) => r.name === fromRun.row)?.last) ?? "Failed"}` : failing ? `${failing.name}: ${stepError(failing.last)}` : null,
    };
  }
  const folder = scenario.replace(/\/$/, "");
  const inFolder = directTests(lab.tests, folder);
  if (!lab.tests.some((t) => t.path === scenario) && inFolder.length > 0) {
    const inGroup = results?.filter((r) => r.group === folder) ?? null;
    const failedResult = inGroup?.find((r) => !r.ok && !r.skipped);
    const failedTest = inFolder.find((t) => t.last && !t.last.ok);
    return {
      scenario,
      title: testName(folder),
      detail: `${inFolder.length} ${inFolder.length === 1 ? "test" : "tests"} in order`,
      passing: inFolder.filter((t) => t.last?.ok).length,
      total: inFolder.length,
      empty: inFolder.every((t) => t.steps === 0),
      error: failedResult ? `${testName(failedResult.row)}: ${failedResult.error ?? "Failed"}` : failedTest ? `${testName(failedTest.path)}: ${stepError(failedTest.last)}` : null,
    };
  }
  const test = lab.tests.find((t) => t.path === scenario);
  const fromRun = mine?.find((r) => !r.ok);
  return {
    scenario,
    title: testName(scenario),
    detail: test ? (test.steps === 0 ? "no steps yet" : "one run") : "missing",
    passing: test?.last?.ok ? 1 : 0,
    total: 1,
    empty: test?.steps === 0 || !test,
    error: fromRun ? (fromRun.error ?? stepError(test?.last)) : stepError(test?.last),
  };
}

export function suiteSummary(lab: Lab, suite: LabSuite): { text: string; failing: boolean } {
  return summarize(suite.scenarios.map((s) => describe(lab, s, null)));
}

function summarize(items: Item[]) {
  const total = items.reduce((n, i) => n + i.total, 0);
  const passing = items.reduce((n, i) => n + i.passing, 0);
  const ran = items.some((i) => i.passing > 0 || i.error);
  if (!total) return { text: "empty", failing: false };
  if (!ran) return { text: "not run", failing: false };
  return { text: `${passing} of ${total}`, failing: items.some((item) => Boolean(item.error)) };
}

export function SuitePanel({
  suite,
  lab,
  env,
  onOpen,
  onEditEnvironment,
  onDelete,
}: {
  suite: LabSuite;
  lab: Lab;
  env: LabEnvironment | undefined;
  onOpen: (scenario: string) => void;
  onEditEnvironment: () => void;
  onDelete: () => void;
}) {
  const plan = useSuiteDevices(lab, suite, env);
  const targets = plan.rows.filter((row) => !row.busy && !row.offline && (!plan.selected || row.file === suite.file));
  const busy = plan.pending || plan.provisioning || !!plan.deviceError || !!(suite.environment && !env);
  const save = useLabCommand<{ file: string; scenarios: string[] }, string>("lab_save_suite");
  const open = useLabCommand<{ path: string }>("lab_open");
  const setScenarios = (next: string[]) => save.mutate({ file: suite.file, scenarios: next }, { onError: fail("Could not save the suite") });
  const runs = (lab.runs ?? (lab.running ? [lab.running] : [])).filter((r) => r.suite === suite.file);
  const here = runs.filter((r) => (r.environment ?? "") === (suite.environment ?? env?.file ?? ""));
  const results = here.length ? here.flatMap((r) => r.results ?? []) : null;
  const active = runs.filter((r) => !r.done);
  const items = suite.scenarios.map((scenario) => ({
    ...describe(lab, scenario, results),
    running: active.find((r) => r.matrix === scenario || (!r.matrix && (r.test === scenario || r.test?.startsWith(`${scenario.replace(/\/$/, "")}/`)))),
  }));
  const runnable = items.filter((i) => !i.empty).map((i) => i.scenario);
  const skipped = items.filter((i) => i.empty).length;
  const summary = summarize(items);
  const total = items.reduce((n, i) => n + i.total, 0);
  const signIns = new Set((lab.environments ?? []).map((e) => e.sign_in));
  const candidates = lab.tests
    .filter((t) => !signIns.has(t.path))
    .map((t) => {
      const matrix = lab.matrices.find((m) => m.test === t.path);
      const rows = matrix?.rows?.length ?? 0;
      return { key: matrix?.file ?? t.path, label: testName(t.path) + (t.steps === 0 ? " (no steps yet)" : rows > 1 ? ` (${rows} variants)` : ""), icon: Play };
    })
    .filter((c) => !suite.scenarios.includes(c.key));

  return (
    <div className="min-w-0 flex-1 overflow-auto px-6 py-5">
      <div className="mb-4 flex flex-wrap items-start gap-x-4 gap-y-2">
        <div className="min-w-[180px] flex-1">
          <h1 className="truncate text-[22px] font-semibold tracking-tight">{suiteName(suite.file)}</h1>
          <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-[12px]">
            {suite.environment ? (
              <span className={clsx("shrink-0", env ? "text-muted" : "text-danger")}>
                {env ? `Runs in ${environmentTitle(env)}, set by the suite` : `${suite.environment} does not exist`}
              </span>
            ) : (
              <RunInPicker environments={lab.environments ?? []} value={env} />
            )}
            <span className={clsx("truncate", summary.failing ? "text-danger" : "text-muted")}>
              {active.length > 0 && "Last results · "}
              {summary.text === "not run" || summary.text === "empty" ? `${total} ${total === 1 ? "test" : "tests"}, not run yet` : `${summary.text} passing`}
              {skipped ? ` · ${skipped} without steps are skipped` : ""}
            </span>
          </div>
        </div>
        <div className="ml-auto flex shrink-0 items-center gap-1.5">
          <Menu
            onClose={() => {}}
            items={[
              { key: "open", label: "Open file", icon: FileText, onSelect: () => open.mutate({ path: suite.file }, { onError: fail("Could not open the file") }) },
              { key: "delete", label: "Delete suite", icon: Trash2, disabled: plan.pending || active.length > 0, danger: true, onSelect: onDelete },
            ]}
            trigger={(t) => <Button size="icon" icon={Ellipsis} aria-label="Suite actions" {...t} />}
          />
        </div>
      </div>

      {here.flatMap((r) => r.warnings ?? []).map((w) => (
        <p key={w} className="mb-2 rounded-[8px] bg-warn/10 px-3.5 py-2 text-[12px] text-warn">
          {w}
        </p>
      ))}

      <SuiteDevices plan={plan} lab={lab} suite={suite} runnable={runnable} onOpen={onOpen} />
      <BeforeEachTest env={env} onEdit={onEditEnvironment} last={env?.checkpoint ? "Each test below, from the state its folder's first test left" : "Each test below"} />

      <section className="rounded-[10px] bg-surface ring-1 ring-line">
        <div className="flex items-center gap-2 border-b border-line px-3.5 py-2.5">
          <h2 className="text-[13px] font-semibold">Suite tests</h2>
          <div className="ml-auto">
            <Menu
              onClose={() => {}}
              items={
                candidates.length
                  ? candidates.map((c) => ({ ...c, onSelect: () => setScenarios([...suite.scenarios, c.key]) }))
                  : [{ key: "none", label: "Every test is already here", disabled: true, onSelect: () => {} }]
              }
              trigger={(t) => (
                <Button ref={t.ref} size="sm" icon={Plus} onClick={t.onClick} aria-haspopup={t["aria-haspopup"]} aria-expanded={t["aria-expanded"]}>
                  Add test
                </Button>
              )}
            />
          </div>
        </div>
        {items.length === 0 && <p className="px-3.5 py-3 text-[12px] text-muted">Empty. Add the tests to run, in the order they should run.</p>}
        <ol>
          {items.map((item, i) => (
            <li key={item.scenario} className="flex items-start gap-3 border-t border-line px-3.5 py-2 first:border-t-0">
              <span className="mt-0.5 w-5 text-right font-mono text-[11px] text-muted">{i + 1}</span>
              <button type="button" className="focus-ring min-w-0 flex-1 rounded text-left" onClick={() => onOpen(item.scenario)}>
                <span className="block truncate text-[13px] font-medium">{item.title}</span>
                <span className={clsx("block truncate text-[11px]", item.empty ? "text-warn" : "text-muted")}>{item.detail}</span>
                {!item.running && item.error && <span className="block truncate text-[11px] text-danger">{item.error}</span>}
              </button>
              {item.running ? (
                <span className="mt-0.5 text-[12px] text-accent">{item.running.stopped ? "Stopping" : "Running"}</span>
              ) : (
                <span className={clsx("mt-0.5 text-[12px]", item.error ? "text-danger" : item.passing && item.passing === item.total ? "text-ok" : "text-muted")}>
                  {item.empty ? "skipped" : item.total === 1 ? (item.error ? "failed" : item.passing ? "passed" : "not run") : `${item.passing}/${item.total} passing`}
                </span>
              )}
              {plan.bootName || targets.length === 0 || (plan.selected === 1 && targets.length === 1) ? (
                <Button size="sm" icon={Play} disabled={busy || !!item.running || item.empty || (!plan.bootName && !targets.length)}
                  title={plan.bootName ? `Start and run on ${plan.bootName}` : targets[0] ? `Run on ${targets[0].name}` : "Select a device for this suite"}
                  onClick={() => plan.bootName ? plan.startConfigured([item.scenario]) : void plan.start({ scenario: item.scenario, serial: targets[0].serial })}>
                  Run
                </Button>
              ) : (
                <Menu onClose={() => {}} items={targets.map(({ serial, name }) => ({
                  key: serial, label: name === serial ? name : `${name} · ${serial}`,
                  onSelect: () => void plan.start({ scenario: item.scenario, serial }),
                }))}
                  trigger={(props) => <Button {...props} size="sm" icon={Play} disabled={busy || !!item.running || item.empty}>Run on…</Button>} />
              )}
              <Button size="icon" icon={X} disabled={!!item.running} aria-label={`Remove ${item.title}`} onClick={() => setScenarios(suite.scenarios.filter((s) => s !== item.scenario))} />
            </li>
          ))}
        </ol>
      </section>

    </div>
  );
}
