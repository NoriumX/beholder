import { useState } from "react";
import clsx from "clsx";
import {
  Activity, ArrowUpRight, Bot, Boxes, ChartNoAxesCombined, ChevronRight, CircleCheck, CopyPlus,
  Database, Eye, FlaskConical, Globe, Layers, MousePointerClick, Network, Plus, Settings2, Smartphone,
  SquareDashedMousePointer, Waypoints, Workflow,
} from "lucide-react";
import { Button, type ButtonIcon } from "../../components/ui/Button";
import { Select } from "../../components/ui/Select";
import { useLabArgent } from "../../queries/lab";
import type { View } from "../../store/traffic";
import { CanvasBoard } from "../canvas/CanvasBoard";
import { PreviewButton } from "./PreviewCanvas";
import { ServiceStatus } from "./CatalogPanel";
import { colors, time } from "./CoverageCanvas";
import { useLabHistory } from "./CoveragePanel";
import { actionMode, type CatalogAction } from "./catalog";
import { coverage, statuses, type CoverageCase, type Destination } from "./coverage";
import { ScenarioDiscovery, type Candidate } from "./ScenarioDiscovery";
import { proposalBusy, type Proposal } from "./proposals";
import type { Lab } from "./types";
import "./overview.css";

export type OverviewTarget = Destination | { kind: "coverage" } | { kind: "proposal"; id: string }
  | { kind: "compose"; id: string; template?: string; suggestion?: Candidate };

interface Props {
  lab: Lab;
  serial: string | null;
  proposals: Proposal[];
  proposalError: boolean;
  open: (target: OverviewTarget) => void;
  view: (view: View) => void;
  library: () => void;
  setup: () => void;
  createModule: () => void;
}

function Title({ icon: Icon, children }: { icon: ButtonIcon; children: string }) {
  return <h2 className="flex items-center gap-2 text-[14px] font-semibold tracking-tight">
    <Icon size={16} />{children}
  </h2>;
}

function Progress({ cases, open }: { cases: CoverageCase[]; open: () => void }) {
  const passed = cases.filter((c) => c.state === "passed").length;
  const attention = cases.filter((c) => ["failed", "blocked", "mixed", "stale"].includes(c.state)).length;
  return <button type="button" className="lab-progress focus-ring relative flex flex-col justify-between overflow-hidden text-left text-white" onClick={open}>
    <svg viewBox="0 0 230 170" className="pointer-events-none absolute right-0 top-0 h-full" aria-hidden="true">
      {Array.from({ length: 24 }, (_, i) => <path key={i} d={`M40 ${56+i*3} Q100 ${190-i*3} 148 ${60+i*3} T265 ${14+i*3}`}
        stroke="white" opacity={0.1+i/56} strokeDasharray="0.1 7" strokeWidth="1.8" strokeLinecap="round" fill="none" />)}
    </svg>
    <span className="relative flex w-full items-center gap-2 font-medium"><CircleCheck size={16} />Scenarios passed<ArrowUpRight className="ml-auto" size={16} /></span>
    <span className="relative text-[38px] font-medium leading-tight tracking-[-.055em]">{cases.length ? <>{passed}<span className="text-[21px] tracking-tight text-white/80"> / {cases.length}</span></> : "Start testing"}</span>
    <span className="relative">{cases.length ? `${attention} ${attention === 1 ? "needs" : "need"} review · ${cases.filter(c => c.state === "untested").length} not run` : "Open coverage to track your first case"}</span>
  </button>;
}

