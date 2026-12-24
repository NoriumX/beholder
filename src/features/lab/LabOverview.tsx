import { useMemo, useRef, useState } from "react";
import { useMutation } from "@tanstack/react-query";
import {
  ArrowRight, ArrowUpRight, Bot, Boxes, ChevronRight, CircleCheck, CopyPlus,
  Database, Eye, FlaskConical, FolderOpen, Globe, LayoutDashboard, LayoutGrid, MousePointerClick, Network,
  Plus, Settings2, Smartphone, Waypoints, Wrench,
} from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Checkbox } from "../../components/ui/Checkbox";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { Select } from "../../components/ui/Select";
import { useLabArgent } from "../../queries/lab";
import { invoke, isTauri } from "../../lib/tauri";
import { DEFAULT_CONFIG, type LabPanel } from "../../lib/theme/config-types";
import { useTraffic, type View } from "../../store/traffic";
import { PreviewButton } from "./PreviewCanvas";
import { useLabCanvas } from "./restoreState";
import { ReplayTrace } from "./ReplayTrace";
import { ServiceStatus } from "./CatalogPanel";
import { LabResults, Verdict, type ResultFilters } from "./LabResults";
import { useLabHistory } from "./CoveragePanel";
import { actionMode, compatibleActions, type CatalogAction, type CatalogModule } from "./catalog";
import { coverage, type Destination } from "./coverage";
import { Expectations, PlanCanvas } from "./ScenarioAssistant";
import { describeScenario } from "./scenarioDraft";
import { ScenarioDiscovery, type Candidate } from "./ScenarioDiscovery";
import { proposalBusy, type Proposal } from "./proposals";
import type { Lab } from "./types";
import "./overview.css";

export type OverviewTarget = Destination | { kind: "coverage" } | { kind: "proposal"; id: string }
  | { kind: "compose"; id: string; template?: string; suggestion?: Candidate; description?: string };

const views = [
  { value: "start", label: "Start" },
  { value: "canvas", label: "Scenario canvas" },
  { value: "results", label: "Results" },
] as const;

const panels = { scenarios: "Saved scenarios", setup: "Run setup", agent: "Agent review", tools: "Testing tools" };

export interface OverviewState {
  dir?: string;
  page?: typeof views[number]["value"];
  file?: string;
  scenario?: string;
  text?: string;
  results?: ResultFilters;
}

interface Props {
  lab: Lab;
  serial: string | null;
  proposals: Proposal[];
  proposalError: boolean;
  state: OverviewState;
  update: (next: OverviewState) => void;
  open: (target: OverviewTarget) => void;
  view: (view: View) => void;
  library: () => void;
  setup: () => void;
  createModule: () => void;
}

const tools = [
  ["screenmap", "Screen Map", "Record screens and actions", Waypoints],
  ["requests", "Network", "Inspect requests and responses", Globe],
  ["database", "SQLite", "Inspect on-device data", Database],
  ["routes", "Service routes", "Route traffic to local services", Network],
  ["apks", "APK library", "Choose and manage builds", Boxes],
] as const;

function actionLabel(module: CatalogModule, action: CatalogAction) {
  const parsed = describeScenario(module, action.name);
  return !parsed.issue && parsed.path.length === 1 && parsed.path[0] === action ? action.name : action.id;
}

function Composer({ module, text, change, build }: {
  module: CatalogModule; text: string; change: (text: string) => void; build: () => void;
}) {
  const input = useRef<HTMLTextAreaElement>(null);
  const draft = text.trim() ? describeScenario(module, text) : null;
  const choices = compatibleActions(module, draft?.path ?? []);
  const sample = module.scenarios.find((s) => !s.draft_only && s.actions.length > 1);
  const example = sample?.actions.slice(0, 3).map((id) => {
    const action = module.actions.find((a) => a.id === id);
    return action ? actionLabel(module, action) : id;
  }).join(", then ")
    || actionLabel(module, module.actions[0]);
  const show = (value: string) => {
    change(value);
    input.current?.focus();
  };
  return <section className="lab-compose">
    <label htmlFor="lab-description">What should the app do?</label>
    <p>Describe a test in English or Spanish, or pick actions below. Leave out credentials.</p>
    <div className="lab-writing">
      <textarea id="lab-description" rows={2} ref={input} value={text} maxLength={2048}
        placeholder={"Try “" + example + "”"} onChange={(e) => change(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && !e.nativeEvent.isComposing && text.trim()) {
            e.preventDefault();
            build();
          }
        }} />
      <div className="flex flex-wrap items-center justify-between gap-2">
        {text ? <span role="status" className="min-w-0 flex-1 text-[12px] text-muted">
          {draft?.issue ? "Review unmatched steps in the plan" : draft?.path.length === 1 ? "1 action" : (draft?.path.length ?? 0) + " actions"}
        </span> : <button type="button" className="focus-ring rounded text-[12px] font-medium text-accent hover:underline"
          onClick={() => show(example)}>Use example</button>}
        <Button variant="primary" disabled={!text.trim()} onClick={build}>Build plan <ArrowRight size={14} /></Button>
      </div>
    </div>
    <div className="mt-3 flex flex-wrap items-center gap-1.5">
      <span className="mr-1 text-[12px] text-muted">{draft?.path.length ? "Next action" : "Add an action"}</span>
      {choices.slice(0, 4).map((action) => <Button key={action.id} icon={actionMode([action]) === "navigate" ? MousePointerClick : Eye}
        title={action.from + " → " + action.to} disabled={!!draft?.issue || (draft?.path.length ?? 0) >= 64}
        onClick={() => show([text.trim(), actionLabel(module, action)].filter(Boolean).join(" → "))}>
        <span className="max-w-40 truncate">{action.name}</span>
      </Button>)}
      {!choices.length && <span className="text-muted">End of this path. Build the plan to review it.</span>}
    </div>
  </section>;
}

