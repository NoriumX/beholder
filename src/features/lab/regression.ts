import { invoke } from "../../lib/tauri";
import { activeRuns, startupBundle } from "./summary";
import type { Lab, LabRun } from "./types";

interface Draft {
  file: string;
  revision: string;
  scenario: string;
  profile?: string;
}

interface Schedule extends Draft {
  regressionDir: string;
  partner?: Draft;
  delayMs: number;
}

function checkPair(lab: Lab | null, schedule: Schedule, drafts: Draft[]) {
  if (lab?.dir !== schedule.regressionDir || activeRuns(lab).length ||
    drafts[0].file === drafts[1].file || drafts[0].profile?.toLowerCase() === drafts[1].profile?.toLowerCase() ||
    drafts.some(({ file, revision, scenario, profile }) => {
      const module = lab.catalog?.find((m) => m.file === file);
      return !profile || !module?.parallelInstall || module.revision !== revision || module.fresh_install?.avd !== profile ||
        !module.regressions?.includes(scenario) || !module.scenarios.some((s) => s.id === scenario && !s.draft_only);
    })) {
    throw new Error("Lab or a scheduled profile changed. Review the pair before starting.");
  }
}

function wait(ms: number, signal: AbortSignal) {
  return new Promise<void>((resolve) => {
    const timer = setTimeout(finish, ms);
    function finish() {
      clearTimeout(timer);
      signal.removeEventListener("abort", finish);
      resolve();
    }
    signal.addEventListener("abort", finish, { once: true });
    if (signal.aborted) finish();
  });
}

function verify(run: LabRun | null | undefined, id: string, previous?: LabRun) {
  const context = run?.runContext;
  const checks = run?.businessChecks;
  const draft = run?.baseline?.draft;
  if (!id || id === previous?.attempt?.id || run?.attempt?.id !== id || run.attempt.status !== "passed" ||
    !run.ok || !run.passed || run.skipped || run.failed || run.errored || run.businessIncomplete || run.guard?.length ||
    !run.revisionMatches || !run.baseline?.verifiedAfter || draft?.before.runId !== id || draft.after?.runId !== id ||
    !checks?.length || checks.some((c) => c.status !== "passed") ||
    !["UI", "HTTP", "SQLite", "Events", "SQL", "Queue"].every((layer) => checks.some((c) => c.layer === layer))) {
    throw new Error("Regression stopped. Check the attempt, guards and business evidence.");
  }
  if (!context?.apk || !context.testRevision || context.appStart !== "cold" || !context.fixture ||
    (previous && (previous.attempt!.finishedAt > run.attempt.startedAt ||
      previous.attempt!.profile !== run.attempt.profile || previous.runContext?.apk !== context.apk ||
      previous.runContext?.fixture !== context.fixture || previous.runContext?.testRevision !== context.testRevision ||
      previous.runContext?.activeBundle !== context.activeBundle || previous.runContext?.bundleAfterLaunch !== context.bundleAfterLaunch))) {
    throw new Error("The cold starts lack comparable build, fixture or bundle evidence.");
  }
  return run;
}

function scenarioOverlap([a, b]: LabRun[]) {
  if (!a.attempt?.serial || !b.attempt?.serial || a.attempt.serial === b.attempt.serial) {
    throw new Error("Regression stopped. Two distinct devices are required.");
  }
  const overlap = Math.min(a.startedAt + a.durationMs, b.startedAt + b.durationMs) - Math.max(a.startedAt, b.startedAt);
  if (overlap <= 0 || [a, b].some(({ attempt, startedAt, durationMs }) =>
    !attempt || ![attempt.startedAt, attempt.finishedAt, startedAt, durationMs].every(Number.isSafeInteger) ||
    attempt.startedAt <= 0 || startedAt < attempt.startedAt || startedAt + durationMs > attempt.finishedAt)) {
    throw new Error("Scenario overlap unverified. Check the driver times within both clean installs.");
  }
  return overlap;
}

export async function regress(schedule: Schedule, signal: AbortSignal, progress: (text: string) => void, refresh: () => void) {
  const { regressionDir, partner, delayMs } = schedule;
  const drafts = partner ? [schedule, partner] : [schedule];
  let previous: LabRun[] = [];
  const overlaps: number[] = [];
  const seen = new Set<string>();
  if (delayMs) {
    const start = Date.now() + delayMs;
    progress("Scheduled for " + new Date(start).toLocaleTimeString());
    await wait(delayMs, signal);
    if (Date.now() - start > 60_000) throw new Error("Scheduled start missed. Schedule again.");
  }
  if (partner && !signal.aborted) checkPair(await invoke<Lab | null>("lab_read"), schedule, drafts);
  for (let n = 1; n <= 2; n++) {
    if (signal.aborted) return;
    progress(partner ? `Parallel round ${n} of 2` : `Clean install ${n} of 2`);
    const ids: string[] = [];
    for (const { file, revision, scenario } of drafts) {
      if (signal.aborted) return;
      const link = !partner ? {} : ids.length ? { regressionPeer: ids[0] } : { regressionPartner: partner.file };
      const id = await invoke<string>("lab_catalog_run", { regressionDir, file, revision, scenarios: [scenario], serial: "", address: "", ...link });
      refresh();
      if (!id || seen.has(id)) throw new Error("Regression stopped. Missing or repeated attempt.");
      seen.add(id);
      ids.push(id);
    }
    const deadline = Date.now() + 30 * 60_000;
    while (!signal.aborted) {
      const state = await invoke<Lab | null>("lab_progress");
      if (state?.dir !== regressionDir || Date.now() >= deadline) throw new Error("Lab changed or the wait expired. Check active runs.");
      const running = activeRuns(state);
      if (!running.length) break;
      if (running.some((r) => r.stopped || !drafts.some((d, i) =>
        r.catalog === d.file && r.row === d.scenario && r.regression?.id === ids[i]))) {
        throw new Error("Lab was stopped or another run started. Schedule cancelled.");
      }
      await wait(1500, signal);
    }
    if (signal.aborted) return;
    const lab = await invoke<Lab | null>("lab_read");
    if (partner) checkPair(lab, schedule, drafts);
    previous = drafts.map(({ file, revision, scenario, profile }, i) => {
      const current = lab?.catalog?.find((item) => item.file === file);
      if (lab?.dir !== regressionDir || current?.revision !== revision || activeRuns(lab).length) {
        throw new Error("Lab or the scenario changed. Review before scheduling again.");
      }
      const run = verify(current.scenarios.find((s) => s.id === scenario)?.last, ids[i], previous[i]);
      if (profile && run.attempt!.profile !== profile) throw new Error("The scheduled profile changed.");
      return run;
    });
    if (partner) overlaps.push(scenarioOverlap(previous));
    refresh();
  }
  const count = drafts.length * 2;
  const bundles = new Set(previous.map((r) => startupBundle(r.runContext)));
  const status = bundles.has(null) ? "Startup bundle unverified" : bundles.size === 1 ? "Startup bundle matched" : "Startup bundles differ";
  const timing = partner ? ` · Scenario overlap ${overlaps.join(" ms / ")} ms` : "";
  if (!signal.aborted) progress(`${count} of ${count} drafts passed · ${status}${timing}`);
}
