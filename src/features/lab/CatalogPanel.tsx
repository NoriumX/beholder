import { useState } from "react";
import clsx from "clsx";
import { useQueryClient } from "@tanstack/react-query";
import { ArrowRight, CheckCircle2, ChevronRight, CircleAlert, Eye, FileCode2, FolderOpen, Keyboard, MousePointerClick, Play, Plus, RefreshCw, Server, ShieldCheck } from "lucide-react";
import { ReplayTrace } from "./ReplayTrace";
import { DraftRegression } from "./DraftRegression";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Select } from "../../components/ui/Select";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { loadDiscoveryAddress } from "../../lib/prefs";
import { qError } from "../../lib/query";
import { labQueryKey, useLabCommand } from "../../queries/lab";
import { useReloadRoutes, useRouteFiles } from "../../queries/routes";
import { useScreenMap } from "../../queries/screenmap";
import { useTraffic } from "../../store/traffic";
import { useConnect } from "../routes/connectStore";
import { NewAction, NewScenario } from "./CatalogEditors";
import { RecordedAction } from "./RecordedAction";
import { RunStatus as ProbeStatus } from "./LabPieces";
import { BusinessChecks } from "./BusinessCanvas";
import { isRunActive, seconds } from "./summary";
import { checkedIds, compareMap, inspectionGroups, isNamedVisit, type CatalogAction, type CatalogModule, type CatalogScenario } from "./catalog";
import type { LabRun, LabRunning } from "./types";

interface Props {
  title?: string;
  probes?: Map<string, string>;
  initialScenario?: string;
  module: CatalogModule;
  serial: string | null;
  runs: LabRunning[];
  runBar: React.ReactNode;
  renderResult: (run: LabRun) => React.ReactNode;
}

function ActionPath({ actions, values, module }: { actions: CatalogAction[]; values?: Record<string, string>; module: CatalogModule }) {
  return (
    <ol aria-label={values ? "Scenario actions" : "Reusable actions"} className="divide-y divide-line">
      {actions.map((a, i) => {
        const uses = module.scenarios.filter((s) => s.actions.includes(a.id)).length;
        return (
          <li key={a.id + i} className="relative">
            {values && i < actions.length - 1 && <span className="absolute bottom-[-14px] left-[27px] top-8 w-px bg-line" />}
            <details className="group" open={i === 0 && !!values}>
              <summary className="focus-ring flex cursor-pointer list-none items-center gap-3 px-4 py-3 hover:bg-surface-2">
                <span className="relative grid size-[23px] shrink-0 place-items-center rounded-full bg-surface-2 font-mono text-[11px] text-accent ring-1 ring-line">{i + 1}</span>
                <span className="min-w-0 flex-1">
                  <span className="block break-words text-[13px] font-medium">{a.name}</span>
                  <span className="mt-0.5 flex flex-wrap items-center gap-1 text-[11px] text-muted">
                    {a.from}{a.from !== a.to && <><ArrowRight size={11} />{a.to}</>}
                  </span>
                </span>
                <span className="text-[11px] text-muted">{values ? a.steps.length + (a.steps.length === 1 ? " step" : " steps") : uses + (uses === 1 ? " scenario" : " scenarios")}</span>
                <ChevronRight size={14} className="shrink-0 text-muted transition-transform group-open:rotate-90" />
              </summary>
              <ul className="anim-view-enter space-y-2 pb-3 pl-[51px] pr-4">
                {a.steps.map((step, j) => {
                  const Icon = step.tap ? MousePointerClick : step.type_var ? Keyboard : Eye;
                  const expected = step.equals_var ? values?.[step.equals_var] ?? step.equals_var : step.equals;
                  return (
                    <li key={j} className="flex flex-wrap items-baseline gap-x-2 gap-y-1 text-[12px]">
                      <span className="flex items-center gap-1.5 font-medium"><Icon size={13} />{step.tap ? "Check and tap" : step.type_var ? "Type" : "Check"}</span>
                      {expected && <span className="break-all text-accent">“{expected}”</span>}
                      {step.type_var && <span className="break-all text-accent">{values?.[step.type_var] ?? step.type_var}</span>}
                      {module.inspect_only.includes(step.visible) && <span className="flex items-center gap-1 text-[11px] text-ok"><ShieldCheck size={12} />Check only</span>}
                      <code className="w-full break-all text-[11px] text-muted">{step.visible}</code>
                    </li>
                  );
                })}
              </ul>
            </details>
          </li>
        );
      })}
    </ol>
  );
}