function RunSetup({ module, serial, setup, busy }: {
  module?: CatalogModule; serial: string | null; setup: () => void; busy: boolean;
}) {
  const argent = useLabArgent();
  const services = module?.local ?? module?.cockpit;
  const [connections, setConnections] = useState(false);
  return <section>
    <h3><Smartphone size={16} />Run setup</h3>
    <dl className="lab-facts">
      <dt>{module?.fresh_install ? "Clean install" : "Device"}</dt>
      <dd>{module?.fresh_install?.avd ?? serial ?? "Select a target above"}</dd>
      <dt>Argent</dt>
      <dd>{argent.data?.ok ? <span className="inline-flex items-center gap-1"><CircleCheck size={13} className="text-ok" />{argent.data.version || "Available"}</span>
        : argent.isLoading ? "Checking…" : "Check in setup"}</dd>
      {services && <><dt>Services</dt><dd>{services.services.length} configured</dd></>}
    </dl>
    <div className="mt-3 flex flex-wrap gap-2">
      <Button onClick={setup}>Set up Lab</Button>
      {services && <Button aria-expanded={connections} onClick={() => setConnections(!connections)}>Connect &amp; check services</Button>}
    </div>
    {services && module && connections && <div className="mt-3"><ServiceStatus module={module} busy={busy} /></div>}
  </section>;
}