function Durations({ cases, open }: { cases: CoverageCase[]; open: (target: OverviewTarget) => void }) {
  const runs = cases.filter((c) => c.evidence.run).slice(0, 18);
  const max = Math.max(1, ...runs.map((c) => c.evidence.run!.durationMs));
  return <section className="flex flex-col justify-between gap-2">
    <Title icon={Activity}>Run duration</Title>
    {runs.length ? <>
      <div className="flex flex-wrap items-baseline gap-x-2">
        <span className="text-[25px] font-medium tracking-tight">{time(runs[0].evidence.run!.durationMs)}</span>
        <span className="truncate text-muted">Latest · {runs[0].name}</span>
      </div>
      <div className="flex h-11 items-end gap-1">
        {[...runs].reverse().map(({ id, name, state, target, evidence }) => {
          const title = `${name} · ${statuses[state]} · ${time(evidence.run!.durationMs)}`;
          return <button type="button" key={id} aria-label={title} title={title} onClick={() => open(target)}
            className="focus-ring group flex h-full max-w-8 flex-1 items-end rounded-sm bg-surface-2">
            <span className={clsx("w-full rounded-sm group-hover:brightness-110", state === "passed" ? "bg-accent" : colors[state])}
              style={{ height: Math.max(7, evidence.run!.durationMs / max * 100) + "%" }} />
          </button>;
        })}
      </div>
      <span className="text-[11px] text-muted">Last result per scenario · Oldest to newest</span>
    </> : <p className="my-auto leading-relaxed text-muted">Run a scenario to see its duration. Open coverage to compare runs with matching conditions.</p>}
  </section>;
}

function Journey({ actions }: { actions: CatalogAction[] }) {
  const [index, setIndex] = useState(0);
  const selected = actions[index] ?? actions[0];
  const items = actions.map((action, i) => {
    const navigate = actionMode([action]) === "navigate";
    const Icon = navigate ? MousePointerClick : Eye;
    return {
      id: String(i), x: (i % 4) * 232, y: Math.floor(i / 4) * 170 + (i % 2) * 30, width: 188, height: 86,
      content: <button type="button" aria-pressed={i === index} onClick={() => setIndex(i)}
        className={clsx("focus-ring flex h-full w-full cursor-[inherit] flex-col justify-between rounded-xl border bg-surface p-3 text-left shadow-sm",
          i === index ? "border-accent ring-4 ring-accent/10" : "border-line")}>
        <span className="flex items-center gap-1.5 text-[11px] text-muted"><Icon size={13} className="text-accent" />{i + 1} · {navigate ? "Interact" : "Check"}</span>
        <strong className="w-full truncate text-[13px]">{action.name}</strong>
        <span className="w-full truncate text-muted">{action.from} → {action.to}</span>
      </button>,
    };
  });
  return <>
    <div className="flex min-h-[235px] flex-1 overflow-hidden rounded-xl border border-line">
      <CanvasBoard items={items} links={items.slice(1).map((n, i) => ({ from: String(i), to: n.id }))} selected={String(index)} />
    </div>
    {selected && <p className="break-words text-muted"><strong className="text-txt">{selected.name}</strong> · {selected.steps.length} {selected.steps.length === 1 ? "UI step" : "UI steps"} · {selected.from} → {selected.to}</p>}
  </>;
}

const tools = [
  ["canvas", "Live canvas", "Compare devices side by side", SquareDashedMousePointer],
  ["screenmap", "Screen Map", "Record screens and actions", Waypoints],
  ["requests", "Network", "Inspect requests and responses", Globe],
  ["database", "SQLite", "Inspect on-device data", Database],
  ["routes", "Service routes", "Connect local services", Network],
  ["apks", "APK library", "Choose and manage builds", Boxes],
] as const;

