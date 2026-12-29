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
  verified?: boolean;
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

function identity(lab: Lab, draft: Draft) {
  const module = lab.catalog?.find((m) => m.file === draft.file);
  const local = module?.local;
  const fixture = local?.fixture;
  const pins = fixture?.service_revisions;
  const expect = module?.scenarios.find((s) => s.id === draft.scenario)?.expect;
  if (!module?.app || !expect || !local || !fixture?.scoped_draft || !fixture.draft_revision || fixture.simulate_post ||
    !pins || !local.services.length || local.services.length !== Object.keys(pins).length || local.services.some((s) => !pins[s])) {
    throw new Error("Verified runs require pinned local services and an isolated draft.");
  }
  return { app: module.app, version: module.version_name, versionCode: module.fresh_install?.version_code, expect,
    environment: local.environment, fixture: fixture.id, revision: fixture.draft_revision,
    pins: Object.entries(pins).sort() };
}

function verifiedBuild(run: LabRun, expected: ReturnType<typeof identity>) {
  const baseline = run.baseline;
  const apk = run.runContext?.apk;
  const bundle = startupBundle(run.runContext);
  if (!apk || !/^[a-f0-9]{64}$/.test(apk) || !bundle || !Array.isArray(run.guard) || run.trafficTruncated ||
    baseline?.fixture !== expected.fixture || run.runContext?.fixture !== expected.fixture || baseline.environment !== expected.environment ||
    JSON.stringify(Object.entries(baseline.serviceRevisions ?? {}).sort()) !== JSON.stringify(expected.pins) ||
    [baseline.draft?.before, baseline.draft?.after].some((s) => s?.revision !== expected.revision ||
      s.orders !== 0 || s.outbox !== 0 || s.enqueued !== 0 || s.pending !== 0)) {
    throw new Error("Unverified startup, capture, service revisions or draft counters.");
  }
  return { apk, bundle };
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

export async function runPair(pair: string[]) {
  if (pair.length !== 2) throw new Error("Expected two catalog scenarios.");
  const lab = await invoke<Lab>("lab_read");
  const [first, partner] = pair.map((ref) => {
    const [file, scenario, extra] = ref.split("#");
    const module = lab?.catalog?.find((m) => m.file === file);
    if (extra !== undefined || !module?.regressions?.includes(scenario) || !module.fresh_install) {
      throw new Error("Choose an eligible local draft.");
    }
    return { file, scenario, revision: module.revision, profile: module.fresh_install.avd };
  });
  await invoke("reload_routes");
  const report = await regress({ ...first, partner, regressionDir: lab.dir, delayMs: 0, verified: true },
    new AbortController().signal, () => {}, () => {});
  return report && { attempts: report.attempts, overlaps: report.overlaps };
}

export async function finishAttempts(regressionDir: string, signal: AbortSignal, drafts: Draft[], ids: string[]) {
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
  return invoke<Lab | null>("lab_read");
}

export function checkedBuild(lab: Lab, draft: Draft, run: LabRun) {
  const expected = identity(lab, draft);
  if (!run.attempt || run.attempt.profile !== draft.profile || run.baseline?.versionName !== expected.version) {
    throw new Error("Unverified Android profile or app version.");
  }
  verify(run, run.attempt.id);
  return verifiedBuild(run, expected);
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
  const attempts: number[] = [];
  let build: ReturnType<typeof verifiedBuild> | undefined;
  if (schedule.verified && !partner) throw new Error("Choose two profiles for a verified regression.");
  if (partner && !schedule.verified && !signal.aborted) checkPair(await invoke<Lab | null>("lab_read"), schedule, drafts);
  for (let n = 1; n <= 2; n++) {
    if (signal.aborted) return;
    if (schedule.verified) {
      const lab = await invoke<Lab>("lab_read");
      checkPair(lab, schedule, drafts);
      if (JSON.stringify(identity(lab, drafts[0])) !== JSON.stringify(identity(lab, drafts[1]))) {
        throw new Error("Verified profiles must use the same app, expectations, fixture and service revisions.");
      }
    }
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
    const lab = await finishAttempts(regressionDir, signal, drafts, ids);
    if (signal.aborted) return;
    if (partner) checkPair(lab ?? null, schedule, drafts);
    previous = drafts.map(({ file, revision, scenario, profile }, i) => {
      const current = lab?.catalog?.find((item) => item.file === file);
      if (lab?.dir !== regressionDir || current?.revision !== revision || activeRuns(lab).length) {
        throw new Error("Lab or the scenario changed. Review before scheduling again.");
      }
      const run = verify(current.scenarios.find((s) => s.id === scenario)?.last, ids[i], previous[i]);
      if (profile && run.attempt!.profile !== profile) throw new Error("The scheduled profile changed.");
      if (schedule.verified) {
        const observed = verifiedBuild(run, identity(lab, drafts[i]));
        build ??= observed;
        if (build.apk !== observed.apk || build.bundle !== observed.bundle) throw new Error("Verified builds differ across devices.");
        attempts.push(run.durationMs);
      }
      return run;
    });
    if (schedule.verified && previous[0].runContext?.testRevision !== previous[1].runContext?.testRevision) {
      throw new Error("Verified profiles must run the same compiled scenario.");
    }
    if (partner) overlaps.push(scenarioOverlap(previous));
    refresh();
  }
  const count = drafts.length * 2;
  const bundles = new Set(previous.map((r) => startupBundle(r.runContext)));
  const status = bundles.has(null) ? "Startup bundle unverified" : bundles.size === 1 ? "Startup bundle matched" : "Startup bundles differ";
  const timing = partner ? ` · Scenario overlap ${overlaps.join(" ms / ")} ms` : "";
  if (!signal.aborted) progress(`${count} of ${count} drafts passed · ${status}${timing}`);
  if (!signal.aborted && schedule.verified && build) return { ...build, attempts, overlaps };
}