export function LabOverview({ lab, serial, proposals, proposalError, state, update, open, library, setup, createModule, view }: Props) {
  const [discover, setDiscover] = useState(false);
  const [customize, setCustomize] = useState(false);
  const [reviewId, setReviewId] = useState("");
  const { from, tool } = useLabCanvas();
  const pending = proposals.find((p) => p.id === reviewId) ?? proposals[0];
  const { page = "start" } = state;
  const hidden = useTraffic((s) => s.uiConfig?.lab?.hidden_panels) ?? [];
  const savePanels = useMutation({
    mutationFn: async (next: LabPanel[]) => {
      if (isTauri) return invoke("set_lab_panels", { hidden: next });
      const config = useTraffic.getState().uiConfig ?? DEFAULT_CONFIG;
      useTraffic.getState().setUiConfig({ ...config, lab: { ...config.lab, hidden_panels: next } });
    },
  });
  const patch = (next: OverviewState) => update({ ...state, ...next });
  const show = (panel: LabPanel) => !hidden.includes(panel);
  const history = useLabHistory(lab);
  const modules = lab.catalog ?? [];
  const module = modules.find((m) => m.file === state.file) ?? modules[0];
  const text = module?.file === state.file ? state.text ?? "" : "";
  const scenario = module?.scenarios.find((s) => s.id === state.scenario) ?? module?.scenarios[0];
  const cases = useMemo(() => coverage(lab, history.data ?? [])
    .sort((a, b) => (b.last?.startedAt ?? 0) - (a.last?.startedAt ?? 0)), [lab, history.data]);
  const saved = cases.filter((item) => item.target.kind === "catalog" && item.target.id === module?.file);
  const actions = scenario?.actions.flatMap((id) => module.actions.find((a) => a.id === id) ?? []) ?? [];
  const busy = proposalBusy(lab);
  const picker = module && <div className="lab-picker"><span>Module</span>
    <Select aria-label="Module" value={module.file} onChange={(e) => patch({ file: e.target.value, scenario: "", text: "" })}>
      {modules.map((m) => <option key={m.file} value={m.file}>{m.name}</option>)}
    </Select>
  </div>;
  const setupPanel = <RunSetup key={module?.file + "/" + module?.revision} module={module} serial={serial} setup={setup} busy={busy} />;
  const agent = <section>
    <h3><Bot size={17} />Agent review{pending && <span className="ml-auto text-accent">{proposals.length} pending</span>}</h3>
    {proposalError ? <p role="alert" className="text-warn">Could not load proposals.</p> : pending ? <>
      <Select aria-label="Pending proposals" value={pending.id} onChange={(e) => setReviewId(e.target.value)}>
        {proposals.map(({ id, draft }) => <option key={id} value={id}>{draft.name}</option>)}
      </Select>
      <p className="mt-2 truncate text-muted">{modules.find((m) => m.file === pending.draft.file)?.name ?? "Catalog missing"}</p>
    </> : <p className="text-muted">Find paths your scenarios miss. Review suggestions here before saving.</p>}
    <div className="mt-3 flex flex-wrap gap-2">
      {pending && <Button variant="primary" icon={ArrowUpRight} onClick={() => open({ kind: "proposal", id: pending.id })}>Review proposal</Button>}
      {module?.actions.length ? <Button icon={Waypoints} onClick={() => setDiscover(true)}>Discover scenarios</Button> :
        <Button onClick={library}>Open library</Button>}
    </div>
  </section>;
  const empty = <section className="lab-compose">
    <h2>{!module ? "Build your first scenario" : module.actions.length ? "Connect your actions" : "Record your first action"}</h2>
    <p>{!module ? "Create a module for your app. Add an action to check a screen, then combine actions into a test."
      : module.actions.length ? "Describe a test using the actions in this module." : "Open this module and choose New action to check a visible control or its text."}</p>
    <div className="mt-5 flex flex-wrap gap-2">
      <Button variant="primary" icon={Plus} onClick={!module ? createModule : module.actions.length
        ? () => patch({ page: "start" }) : () => open({ kind: "catalog", id: module.file })}>
        {!module ? "Create module" : module.actions.length ? "Describe scenario" : "Open module"}
      </Button>
      <Button icon={Waypoints} onClick={() => view("screenmap")}>Open Screen Map</Button>
    </div>
  </section>;
  return <div className="lab-overview min-h-0 flex-1 overflow-auto bg-bg text-[13px] tabular-nums">
    <header className="lab-header">
      <h1 className="flex items-center gap-2 text-[19px] font-semibold tracking-tight"><FlaskConical size={18} />Lab</h1>
      <SegmentedControl ariaLabel="Lab views" options={views} value={page} onChange={(value) => patch({ page: value })} />
      <div className="ml-auto flex flex-wrap items-center gap-2">
        <Button icon={FolderOpen} onClick={library}>Library</Button>
        <Button icon={LayoutGrid} onClick={() => view("canvas")}>
          {from ? tool === "preview" ? "Resume checkout" : "Resume restore" : "Live devices"}
        </Button>
        <Button size="icon" icon={Settings2} aria-label="Set up Lab" title="Set up Lab" onClick={setup} />
      </div>
    </header>
    <div className="lab-content">
      {lab.problems?.map(({ file, error }, i) => <p role="alert" key={i} className="mb-2 break-all text-warn">{file} · {error}</p>)}
      {history.isError && <p role="status" className="mb-2 text-warn">Timing history unavailable. Showing latest case results.</p>}
      {page === "results" ? <LabResults cases={cases} open={open} selection={state.results}
        change={(results) => patch({ results })} /> : page === "canvas" ? <>
        <div className="lab-heading">
          <div><h2>Scenario canvas</h2><p>Select a step to see what Lab will check.</p></div>
          <div className="lab-pickers flex flex-wrap items-center gap-3">{picker}
            {scenario && <div className="lab-picker"><span>Scenario</span>
              <Select aria-label="Scenario" value={scenario.id} onChange={(e) => patch({ file: module.file, scenario: e.target.value })}>
                {module.scenarios.map((s) => <option key={s.id} value={s.id}>{s.name}</option>)}
              </Select>
            </div>}
          </div>
        </div>
        {scenario && actions.length !== scenario.actions.length ? <p role="alert" className="text-warn">
          An action is missing. Check the module in Library before reviewing this scenario.
        </p> : scenario && actions.length ? <div className="lab-split">
          <div className="lab-sheet lab-plan flex min-w-0 flex-col">
            <PlanCanvas key={JSON.stringify([module.file, module.revision, scenario.id])}
              draft={{ path: actions, parts: scenario.actions, values: scenario.values }} values={scenario.values} />
          </div>
          <aside className="lab-side">
            <section>
              <h3 className="break-words">{scenario.name}</h3>
              <p className="text-muted">{scenario.mode === "inspect" ? "Read only" : "Navigation"} · {actions.length} {actions.length === 1 ? "action" : "actions"}</p>
              <h4 className="mb-1 mt-4 font-medium">Starting state</h4>
              <p className="mb-3 break-words text-muted">{scenario.requires}</p>
              <Expectations scenario={scenario} />
              {scenario.mode === "navigate" && (!(module.local ?? module.cockpit) || !module.block.length) &&
                <p role="status" className="text-warn">Add service routes and protected paths before navigating.</p>}
              <div className="mt-4 flex flex-wrap gap-2">
                <Button variant="primary" icon={ArrowUpRight} onClick={() => open({ kind: "catalog", id: module.file, scenario: scenario.id })}>Review run settings</Button>
                {!scenario.draft_only && <Button icon={CopyPlus} onClick={() => open({ kind: "compose", id: module.file, template: scenario.id })}>Use as template</Button>}
              </div>
            </section>
            {setupPanel}
          </aside>
        </div> : empty}
      </> : <>
        <div className="lab-start-bar">
          {picker}
          {module && <Button icon={Plus} onClick={createModule}>New module</Button>}
          <Button className="ml-auto" icon={LayoutDashboard} aria-expanded={customize} onClick={() => setCustomize(!customize)}>Customize</Button>
        </div>
        {customize && <fieldset className="lab-custom">
          <legend className="sr-only">Show on Start</legend>
          <span className="font-medium">Show on Start</span>
          {(Object.keys(panels) as LabPanel[]).map((key) => <Checkbox key={key} checked={show(key)} label={panels[key]} disabled={savePanels.isPending}
            onChange={(e) => savePanels.mutate(e.target.checked ? hidden.filter((p) => p !== key) : [...hidden, key])} />)}
          <Button disabled={savePanels.isPending || !hidden.length} onClick={() => savePanels.mutate([])}>Reset</Button>
          {savePanels.isError && <p role="alert" className="text-danger">Could not save the layout. Check config.toml and retry.</p>}
        </fieldset>}
        <div className="lab-split">
          <div className="min-w-0 space-y-6">
            {module?.actions.length ? <Composer module={module} text={text} change={(value) => patch({ file: module.file, text: value })}
              build={() => open({ kind: "compose", id: module.file, description: text.trim() })} /> : empty}
            {show("scenarios") && saved.length > 0 && <section>
              <div className="mb-3 flex flex-wrap items-center gap-2">
                <h3 className="text-[16px] font-semibold tracking-tight">Saved scenarios</h3>
                <span className="text-[12px] text-muted">{saved.filter((s) => s.state === "untested").length} not run</span>
              </div>
              <div className="lab-sheet">
                {saved.map((item) => <button type="button" key={item.id} className="lab-saved focus-ring py-3 text-left hover:bg-surface-2"
                  aria-label={"View " + item.name + " on canvas"} onClick={() => patch({ page: "canvas", file: module.file, scenario: item.row })}>
                  <span className="min-w-0 flex-1">
                    <strong className="block truncate font-medium">{item.name}</strong>
                    <span className="block truncate text-[12px] text-muted">{module.scenarios.find((s) => s.id === item.row)?.requires}</span>
                  </span>
                  <Verdict state={item.state} />
                  <span className="flex items-center gap-1 text-[12px] font-medium text-accent">View steps <ChevronRight size={14} /></span>
                </button>)}
              </div>
            </section>}
            {show("tools") && <details>
              <summary className="focus-ring cursor-pointer rounded text-[14px] font-medium">Testing tools</summary>
              <div className="lab-tools mt-3">
                {tools.map(([key, name, hint, Icon]) => <button type="button" key={key} onClick={() => view(key)}
                  className="focus-ring flex min-w-0 items-center gap-3 rounded-lg p-2 text-left hover:bg-surface-2">
                  <span className="rounded-lg border border-line bg-surface p-2"><Icon size={15} /></span>
                  <span className="min-w-0"><strong className="block font-medium">{name}</strong><span className="text-[12px] text-muted">{hint}</span></span>
                </button>)}
              </div>
            </details>}
          </div>
          <aside className="lab-side">
            {show("agent") && pending && agent}
            {show("setup") && setupPanel}
            {show("agent") && !pending && agent}
            {show("tools") && <section>
              <h3><Wrench size={16} />Practice</h3>
              {isTauri && <p className="mb-2 text-muted">Try a recording without a device.</p>}
              <ReplayTrace />
              <p className="mb-2 mt-4 text-muted">Test sign-in and a payment preview on two private emulators.</p>
              <PreviewButton from="lab" sidebar />
            </section>}
          </aside>
        </div>
      </>}
    </div>
    {discover && module && <ScenarioDiscovery key={module.file + module.revision} dir={lab.dir} module={module}
      onClose={() => setDiscover(false)} onReview={(suggestion) => open({ kind: "compose", id: module.file, suggestion })} />}
  </div>;
}