export function LabOverview({ lab, serial, proposals, proposalError, open, library, setup, createModule, view }: Props) {
  const [discover, setDiscover] = useState(false);
  const [reviewId, setReviewId] = useState("");
  const pending = proposals.find((p) => p.id === reviewId) ?? proposals[0];
  const [connections, setConnections] = useState(false);
  const [scope, setScope] = useState("");
  const [path, setPath] = useState("");
  const history = useLabHistory(lab);
  const argent = useLabArgent();
  const modules = lab.catalog ?? [];
  const module = modules.find((m) => m.file === scope) ?? modules[0];
  const scenario = module?.scenarios.find((s) => s.id === path) ?? module?.scenarios[0];
  const cases = coverage(lab, history.data ?? []).sort((a, b) => (b.last?.startedAt ?? 0) - (a.last?.startedAt ?? 0));
  const actions = scenario?.actions.flatMap((id) => module.actions.find((a) => a.id === id) ?? []) ?? [];
  const checks = cases.flatMap((c) => c.evidence.checks);
  const layers = [...new Set(checks.map((c) => c.layer))];
  const services = module?.local ?? module?.cockpit;
  const showCoverage = () => open({ kind: "coverage" });
  const compose = () => module ? open({ kind: "compose", id: module.file }) : createModule();
  return <main className="lab-overview min-h-0 flex-1 overflow-auto bg-bg text-[12px] tabular-nums">
    <div className="mx-auto max-w-[1570px] p-4">
      <header className="mb-4 flex flex-wrap items-center gap-2">
        <h1 className="mr-3 flex items-center gap-2 text-[21px] font-semibold tracking-tight"><FlaskConical size={20} />Lab</h1>
        <nav aria-label="Lab views" className="mr-auto flex flex-wrap items-center gap-1 rounded-xl bg-surface p-1">
          <span className="rounded-lg bg-txt px-3 py-1.5 font-medium text-bg" aria-current="page">Overview</span>
          <Button variant="ghost" onClick={library}>Library</Button>
          <Button variant="ghost" onClick={showCoverage}>Coverage</Button>
          <Button variant="ghost" onClick={() => view("canvas")}>Live canvas</Button>
        </nav>
        <Button icon={Settings2} onClick={setup}>Set up Lab</Button>
        <Button variant="primary" icon={Plus} onClick={compose}>{module ? "New scenario" : "New module"}</Button>
      </header>
      {lab.problems?.map(({ file, error }, i) => <p role="alert" key={i} className="mb-2 break-all text-warn">{file} · {error}</p>)}
      {history.isError && <p role="status" className="mb-2 text-warn">Timing history unavailable. Showing latest case results.</p>}
      <div className="lab-panels">
        <Progress cases={cases} open={showCoverage} />
        <Durations cases={cases} open={open} />
        <section className="lab-agent flex flex-col gap-3">
          <Title icon={Bot}>Agent review</Title>
          {proposalError ? <p role="alert" className="text-warn">Could not load proposals.</p> : pending ? <>
            <Select aria-label="Pending proposals" value={pending.id} onChange={(e) => setReviewId(e.target.value)}>
              {proposals.map(({ id, draft }) => <option key={id} value={id}>{draft.name}</option>)}
            </Select>
            <p className="truncate text-muted">{proposals.length} pending · {modules.find((m) => m.file === pending.draft.file)?.name ?? "Catalog missing"}</p>
          </> : <p className="leading-relaxed text-muted">Find paths missing from your tests. Review suggestions here or ask your MCP agent to send a plan.</p>}
          <div className="mt-auto flex flex-wrap gap-2">
            {pending && <Button variant="primary" icon={ArrowUpRight} onClick={() => open({ kind: "proposal", id: pending.id })}>Review</Button>}
            {module ? <Button icon={Waypoints} onClick={() => setDiscover(true)}>Discover scenarios</Button> :
              <Button onClick={createModule}>Create a module</Button>}
          </div>
          {discover && module && <ScenarioDiscovery key={module.file + module.revision} dir={lab.dir} module={module}
            onClose={() => setDiscover(false)} onReview={(suggestion) => open({ kind: "compose", id: module.file, suggestion })} />}
        </section>
        <section className="lab-wide flex flex-col gap-3">
          <div className="flex flex-wrap items-center gap-2">
            <Title icon={Workflow}>Scenario canvas</Title>
            {modules.length > 0 && <div className="ml-auto w-40"><Select aria-label="Module" value={module.file} onChange={(e) => { setScope(e.target.value); setPath(""); setConnections(false); }}>
              {modules.map((m) => <option key={m.file} value={m.file}>{m.name}</option>)}
            </Select></div>}
            {scenario && <div className="w-48"><Select aria-label="Scenario" value={scenario.id} onChange={(e) => setPath(e.target.value)}>
              {module.scenarios.map((s) => <option key={s.id} value={s.id}>{s.name}</option>)}
            </Select></div>}
          </div>
          {actions.length ? <Journey key={JSON.stringify([module.file, module.revision, scenario.id])} actions={actions} /> :
            <div className="m-auto max-w-sm space-y-3 py-7 text-center">
              <h3 className="text-[18px] font-semibold">{!module ? "Build your first scenario" : module.actions.length ? "Connect your actions" : "Record your first action"}</h3>
              <p className="leading-relaxed text-muted">{!module ? "Create a module for your app. Record the screens you visit, then connect them into a reusable test." : module.actions.length ? "Describe the path you want to test and review its checks on the canvas." : "Open the module to map a tap or check on a device."}</p>
              <Button variant="primary" onClick={module && !module.actions.length ? () => open({ kind: "catalog", id: module.file }) : compose}>
                {!module ? "Create module" : module.actions.length ? "Describe scenario" : "Open module"}
              </Button>
            </div>}
          <div className="flex flex-wrap items-center gap-2">
            {scenario && <Button icon={ArrowUpRight} onClick={() => open({ kind: "catalog", id: module.file, scenario: scenario.id })}>Open scenario</Button>}
            {scenario && !scenario.draft_only && <Button icon={CopyPlus} onClick={() => open({ kind: "compose", id: module.file, template: scenario.id })}>Use as template</Button>}
            {services && <Button icon={Network} aria-expanded={connections} onClick={() => setConnections(!connections)}>Connect &amp; check services</Button>}
            <PreviewButton from="lab" />
          </div>
          {services && connections && <ServiceStatus key={module.file + module.revision} module={module} busy={proposalBusy(lab)} />}
          {module && actions.some((action) => actionMode([action]) === "navigate") && (!services || !module.block.length) &&
            <p role="status" className="text-warn">Add service routes and protected paths to this module before navigating.</p>}
        </section>
        <section className="lab-tools">
          <Title icon={Layers}>Testing tools</Title>
          <div className="mt-2 divide-y divide-line">
            {tools.map(([key, name, hint, Icon]) => <button type="button" key={key} onClick={() => view(key)}
              className="focus-ring flex w-full items-center gap-3 py-2.5 text-left hover:bg-surface-2">
              <span className="rounded-lg bg-bg p-2"><Icon size={15} /></span>
              <span className="min-w-0"><strong className="block font-medium">{name}</strong><span className="text-[11px] text-muted">{hint}</span></span>
              <ChevronRight className="ml-auto shrink-0 text-muted" size={14} />
            </button>)}
          </div>
        </section>
        <section className="lab-wide">
          <div className="flex items-center justify-between"><Title icon={ChartNoAxesCombined}>Latest results</Title>
            <Button size="sm" onClick={showCoverage}>View all</Button></div>
          {cases.length ? cases.slice(0, 6).map(({ id, name, group, target, state, evidence }) =>
            <button type="button" key={id} onClick={() => open(target)} className="lab-result focus-ring w-full border-b border-line text-left last:border-0 hover:bg-surface-2">
              <strong className="truncate font-medium">{name}</strong><span className="truncate text-muted">{group}</span>
              <span className="flex items-center gap-2"><span className={clsx("size-2 shrink-0 rounded-full", colors[state])} />{statuses[state]}</span>
              <span className="text-right text-muted">{time(evidence.run?.durationMs)}</span>
            </button>) : <p className="mt-4 text-muted">Saved scenarios and their latest verdicts will appear here.</p>}
        </section>
        <section className="space-y-3">
          <Title icon={Smartphone}>Run setup</Title>
          <p className="break-words">{module?.fresh_install ? "Clean install · " + module.fresh_install.avd : serial ? "Device selected" : "Select a device in the top bar"}</p>
          <p className="text-muted">{argent.data?.ok ? "Argent " + argent.data.version : argent.isLoading ? "Checking Argent…" : "Check Argent in setup"} · {services ? `${services.services.length} configured ${services.services.length === 1 ? "service" : "services"}` : "No services linked"}</p>
          {(!argent.data?.ok || (!module?.fresh_install && !serial)) && <Button size="sm" onClick={setup}>Review prerequisites</Button>}
          {layers.length > 0 && <button type="button" className="focus-ring w-full space-y-2 border-t border-line pt-3 text-left" onClick={showCoverage}>
            <strong className="block font-medium">Business checks passed</strong>
            {layers.map((layer) => {
              const list = checks.filter((c) => c.layer === layer);
              const passed = list.filter((c) => c.status === "passed").length;
              return <span key={layer} className="flex items-center gap-2 text-[11px]"><span className="w-14">{layer}</span>
                <span className="h-1.5 flex-1 overflow-hidden rounded-full bg-surface-2"><span className="block h-full rounded-full bg-accent" style={{ width: passed / list.length * 100 + "%" }} /></span>
                {passed}/{list.length}</span>;
            })}
          </button>}
        </section>
      </div>
    </div>
  </main>;
}
