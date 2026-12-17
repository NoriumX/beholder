import { useState } from "react";
import clsx from "clsx";
import { useQueryClient } from "@tanstack/react-query";
import { ArrowRight, CheckCircle2, ChevronRight, CircleAlert, Eye, FileCode2, Keyboard, MousePointerClick, Play, Plus, RefreshCw, Server, ShieldCheck } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Select } from "../../components/ui/Select";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { loadDiscoveryAddress } from "../../lib/prefs";
import { qError } from "../../lib/query";
import { labQueryKey, useLabCommand } from "../../queries/lab";
import { useScreenMap } from "../../queries/screenmap";
import { useConnect } from "../routes/connectStore";
import { NewAction, NewScenario } from "./CatalogEditors";
import { isRunActive, seconds } from "./summary";
import { checkedIds, compareMap, inspectionGroups, type CatalogAction, type CatalogModule, type CatalogScenario } from "./catalog";
import type { LabRun, LabRunning } from "./types";

interface Props {
  module: CatalogModule;
  serial: string | null;
  running: LabRunning | null;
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

function Scenario({ module, serial, selected, busy, renderResult }: Pick<Props, "module" | "serial" | "renderResult"> & { selected: CatalogScenario; busy: boolean }) {
  const run = useLabCommand<{ file: string; revision: string; scenarios: string[]; serial: string; address: string }>("lab_catalog_run");
  const [scope, setScope] = useState("single");
  const groups = inspectionGroups(module, selected);
  const others = scope === "feature" ? groups.feature : scope === "module" ? groups.available : [];
  const scenarios = [selected.id, ...others.map((s) => s.id)];
  const inspect = selected.mode === "inspect";
  const fresh = module.fresh_install;
  const target = fresh ? "" : serial;
  const actions = selected.actions.map((id) => module.actions.find((a) => a.id === id)!);
  const last = selected.last;
  const checked = checkedIds(actions, last);
  const baseline = last?.baseline;
  const verified = baseline?.simulation?.verified ?? baseline?.verifiedAfter;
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
            onClick={() => target !== null && run.mutate({ serial: target, file: module.file, revision: module.revision, scenarios, address: loadDiscoveryAddress() })}>
            {run.isPending ? "Checking…" : fresh ? "Run clean install" : others.length ? `Run ${scenarios.length} scenarios` : inspect ? "Run checks" : "Run scenario"}
          </Button>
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
              <div className="mt-1 text-muted">Lab closes this instance after the run. Existing installations stay untouched.</div>
            </div>
          ) : <span className="text-muted">Current session · No reset or sign-in</span>}
          <RunStatus last={last} />
          {baseline && (
            <span className={clsx("flex w-full flex-wrap items-center gap-1.5", verified ? "text-ok" : "text-danger")}>
              {verified ? <ShieldCheck size={14} /> : <CircleAlert size={14} />}
              {baseline.simulation
                ? verified ? "Local submission verified" : "Local submission unverified"
                : verified ? "Fixture verified after last run" : "Fixture check failed after last run"}
              <span className="text-muted">{baseline.environment} · {baseline.fixture}</span>
              {baseline.androidConnectivity === "simulated" && <span className="text-warn">Simulated Android connectivity</span>}
            </span>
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
      {module.cockpit?.fixture ? (
        <p className="mb-4 flex items-center gap-2 text-[12px] text-muted">
          <ShieldCheck size={15} className="shrink-0 text-accent" />
          Lab checks the fixture before and after the run. {module.cockpit.fixture.simulate_post
            ? "One local simulation receipt is required. Lab checks the intercepted response and discards the temporary session."
            : module.cockpit.fixture.post_reads?.length
            ? "The proxy allows local GET requests and the verified POST queries listed above."
            : "Only GET requests to selected local services can pass through the proxy."}
        </p>
      ) : !inspect && <p className="mb-4 text-[12px] text-warn">Cockpit is checked again before navigation. Other traffic may still reach external services.</p>}
      <section className="mb-4 overflow-hidden rounded-xl bg-surface ring-1 ring-line">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-2.5 text-[12px]">
          <strong className="font-semibold">Action path</strong>
          <span className="flex flex-wrap items-center gap-1.5 text-muted">{actions[0].from} <ArrowRight size={13} /> {actions[actions.length - 1]?.to}</span>
        </div>
        <ActionPath actions={actions} values={selected.values} module={module} />
      </section>
      {last && renderResult(last)}
    </div>
  );
}

function RunStatus({ last }: { last?: LabRun | null }) {
  return (
    <span className={clsx("ml-auto flex items-center gap-1", last ? last.ok ? "text-ok" : "text-danger" : "text-muted")}>
      {last ? <>{last.ok ? <CheckCircle2 size={14} /> : <CircleAlert size={14} />}{last.ok ? "Passed" : "Failed"} · {seconds(last.durationMs)}</> : "Not run yet"}
    </span>
  );
}