function MapComparison({ ids, app }: { ids: string[]; app: string }) {
  const [requested, setRequested] = useState(false);
  const query = useScreenMap(app, false, requested);
  if (!requested && !query.data) {
    return <Button size="sm" onClick={() => setRequested(true)}>Compare with saved Screen Map</Button>;
  }
  if (query.isPending) return <span className="text-muted">Loading saved map…</span>;
  const map = query.data?.map;
  if (query.isError) return <span className="text-warn">Screen Map unavailable</span>;
  if (!map || map.app !== app) return null;
  if (!map.screens.some(isNamedVisit)) {
    return <span className="text-muted">No named screens recorded. Record a visit in Screen Map to compare IDs.</span>;
  }
  const rows = compareMap(ids, map);
  const missing = rows.filter((row) => !row.screens.length).length;
  const shared = rows.filter((row) => row.screens.length > 1).length;
  return (
    <details className="group w-full border-t border-line pt-2">
      <summary className="focus-ring flex cursor-pointer list-none flex-wrap items-center gap-x-3 gap-y-1">
        <span className="flex items-center gap-1 font-medium">
          <ChevronRight size={13} className="transition-transform group-open:rotate-90" />
          Screen Map · {ids.length} checked {ids.length === 1 ? "ID" : "IDs"}
        </span>
        <span className="text-muted">{ids.length - shared - missing} unique</span>
        <span className="text-muted">{shared} shared</span>
        <span className={missing ? "text-warn" : "text-muted"}>{missing} missing</span>
      </summary>
      <div className="anim-view-enter mt-2">
        <p className="text-[11px] text-muted">IDs confirmed in the last run compared with the current map. A match alone cannot confirm a screen visit.</p>
        <ul className="mt-1 divide-y divide-line">
          {rows.map(({ id, screens }) => (
            <li key={id} className="flex flex-wrap justify-between gap-x-4 gap-y-1 py-1.5 text-[11px]">
              <code className="break-all">{id}</code>
              <span className={screens.length ? "break-all text-muted" : "text-warn"}>{screens.join(" · ") || "Missing from named screens"}</span>
            </li>
          ))}
        </ul>
      </div>
    </details>
  );
}