function CockpitStatus({ module }: { module: CatalogModule }) {
  const check = useLabCommand<{ file: string; revision: string; address: string }, string>("lab_catalog_check");
  const connect = useConnect((s) => s.open);
  if (!module.cockpit) return null;
  return (
    <section className="mb-4 flex flex-wrap items-center gap-2 rounded-xl bg-surface px-4 py-3 ring-1 ring-line">
      <Server size={16} className="text-muted" />
      <div className="min-w-[150px] flex-1">
        <h3 className="text-[13px] font-medium">Cockpit · {module.cockpit.environment}</h3>
        <p className="mt-0.5 break-words text-[11px] text-muted">{module.cockpit.services.join(" · ")}</p>
        {module.cockpit.fixture && <p className="mt-1 text-[12px] font-medium text-accent">Required fixture · {module.cockpit.fixture.id}</p>}
        {module.cockpit.fixture?.connectivity_service && (
          <p className="mt-1 text-[12px] font-medium text-warn">
            Simulated Android connectivity · {module.cockpit.fixture.connectivity_service}
          </p>
        )}
        {module.cockpit.fixture?.post_reads?.map((read) => (
          <code className="mt-1 block break-all text-[11px] text-muted" key={read.service + read.path}>
            POST {read.path} · {read.service}
          </code>
        ))}
        {module.cockpit.fixture?.simulate_post && (
          <p className="mt-2 break-all text-[12px] font-medium text-warn">
            Local simulation · POST {module.cockpit.fixture.simulate_post.path} · {module.cockpit.fixture.simulate_post.service}
          </p>
        )}
      </div>
      <Button size="sm" onClick={connect}>Connect services</Button>
      <Button size="sm" disabled={check.isPending} onClick={() => check.mutate({ file: module.file, revision: module.revision, address: loadDiscoveryAddress() })}>
        {check.isPending ? "Checking…" : "Check services"}
      </Button>
      {check.isSuccess && <p className="w-full text-[12px] text-ok" role="status">{module.cockpit.fixture ? "Services and fixture verified" : "Local services ready"} · {check.data}</p>}
      {check.error != null && <ErrorBox className="w-full" compact message={qError(check.error) ?? "Check failed"} />}
      <details className="w-full border-t border-line pt-2 text-[12px] text-muted">
        <summary className="focus-ring cursor-pointer">Protected paths during {module.cockpit.fixture ? "runs" : "navigation"} · {module.block.length}</summary>
        {module.block.map((path) => <code className="mt-1 block break-all" key={path}>{path}</code>)}
      </details>
    </section>
  );
}

export function CatalogPanel({ module, serial, running, runBar, renderResult }: Props) {
  const [tab, setTab] = useState<"scenarios" | "actions">(module.scenarios.length ? "scenarios" : "actions");
  const [current, setCurrent] = useState(module.scenarios[0]?.id);
  const [editor, setEditor] = useState<"scenario" | "action" | null>(null);
  const query = useQueryClient();
  const open = useLabCommand<{ path: string }>("lab_open");
  const selected = module.scenarios.find((s) => s.id === current) ?? module.scenarios[0];
  const features = [...new Set(module.scenarios.map((s) => s.feature))];
  const busy = isRunActive(running);
  return (
    <div className="anim-view-enter min-w-0 flex-1 overflow-auto px-6 py-5">
      {runBar}
      <div className="mb-4 flex flex-wrap items-center gap-2">
        <div className="min-w-0 flex-1">
          <h2 className="break-words text-[18px] font-semibold">{module.name}</h2>
          <p className="mt-1 truncate font-mono text-[11px] text-muted">{module.app}{module.version_name && " · " + module.version_name}</p>
        </div>
        <Button icon={RefreshCw} size="icon" aria-label="Refresh catalog" title="Refresh catalog" onClick={() => void query.invalidateQueries({ queryKey: labQueryKey })} />
        <Button icon={FileCode2} onClick={() => open.mutate({ path: module.file })}>Open definition</Button>
      </div>
      {open.error != null && <ErrorBox message={qError(open.error) ?? "Cannot open file"} compact />}
      {running?.done && running.catalog === module.file && running.error && <ErrorBox className="mb-4" message={running.error} compact />}
      <CockpitStatus key={module.revision} module={module} />
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
        <SegmentedControl ariaLabel="Catalog view" value={tab} onChange={setTab}
          options={[{ value: "scenarios", label: "Scenarios · " + module.scenarios.length }, { value: "actions", label: "Actions · " + module.actions.length }]} />
        <Button icon={Plus} disabled={busy || (tab === "scenarios" && !module.actions.length)} onClick={() => setEditor(tab === "scenarios" ? "scenario" : "action")}>
          {tab === "scenarios" ? "Compose scenario" : "New action"}
        </Button>
      </div>
      {tab === "actions" ? (
        <section className="anim-view-enter rounded-xl bg-surface ring-1 ring-line">
          {module.actions.length ? <ActionPath actions={module.actions} module={module} /> : <p className="p-4 text-[13px] text-muted">Create an action with a testID from Screen map to start your catalog.</p>}
        </section>
      ) : selected ? (
        <>
          <div className="mb-3">
            <Select aria-label="Choose a scenario" value={selected.id} onChange={(e) => setCurrent(e.target.value)}>
              {features.map((feature) => (
                <optgroup key={feature} label={feature}>
                  {module.scenarios.filter((s) => s.feature === feature).map((s) => (
                    <option value={s.id} key={s.id}>{s.name} · {s.mode === "inspect" ? "Read only" : "Navigation"} · {s.last ? s.last.ok ? "Passed" : "Failed" : "Not run"}</option>
                  ))}
                </optgroup>
              ))}
            </Select>
          </div>
          <Scenario key={selected.id + module.revision} module={module} selected={selected} serial={serial} busy={busy} renderResult={renderResult} />
        </>
      ) : <p className="text-[13px] text-muted">{module.actions.length ? "Compose your first scenario from the actions in this module." : "Add an action before composing a scenario."}</p>}
      {editor === "scenario" && <NewScenario module={module} onClose={() => setEditor(null)} onSaved={(id) => { setCurrent(id); setEditor(null); }} />}
      {editor === "action" && <NewAction module={module} onClose={() => setEditor(null)} onSaved={() => setEditor(null)} />}
    </div>
  );
}