function Scenario({ module, serial, selected, runs, renderResult, probes: outcomes }: Pick<Props, "probes" | "module" | "serial" | "runs" | "renderResult"> & { selected: CatalogScenario }) {
  const run = useLabCommand<{ file: string; revision: string; scenarios: string[]; serial: string; address: string; approveDraft?: boolean }>("lab_catalog_run");
  const [scope, setScope] = useState("single");
  const probe = outcomes?.get(module.file + "#" + selected.id);
  const groups = inspectionGroups(module, selected);
  const others = scope === "feature" ? groups.feature : scope === "module" ? groups.available : [];
  const scenarios = [selected.id, ...others.map((s) => s.id)];
  const inspect = selected.mode === "inspect";
  const fresh = module.fresh_install;
  const peer = runs[0];
  const parallel = module.parallelInstall && fresh && runs.length === 1 && peer.profile && !peer.exclusive
    && peer.catalog !== module.file && peer.profile.toLowerCase() !== fresh.avd.toLowerCase();
  const busy = runs.length > 0 && !parallel;
  const active = runs.some((r) => r.catalog === module.file && r.row === selected.id);
  const fixture = (module.local ?? module.cockpit)?.fixture;
  const target = fresh ? "" : serial;
  const actions = selected.actions.map((id) => module.actions.find((a) => a.id === id)!);
  const last = active && (fixture?.simulate_post || fixture?.draft_revision) ? null : selected.last;
  const open = useLabCommand<{ path: string }>("lab_open");
  const checked = checkedIds(actions, last);
  const baseline = last?.baseline;
  const probes = last?.attempt?.connectivity;
  const outbox = last?.androidOutbox;
  const delivery = last?.delivery;
  const recovery = delivery?.verified ? delivery.recovery : undefined;
  const simulation = baseline?.simulation;
  const draft = baseline?.draft;
  const counters = ["orders", "outbox", "pending", "enqueued"] as const;
  const activity = counters.some((key) => (draft?.after?.[key] ?? 0) > 0);
  const pins = Object.entries(fixture?.service_revisions ?? {});
  const versionsMatch = !pins.length || (Object.keys(baseline?.serviceRevisions ?? {}).length === pins.length
    && pins.every(([id, version]) => baseline?.serviceRevisions?.[id] === version));
  const verified = versionsMatch && (fixture?.draft_revision
    ? baseline?.verifiedAfter && baseline.fixture === fixture.id && baseline.environment === module.local?.environment
      && !last?.guard?.length && [draft?.before, draft?.after].every((s) =>
        s && (!selected.draft_only || s.routing === "draft-only") && s.revision === fixture.draft_revision && counters.every((key) => s[key] === 0)
        && (!fixture.scoped_draft || (s.runId && s.runId === last?.attempt?.id && last.folder?.split(/[\\/]/).pop() === s.runId)))
    : simulation?.verified ?? baseline?.verifiedAfter);
  const restart = fixture?.delivery?.restart_receiver;
  const secondExit = recovery?.afterAck;
  const restartAfterAck = fixture?.delivery?.restart_after_ack;
  const matchesExit = restartAfterAck
    ? secondExit?.receiverExitCode === 88 && secondExit.interruptedLookups > 0
      && secondExit.rows === 1 && secondExit.pending === 0 && secondExit.acknowledged === 1
    : !secondExit;
  const matchesMode = restart
    ? matchesExit && recovery?.receiverExitCode === 87 && simulation?.viaStatus && verified && delivery?.verified && delivery.afterRecovery === 1
    : fixture?.delivery?.recover_after_commit ? recovery?.workerExitCode === 86 : !recovery;
  const cancelled = versionsMatch && simulation?.cancelled && simulation.runId && baseline?.verifiedAfter && !last?.guard?.length
    && simulation.receiptId === null && simulation.pending === 0 && simulation.accepted === 0;
  return (
    <div className="anim-view-enter">
      <div className="mb-4 flex flex-wrap items-center gap-3 rounded-xl bg-surface px-4 py-4 ring-1 ring-line">
        <div className="min-w-[180px] flex-1">
          <div className="flex items-center gap-2 text-[11px] font-medium text-muted">
            {inspect ? <Eye size={14} /> : <MousePointerClick size={14} />}{inspect ? "Read only" : "Navigation"} · {selected.feature}
          </div>
          <h3 className="mt-1 text-[16px] font-semibold">{selected.name}</h3>
          <p className="mt-1 text-[12px] text-muted">{selected.requires}</p>
          {groups.available.length > 0 && (
            <div className="mt-3 max-w-[380px]">
              <Select label="Run scope" value={scope} disabled={busy || run.isPending} onChange={(e) => setScope(e.target.value)}>
                <option value="single">This scenario</option>
                {groups.feature.length > 0 && <option value="feature">{selected.feature} · {groups.feature.length + 1} checks on {groups.screen}</option>}
                {groups.available.length > groups.feature.length && <option value="module">Across features · {groups.available.length + 1} checks on {groups.screen}</option>}
              </Select>
            </div>
          )}
        </div>
        <div className="flex flex-col items-end gap-1.5">
          <Button icon={Play} variant="primary" disabled={(!fresh && !serial) || busy || run.isPending}
            onClick={() => target !== null && run.mutate({ serial: target, file: module.file, revision: module.revision, scenarios, approveDraft: selected.draft_only, address: module.cockpit ? loadDiscoveryAddress() : "" })}>
            {run.isPending ? "Checking…" : selected.draft_only ? "Approve isolation & run" : parallel ? "Run in parallel" : fresh ? "Run clean install" : others.length ? `Run ${scenarios.length} scenarios` : inspect ? "Run checks" : "Run scenario"}
          </Button>
          {!fresh && !others.length && <ReplayTrace catalog={{ file: module.file, revision: module.revision, scenario: selected.id }} />}
          <span className="text-[11px] text-muted">{fresh?.avd ?? (serial || "Select an Android device")}</span>
        </div>
        <div className="flex w-full flex-wrap items-center gap-2 border-t border-line pt-3 text-[12px]">
          {fresh ? (
            <div className="min-w-0 flex-1">
              <div className="font-medium">Temporary emulator · Build {fresh.version_code}</div>
              <div className="mt-1 break-all text-muted">{fresh.apk}</div>
              {!!fresh.required_packages?.length && <div className="mt-1 break-words text-muted">Required packages · {fresh.required_packages.join(", ")}</div>}
              {fresh.location && <div className="mt-1 text-muted">Test location · {fresh.location.latitude}, {fresh.location.longitude}</div>}
              {!!fresh.grant?.length && <div className="mt-1 break-words text-muted">Permissions · {fresh.grant.map((p) => p.replace("android.permission.", "")).join(", ")}</div>}
              <details className="mt-1 text-muted">
                <summary className="focus-ring cursor-pointer">Capture isolation</summary>
                This run uses its own capture and closes the emulator when finished. Other captures stay unchanged.
              </details>
            </div>
          ) : <span className="text-muted">Current session · No reset or sign-in</span>}
          {module.regressions?.includes(selected.id) && !selected.draft_only && !others.length &&
            <DraftRegression module={module} scenario={selected.id} busy={!!runs.length || run.isPending} />}
          {active && <span className="text-muted">{last ? "Previous attempt" : "In progress"}</span>}
          {!active && last && <BusinessChecks key={`checks-${last.startedAt}`} name={selected.name} run={last}
            probe={probe === "Fault detected" || probe === "Fault missed" || probe === "Wrong layer" || probe === "Inconclusive" ? probe : undefined} />}
          {(!active || last) && (probe && !active ? <span className="ml-auto inline-flex items-center gap-2"><ProbeStatus status={probe} />{last && seconds(last.durationMs)}</span> : <RunStatus last={last} />)}
          {last?.attempt && last.folder && (
            <div className="flex w-full flex-wrap items-center gap-2 text-muted">
              <Button icon={FolderOpen} onClick={() => open.mutate({ path: last.folder! })}>Run folder</Button>
              <span title={last.attempt.id}>{last.attempt.profile} · {last.attempt.serial || "Before boot"}</span>
              {open.error != null && <ErrorBox message={qError(open.error) ?? "Cannot open folder"} compact />}
            </div>
          )}
          {last && fixture?.connectivity_service && (
            <div className="flex w-full flex-wrap items-center gap-1.5 text-muted tabular-nums">
              <span className="text-warn">Simulated Android connectivity</span>
              {probes ? (
                <>
                  <span>{probes.wifi && "Wi-Fi · "}Network {probes.previousNetwork != null && `${probes.previousNetwork} → `}{probes.network}</span>
                  <span>Local probes · HTTP {probes.http} · HTTPS {probes.https}</span>
                </>
              ) : <span>Probes unverified · Rerun clean install</span>}
            </div>
          )}
          {baseline && (
            <span className={clsx("flex w-full flex-wrap items-center gap-1.5", cancelled ? "text-muted" : verified ? "text-ok" : "text-danger")}>
              {verified || cancelled ? <ShieldCheck size={14} /> : <CircleAlert size={14} />}
              {!versionsMatch ? "Service revisions unverified" : fixture?.draft_revision
                ? verified ? "Draft counters verified" : activity ? "Unexpected draft activity" : "Draft counters unverified"
                : simulation
                ? cancelled ? "Submission cancelled · Receiver queue empty · No receipt" : verified ? simulation.viaStatus ? "POST interrupted · Receipt recovered by GET" : "Local submission verified" : "Local submission unverified"
                : verified ? "Fixture verified after last run" : "Fixture check failed after last run"}
              <span className="text-muted">{baseline.environment} · {baseline.fixture}</span>
              {verified && selected.draft_only && <span>Draft-only routing verified for this run</span>}
              {draft && fixture?.draft_revision && (
                <span className="flex w-full flex-wrap gap-x-4 gap-y-1 text-muted tabular-nums">
                  {counters.map((key) => (
                    <span key={key} className={clsx("capitalize", (draft.after?.[key] ?? 0) > 0 && "font-semibold text-danger")}>
                      {key} {draft.before?.[key] ?? "—"} → {draft.after?.[key] ?? "—"}
                    </span>
                  ))}
                </span>
              )}
              {verified && simulation?.runId && <span>Receipt matched · Receiver queue empty</span>}
              {simulation?.runId && <span className="font-mono text-muted" title={simulation.runId}>Run {simulation.runId.slice(0, 8)}</span>}
              {simulation?.receiptId && <span className="font-mono text-muted" title={simulation.receiptId}>Receipt {simulation.receiptId.slice(0, 8)}</span>}
            </span>
          )}
          {fresh?.outbox && (
            <div className="flex w-full flex-wrap items-center gap-1.5">
              <span className={clsx("flex items-center gap-1.5 font-medium", !last ? "text-muted" : outbox?.verified ? "text-ok" : "text-danger")}>
                {last && (outbox?.verified ? <ShieldCheck size={14} /> : <CircleAlert size={14} />)}
                Android outbox{last && (outbox?.verified ? " verified" : " unverified")}
              </span>
              <span className="break-all text-muted">{fresh.outbox.database} · {fresh.outbox.table}</span>
              {outbox && <span className="tabular-nums">Before {outbox.before ?? "—"} · Sending {outbox.during ?? "—"} · After {outbox.after ?? "—"}</span>}
              {fresh.outbox.restart_client && <span>{outbox?.relaunched ? "App reopened with one pending order" :
                last ? "App restart unverified" : "Restart app after the interrupted receipt lookup"}</span>}
              {outbox?.error && <span className="w-full break-words text-danger">{outbox.error}</span>}
            </div>
          )}
          {fixture?.delivery && (
            <div className="flex w-full flex-wrap items-center gap-x-4 gap-y-1 border-t border-line pt-2 tabular-nums">
              {delivery?.verified && matchesMode ? (
                <>
                  {recovery && secondExit ? (
                    <div className="w-full rounded-lg bg-surface-2 px-3 py-2">
                      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 font-medium text-ok">
                        <ShieldCheck size={14} />Two receiver exits verified
                        <span>{recovery.recoveryWrites} new orders during recovery</span>
                      </div>
                      <ol className="mt-2 flex flex-wrap gap-x-5 gap-y-2">
                        <li className="flex-1 basis-44">
                          <div className="font-medium">1 · Exit after PostgreSQL commit</div>
                          <span className="text-muted">{recovery.pendingAtExit} pending · {recovery.acknowledgedAtExit} acknowledged</span>
                        </li>
                        <li className="flex-1 basis-44">
                          <div className="font-medium">2 · Exit after Redis acknowledgement</div>
                          <span className="text-muted">{secondExit.pending} pending · {secondExit.acknowledged} acknowledged</span>
                        </li>
                        <li className="flex-1 basis-44">
                          <div className="font-medium">3 · Original receipt recovered</div>
                          <span className="text-muted">Interrupted GETs · {secondExit.interruptedLookups}</span>
                        </li>
                      </ol>
                    </div>
                  ) : recovery && (
                    <div className="flex w-full flex-wrap items-center gap-x-3 gap-y-1 rounded-lg bg-surface-2 px-3 py-2">
                      <span className="flex items-center gap-1.5 font-medium text-ok"><ShieldCheck size={14} />{restart ? "Receiver restart verified" : "Recovery verified"}</span>
                      <span>At {restart ? "receiver" : "worker"} exit · {recovery.rowsAtExit} order · {recovery.pendingAtExit} pending · {recovery.acknowledgedAtExit} acknowledged</span>
                      <ArrowRight size={14} className="text-muted" />
                      <span>Replacement · {recovery.acknowledgedAfter} acknowledged · {recovery.recoveryWrites} new orders</span>
                    </div>
                  )}
                  <span className="flex items-center gap-1.5 text-ok"><ShieldCheck size={14} />
                    Orders · {delivery.before} → {delivery.committed} → {restart ? delivery.afterRecovery : delivery.afterRetry} after {restart ? "restart" : "retry"}
                  </span>
                  <span>External queue · {delivery.externalQueue.acknowledged}/{delivery.externalQueue.enqueued} acknowledged · {delivery.externalQueue.pending} pending</span>
                  {restart ? <span>No repeat POST during {delivery.observedMs / 1000} s</span> : <>
                    <span>Redelivery · {delivery.externalQueue.retryAfterMs} ms · {delivery.externalQueue.retryWrites} new rows</span>
                    <span>Android retry blocked · {delivery.blockedAfterMs} ms into {delivery.observedMs} ms</span>
                  </>}
                </>
              ) : last ? (
                <span className="flex gap-1.5 text-danger"><CircleAlert size={14} />Delivery unverified · {delivery && !delivery.verified ? delivery.error : "Missing evidence"}</span>
              ) : (
                <span className="text-muted">
                  {restartAfterAck ? "Interrupt the POST after commit and the status GET after Redis acknowledgement"
                    : restart ? "Restart receiver after commit and check order status" : fixture.delivery.recover_after_commit ? "Worker interruption after commit, before queue acknowledgement" : "Order and external queue checks"}
                  {" · "}Watch for retries for {fixture.delivery.observe_ms / 1000} s
                </span>
              )}
            </div>
          )}
          {checked.length > 0 && <MapComparison key={last?.startedAt} ids={checked} app={module.app} />}
        </div>
      </div>
      {run.error != null && <ErrorBox message={qError(run.error) ?? "Could not run scenario"} compact className="mb-4" />}
      {others.length > 0 && (
        <section className="anim-view-enter mb-4 divide-y divide-line overflow-hidden rounded-xl bg-surface text-[12px] ring-1 ring-line">
          <h4 className="px-4 py-2.5 font-semibold">Also running on {groups.screen}</h4>
          {others.map((scenario) => (
            <details key={scenario.id}>
              <summary className="focus-ring cursor-pointer px-4 py-3 hover:bg-surface-2">
                <span className="font-medium">{scenario.name}</span>
                <span className="mt-1 flex flex-wrap items-center gap-2 text-muted">{scenario.requires}<RunStatus last={scenario.last} /></span>
              </summary>
              <ActionPath actions={scenario.actions.map((id) => module.actions.find((a) => a.id === id)!)} values={scenario.values} module={module} />
              {scenario.last && <div className="px-4 pb-2">{renderResult(scenario.last)}</div>}
            </details>
          ))}
        </section>
      )}
      {fixture ? (
        <p className="mb-4 flex items-center gap-2 text-[12px] text-muted">
          <ShieldCheck size={15} className="shrink-0 text-accent" />
          Lab checks the fixture before and after the run. {fixture.simulate_post
            ? module.local
              ? "The receiver must confirm this run’s receipt and an empty queue. Stopping cannot undo an accepted submission."
              : "One local simulation receipt is required. Lab checks the intercepted response and discards the temporary session."
            : fixture.post_reads?.length
            ? "The proxy allows local GET requests and the verified POST queries listed above."
            : "Only GET requests to selected local services can pass through the proxy."}
        </p>
      ) : !inspect && <p className="mb-4 text-[12px] text-warn">{module.local ? "Lab checks the connected routes and restricts captured requests to local reads." : "Cockpit is checked again before navigation. Other traffic may still reach external services."}</p>}
      <section className="mb-4 overflow-hidden rounded-xl bg-surface ring-1 ring-line">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-2.5 text-[12px]">
          <strong className="font-semibold">Action path</strong>
          <span className="flex flex-wrap items-center gap-1.5 text-muted">{actions[0].from} <ArrowRight size={13} /> {actions[actions.length - 1]?.to}</span>
        </div>
        <ActionPath actions={actions} values={selected.values} module={module} />
      </section>
      {last && last.attempt?.status !== "stopped" && renderResult(last)}
    </div>
  );
}

function verdict(last?: LabRun | null) {
  if (last?.attempt?.status === "stopped") return "Stopped";
  if (last?.businessIncomplete) return "Incomplete";
  return last ? last.ok ? "Passed" : "Failed" : "Not run";
}

function RunStatus({ last }: { last?: LabRun | null }) {
  const stopped = last?.attempt?.status === "stopped";
  const duration = last?.attempt ? last.attempt.finishedAt - last.attempt.startedAt : last?.durationMs;
  return (
    <span className={clsx("ml-auto flex items-center gap-1", !last || stopped ? "text-muted" : last.businessIncomplete ? "text-warn" : last.ok ? "text-ok" : "text-danger")}>
      {last ? <>{!stopped && (last.ok ? <CheckCircle2 size={14} /> : <CircleAlert size={14} />)}{verdict(last)} · {seconds(duration ?? 0)}</> : "Not run yet"}
    </span>
  );
}

export function ServiceStatus({ module, busy }: { module: CatalogModule; busy: boolean }) {
  const query = useRouteFiles();
  const reload = useReloadRoutes();
  const connect = useConnect((s) => s.openForLab);
  const choose = useConnect((s) => s.chooseFile);
  const spec = module.local ?? module.cockpit;
  if (!spec) return null;
  const ready = query.isSuccess && !query.isPlaceholderData;
  const matches = ready ? query.data.filter((file) => file.name === spec.environment) : [];
  const file = matches.length === 1 ? matches[0] : undefined;
  const missing = spec.services.filter((id) => !file?.routes.some((route) => route.id === id));
  const locked = busy || reload.isPending;
  return (
    <section className="mb-4 flex flex-wrap items-center gap-2 rounded-xl bg-surface px-4 py-3 ring-1 ring-line">
      <Server size={16} className="text-muted" />
      <div className="min-w-[150px] flex-1">
        <h3 className="text-[13px] font-medium">{module.local ? "Local routes" : "Cockpit · External"} · {spec.environment}</h3>
        <details className="mt-1 text-[12px] text-muted"><summary className="focus-ring cursor-pointer">Service versions</summary>
        <p className="mt-0.5 break-words">
          {spec.services.map((id) => spec.fixture?.service_revisions ? `${id} @ ${spec.fixture.service_revisions[id]}` : id).join(" · ")}
        </p></details>
        {spec.fixture && <p className="mt-1 text-[12px] font-medium text-accent">Required fixture · {spec.fixture.id}</p>}
        {spec.fixture?.draft_revision && (
          <p className="mt-1 text-[12px] text-muted">Draft revision · {spec.fixture.draft_revision} · Requires zero orders and no queue activity{spec.fixture.scoped_draft && " · Separate counters per run"}</p>
        )}
        {spec.fixture?.connectivity_service && (
          <p className="mt-1 text-[12px] font-medium text-warn">
            Simulated Android connectivity · {spec.fixture.connectivity_service}
          </p>
        )}
        {spec.fixture?.post_reads?.map((read) => (
          <code className="mt-1 block break-all text-[11px] text-muted" key={read.service + read.path}>
            POST {read.path} · {read.service}
          </code>
        ))}
        {spec.fixture?.simulate_post && (
          <p className="mt-2 break-all text-[12px] font-medium text-warn">
            Local simulation · POST {spec.fixture.simulate_post.path} · {spec.fixture.simulate_post.service}
          </p>
        )}
      </div>
      {module.local && matches.length > 1 ? (
        <Button size="sm" onClick={() => useTraffic.getState().setActiveView("routes")}>Review routes</Button>
      ) : module.local ? (
        <Button size="sm" disabled={locked} onClick={file ? () => reload.mutate() : choose}>
          {file ? "Reload routes" : "Choose route file"}
        </Button>
      ) : <Button size="sm" disabled={locked} onClick={() => connect(spec.environment)}>Connect services</Button>}
      <CheckServices key={`${query.dataUpdatedAt}-${locked}`} module={module} busy={locked} />
      {module.local && query.isError && <ErrorBox compact message={qError(query.error) ?? "Could not read connected routes"} />}
      {module.local && ready && (
        <p className="w-full break-words text-[12px] text-muted" role="status">
          {matches.length > 1 ? "Multiple route files have this name. Choose a unique name in Routes."
            : !file ? `Connect the ${spec.environment} route file.`
            : file.error || <>{spec.services.length - missing.length} of {spec.services.length} routes connected
              {missing.length > 0 && <span className="text-warn"> · Missing {missing.join(", ")}</span>}</>}
        </p>
      )}
      <details className="w-full border-t border-line pt-2 text-[12px] text-muted">
        <summary className="focus-ring cursor-pointer">Protected paths during {spec.fixture ? "runs" : "navigation"} · {module.block.length}</summary>
        {module.block.map((path) => <code className="mt-1 block break-all" key={path}>{path}</code>)}
      </details>
    </section>
  );
}

function CheckServices({ module, busy }: { module: CatalogModule; busy: boolean }) {
  const check = useLabCommand<{ file: string; revision: string; address: string }, string>("lab_catalog_check");
  return (
    <>
      <Button size="sm" disabled={busy || check.isPending} onClick={() => check.mutate({ file: module.file, revision: module.revision, address: module.cockpit ? loadDiscoveryAddress() : "" })}>
        {check.isPending ? "Checking…" : "Check services"}
      </Button>
      {check.isSuccess && <p className="w-full text-[12px] text-ok" role="status">{(module.local ?? module.cockpit)?.fixture ? "Services and fixture verified" : "Local services ready"} · {check.data}</p>}
      {check.error != null && <ErrorBox className="w-full" compact message={qError(check.error) ?? "Check failed"} />}
    </>
  );
}

export function CatalogPanel({ title, probes, initialScenario, module, serial, runs, runBar, renderResult }: Props) {
  const [tab, setTab] = useState<"scenarios" | "actions">(module.scenarios.length ? "scenarios" : "actions");
  const [current, setCurrent] = useState(initialScenario ?? module.scenarios[0]?.id);
  const [editor, setEditor] = useState<"scenario" | "action" | null>(null);
  const query = useQueryClient();
  const open = useLabCommand<{ path: string }>("lab_open");
  const selected = module.scenarios.find((s) => s.id === current) ?? module.scenarios[0];
  const features = [...new Set(module.scenarios.map((s) => s.feature))];
  const active = runs.filter(isRunActive);
  const running = runs.find((r) => r.catalog === module.file);
  return (
    <div className="anim-view-enter min-w-0 flex-1 overflow-auto px-6 py-5">
      {runBar}
      <div className="mb-4 flex flex-wrap items-center gap-2">
        <div className="min-w-0 flex-1">
          <h2 className="break-words text-[18px] font-semibold">{title ?? module.name}</h2>
          <p className="mt-1 truncate font-mono text-[11px] text-muted">{module.app}{module.version_name && " · " + module.version_name}</p>
        </div>
        <Button icon={RefreshCw} size="icon" aria-label="Refresh catalog" title="Refresh catalog" onClick={() => void query.invalidateQueries({ queryKey: labQueryKey })} />
        <Button icon={FileCode2} onClick={() => open.mutate({ path: module.file })}>Open definition</Button>
      </div>
      {open.error != null && <ErrorBox message={qError(open.error) ?? "Cannot open file"} compact />}
      {running?.done && running.catalog === module.file && running.error && <ErrorBox className="mb-4" message={running.error} compact />}
      <ServiceStatus key={module.file + module.revision} module={module} busy={active.length > 0} />
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
        <SegmentedControl ariaLabel="Catalog view" value={tab} onChange={setTab}
          options={[{ value: "scenarios", label: "Scenarios · " + module.scenarios.length }, { value: "actions", label: "Actions · " + module.actions.length }]} />
        <Button icon={Plus} disabled={active.length > 0 || (tab === "scenarios" && !module.actions.length)} onClick={() => setEditor(tab === "scenarios" ? "scenario" : "action")}>
          {tab === "scenarios" ? "Compose scenario" : "New action"}
        </Button>
      </div>
      {tab === "actions" ? (
        <section className="anim-view-enter rounded-xl bg-surface ring-1 ring-line">
          <RecordedAction key={module.revision} module={module} serial={serial} busy={active.length > 0} />
          {module.actions.length ? <ActionPath actions={module.actions} module={module} /> : <p className="p-4 text-[13px] text-muted">Create an action with a testID from Screen map to start your catalog.</p>}
        </section>
      ) : selected ? (
        <>
          {module.scenarios.length > 1 && <div className="mb-3">
            <Select aria-label="Choose a scenario" value={selected.id} onChange={(e) => setCurrent(e.target.value)}>
              {features.map((feature) => (
                <optgroup key={feature} label={feature}>
                  {module.scenarios.filter((s) => s.feature === feature).map((s) => (
                    <option value={s.id} key={s.id}>
                      {s.name} · {s.mode === "inspect" ? "Read only" : "Navigation"} · {running?.row === s.id && !running.done
                        ? running.stopped ? "Stopping" : "Running"
                        : probes?.get(module.file + "#" + s.id) ?? verdict(s.last)}
                    </option>
                  ))}
                </optgroup>
              ))}
            </Select>
          </div>}
          <Scenario probes={probes} key={selected.id + module.revision} module={module} selected={selected} serial={serial} runs={active} renderResult={renderResult} />
        </>
      ) : <p className="text-[13px] text-muted">{module.actions.length ? "Compose your first scenario from the actions in this module." : "Add an action before composing a scenario."}</p>}
      {editor === "scenario" && <NewScenario module={module} onClose={() => setEditor(null)} onSaved={(id) => { setCurrent(id); setEditor(null); }} />}
      {editor === "action" && <NewAction module={module} onClose={() => setEditor(null)} onSaved={() => setEditor(null)} />}
    </div>
  );
}
