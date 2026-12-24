import { useState } from "react";
import clsx from "clsx";
import { ArrowLeft, ArrowRight, Check, Eye, MousePointerClick, Waypoints } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { Select } from "../../components/ui/Select";
import { qError } from "../../lib/query";
import { useLabCommand } from "../../queries/lab";
import { CanvasBoard } from "../canvas/CanvasBoard";
import { actionMode, parameters, type CatalogAction, type CatalogModule, type CatalogScenario } from "./catalog";
import { describeScenario, matchingScenarios, reviewedScenario, type ScenarioDraft } from "./scenarioDraft";
import { proposalPlan, type Proposal } from "./proposals";
import { reasonFor, type Candidate } from "./ScenarioDiscovery";
import { RecordedAction } from "./RecordedAction";

interface Props {
  module: CatalogModule;
  proposal?: Proposal;
  templateId?: string;
  suggestion?: Candidate;
  description?: string;
  backLabel?: string;
  serial: string | null;
  busy: boolean;
  onClose: () => void;
  onSaved: (id: string) => void;
}

export function PlanCanvas({ draft, values }: { draft: ScenarioDraft; values: Record<string, string> }) {
  const [index, setIndex] = useState(0);
  const selected = draft.path[index] ?? draft.path[0];
  const items = draft.path.map((action, i) => {
    const navigate = actionMode([action]) === "navigate";
    const Icon = navigate ? MousePointerClick : Eye;
    const checks = action.steps.filter((s) => !s.tap && !s.type_var);
    const check = checks.length === 1 ? checks[0] : undefined;
    const expected = check?.equals_var ? values[check.equals_var] || "Value needed" : check?.equals;
    return {
      id: String(i), x: (i % 2) * 294, y: 112 * i, width: 232, height: 126,
      content: <button type="button" aria-label={"Inspect step " + (i + 1) + " · " + action.name}
        aria-pressed={i === index} onClick={() => setIndex(i)}
        className={clsx("focus-ring flex h-full w-full cursor-[inherit] flex-col justify-between rounded-xl border bg-surface p-3.5 text-left",
          i === index ? "border-accent ring-4 ring-accent/10" : "border-line")}>
        <span className={clsx("flex items-center gap-2 font-medium", navigate ? "text-accent" : "text-ok")}>
          <Icon size={14} />{i + 1} · {navigate ? "Interaction" : "Check"}
        </span>
        <strong className="w-full truncate text-[15px]">{action.name}</strong>
        <span className="w-full truncate text-muted">{action.from === action.to ? "On " + action.from : action.from + " → " + action.to}</span>
        <span className="w-full truncate">{expected != null ? "Expected · " + expected
          : check ? "Visible · " + check.visible : checks.length ? checks.length + " checks" : "Interaction only"}</span>
      </button>,
    };
  });
  if (!selected) return <p className="m-auto max-w-xs p-6 text-center text-muted">Resolve the first step to start the plan.</p>;
  return <>
    <div className="relative flex min-h-[260px] flex-1">
      <CanvasBoard items={items} links={items.slice(1).map((node, i) => ({ from: String(i), to: node.id }))} selected={String(index)} />
    </div>
    <div className="max-h-44 space-y-2 overflow-auto border-t border-line bg-surface p-4">
      <p className="font-medium">Step {index + 1} · {selected.name} <span className="ml-2 text-muted">{selected.from} → {selected.to}</span></p>
      <ol className="space-y-1 font-mono text-[11px]">
        {selected.steps.map((step, i) => {
          const value = step.equals_var ? values[step.equals_var] || "?" : step.equals;
          return <li className="break-all" key={i}>
            <span className="text-muted">Visible </span>{step.visible}
            {value != null && <> · Equals {value}</>}
            {step.tap && <span className="text-accent"> · Tap</span>}
            {step.type_var && <span className="text-accent"> · Type {values[step.type_var] || "?"}</span>}
          </li>;
        })}
      </ol>
    </div>
  </>;
}

export function Expectations({ scenario }: { scenario: CatalogScenario }) {
  const expect = scenario.expect;
  if (!expect) return null;
  return <details className="break-words rounded-lg bg-surface-2 p-2.5 text-muted">
    <summary className="cursor-pointer font-medium text-txt">Business checks · {scenario.name}</summary>
    {expect.within_ms && <p>Within {expect.within_ms} ms</p>}
    {expect.sqlite && <p>SQLite · {expect.sqlite.table} · {expect.sqlite.before} → {expect.sqlite.after}</p>}
    {expect.screens?.length ? <p>{expect.screens.join(" → ")}</p> : null}
    {expect.requests?.map((r) => <p key={r.method + r.path}>{r.method} {r.path} · {r.status} × {r.count}</p>)}
  </details>;
}

function fromDescription(module: CatalogModule, text: string, choices: string[] = []) {
  const plan = describeScenario(module, text, choices);
  const matches = matchingScenarios(module, plan.path);
  const template = matches.length === 1 ? matches[0] : undefined;
  const first = !matches.length && plan.path[0];
  return {
    plan, template, name: plan.path.map((a) => a.name).join(" → "),
    feature: template?.feature ?? (first ? first.to : ""),
    requires: template?.requires ?? (first ? module.fresh_install ? "Start from clean install" : "Start on " + first.from : ""),
  };
}

export function ScenarioAssistant({ module, serial, busy, onClose, onSaved, proposal, templateId, suggestion, description, backLabel }: Props) {
  const [initial] = useState(() => {
    if (proposal) return proposalPlan(module, proposal);
    if (suggestion) return proposalPlan(module, { draft: { ...suggestion.draft, template: null } });
    if (description) return fromDescription(module, description);
    const source = module.scenarios.find((s) => s.id === templateId);
    if (!source || source.draft_only) return;
    return proposalPlan(module, { draft: {
      file: module.file, revision: module.revision, name: source.name + " copy", feature: source.feature,
      requires: source.requires, actions: source.actions, values: source.values, template: source.id,
    } });
  });
  const [text, setText] = useState(description ?? initial?.plan.parts.join(" → ") ?? "");
  const [plan, setPlan] = useState<{ draft: ScenarioDraft; revision: string; choices: string[] } | undefined>(
    initial && { draft: initial.plan, revision: module.revision, choices: [] });
  const [name, setName] = useState(initial?.name ?? "");
  const [feature, setFeature] = useState(initial?.feature ?? "");
  const [requires, setRequires] = useState(initial?.requires ?? "");
  const [inputs, setInputs] = useState<Record<string, string>>(initial?.plan.values ?? {});
  const [source, setSource] = useState(initial?.template?.id ?? "");
  const save = useLabCommand<{ file: string; revision: string; proposalId?: string; addition: { scenario: CatalogScenario } | { action: CatalogAction } }>("lab_catalog_save");
  const apply = useLabCommand<{ file: string; revision: string; scenarios: string[]; proposalId: string; approveDraft: true; serial: string; address: string }>("lab_catalog_run");
  const isolation = proposal?.draft.serviceRepair;
  const draft = plan?.draft;
  const issue = draft?.issue;
  const path = draft?.path ?? [];
  const templates = matchingScenarios(module, path);
  const template = templates.find((s) => s.id === source);
  const repair = proposal?.draft.repairOf ? initial?.template : undefined;
  const services = module.local ?? module.cockpit;
  const example = module.scenarios[0]?.actions.join(", then ") || module.actions[0]?.id;
  const stale = (plan && plan.revision !== module.revision) || (suggestion && suggestion.draft.revision !== module.revision);
  const navigation = module.fresh_install || actionMode(path) === "navigate";
  const unused = proposal && !template && initial?.plan === draft
    ? path.filter((a) => !module.scenarios.some((s) => s.actions.includes(a.id))) : [];
  const inputCount = path.flatMap((a) => a.steps).filter((s) => s.tap || s.type_var).length;
  const locked = busy || save.isPending || apply.isPending;
  const expired = isolation && (!template?.last?.canIsolateDraft || isolation.attempt !== template.last.attempt?.id);

  function selectTemplate(s?: CatalogScenario) {
    setSource(s?.id ?? "");
    setFeature(s?.feature ?? "");
    setRequires(s?.requires ?? "");
  }

  function build(choices: string[] = []) {
    save.reset();
    const next = fromDescription(module, text, choices);
    setPlan({ draft: next.plan, revision: module.revision, choices });
    setInputs(next.plan.values);
    setSource(next.template?.id ?? "");
    setName(next.name);
    setFeature(next.feature);
    setRequires(next.requires);
  }

  let scenario: CatalogScenario | undefined;
  let problem = "";
  if (draft && !issue && !stale) {
    try {
      scenario = reviewedScenario(module, draft, name, feature, requires, inputs, template);
      if (repair && !isolation && repair.requires === scenario.requires && Object.keys(inputs).every((k) => inputs[k] === repair.values[k])) {
        scenario = undefined;
        problem = "Change the starting condition or an input to save a repair.";
      }
    }
    catch (e) { problem = qError(e) ?? "Review the scenario."; }
  }

  return <section className="flex min-w-0 flex-1 flex-col gap-3 overflow-auto p-5 text-[12px]">
    <header className="flex flex-wrap items-center gap-3">
      <Button icon={ArrowLeft} disabled={save.isPending || apply.isPending} onClick={onClose}>{backLabel ?? module.name}</Button>
      <h2 className="mr-auto text-[17px] font-semibold">{proposal ? "Review agent proposal" : backLabel ? "Scenario canvas · " + module.name : "Describe scenario"}</h2>
      <span className="text-muted">{isolation ? "One clean install" : proposal ? "Pending review · No device input" : "Local draft · No device input"}</span>
      <Button variant="primary" icon={Check} disabled={locked || !scenario || expired} onClick={() => {
        if (!scenario || !plan) return;
        const next = { onSuccess: () => onSaved(scenario.id) };
        if (proposal && isolation) {
          apply.mutate({ file: module.file, revision: plan.revision, proposalId: proposal.id, approveDraft: true,
            scenarios: [scenario.id], serial: "", address: "" }, next);
        } else save.mutate({ file: module.file, revision: plan.revision, proposalId: proposal?.id, addition: { scenario } }, next);
      }}>{isolation ? apply.isPending ? "Verifying…" : "Approve repair & run" : proposal ? "Accept & save" : "Save scenario"}</Button>
    </header>
    {repair ? <div className="rounded-xl border border-line bg-surface p-3">
      <p className="font-medium">Repair of {repair.name} · Original case and evidence retained</p>
      {isolation ? <div className="mt-2 flex flex-wrap items-center gap-2">
        <span className="text-danger">Queue · {isolation.enqueued} enqueued · 0 pending</span>
        <ArrowRight size={13} className="text-muted" />
        <span className="font-medium">Draft-only routing</span>
        <span className="text-muted">This run only · All checks retained</span>
      </div> : <p className="mt-1 break-words text-muted">Changed fields · {[
        ...(requires.trim() !== repair.requires ? ["Starting state"] : []),
        ...Object.keys(inputs).filter((k) => inputs[k] !== repair.values[k]),
      ].join(", ") || "None"}. Verify each expected value independently.</p>}
    </div> : <div className="flex items-center gap-3 rounded-xl border border-line bg-surface p-3">
      <textarea aria-label="Scenario description" rows={2} maxLength={2048} disabled={save.isPending}
        className="focus-ring min-w-0 flex-1 resize-y rounded-md bg-surface-2 p-2.5 text-[13px]"
        placeholder={example} value={text} onChange={(e) => { setText(e.target.value); setPlan(undefined); save.reset(); }} />
      {(!plan || stale || issue) && <Button icon={Waypoints} variant="subtle" disabled={!text.trim() || locked || (!!proposal && !!plan)} onClick={() => build()}>Build plan</Button>}
    </div>}
    {save.error != null && <p role="alert" className="text-danger">{qError(save.error)}</p>}
    {apply.error != null && <p role="alert" className="text-danger">{qError(apply.error)}</p>}
    {expired && <p role="alert" className="text-warn">The evidence changed. Diagnose the latest run before approval.</p>}
    {stale && <p role="alert" className="text-warn">The catalog changed. {suggestion ? "Return to Lab overview and discover again." : "Build the plan again before saving."}</p>}
    <div className="flex min-h-[432px] flex-1 overflow-hidden rounded-xl border border-line">
      <div className="flex min-w-0 flex-1 flex-col">
        {draft ? <PlanCanvas key={JSON.stringify(path.map((a) => a.id))} draft={draft} values={inputs} /> :
          <div className="m-auto max-w-sm space-y-3 p-5 text-center">
            <Waypoints size={28} className="mx-auto text-accent" />
            <h3 className="text-[16px] font-semibold">What should the app do?</h3>
            <p className="text-muted">Describe the steps in English or Spanish. Use a number or quoted text for a test value. Leave out credentials.</p>
            <Button icon={ArrowRight} variant="subtle" disabled={!example} onClick={() => setText(example ?? "")}>Use catalog example</Button>
          </div>}
      </div>
      <aside className="w-[32%] min-w-[246px] max-w-[352px] overflow-y-auto border-l border-line bg-surface p-4">
        <fieldset disabled={locked || stale} className="min-w-0 space-y-3">
          {!draft && <>
            <h3 className="text-sm font-medium">Available actions</h3>
            {module.actions.map((a) => <button key={a.id} type="button" className="focus-ring block w-full rounded-lg bg-surface-2 p-2.5 text-left hover:text-accent"
              onClick={() => setText((s) => s.trim() ? s.trim() + "\n" + a.id : a.id)}>
              <span className="block font-medium">{a.name} · {a.id}</span>
              <span className="text-muted">{a.from} → {a.to}</span>
            </button>)}
          </>}
          {issue && <>
            <h3 className="text-sm font-medium text-warn">Review step {path.length + 1}</h3>
            <p className="break-words">{issue.phrase}</p>
            <p role="alert" className="text-muted">{issue.message}</p>
            {issue.options?.map((a) => <Button key={a.id} className="w-full" variant="subtle"
              onClick={() => { const choices = [...(plan?.choices ?? [])]; choices[path.length] = a.id; build(choices); }}>
              <span className="truncate">{a.name} · {a.id} · {a.from} → {a.to}</span>
            </Button>)}
            {issue.record && plan && <RecordedAction module={module} serial={serial} from={path[path.length - 1]?.to}
              save={(action) => save.mutate({ file: module.file, revision: plan.revision, addition: { action } }, {
                onSuccess: () => {
                  setText(draft.parts.map((s, i) => i === path.length ? action.id : s).join("\n"));
                  setPlan(undefined);
                },
              })} />}
          </>}
          {draft && !issue && <>
            <h3 className="text-sm font-semibold">Review scenario</h3>
            <p className="text-muted">{navigation ? "Navigation" : "Read only"} · {path.length} {path.length === 1 ? "action" : "actions"} · {inputCount} {inputCount === 1 ? "input" : "inputs"}</p>
            {services && <p className="break-words text-muted">{services.environment} · {services.fixture?.id ?? "No fixture"}</p>}
            {suggestion && initial?.plan === draft && <p className="text-accent">{reasonFor(suggestion)}</p>}
            {unused.length > 0 && <p className="break-words text-accent">New to saved scenarios · {unused.map((a) => a.name).join(", ")}</p>}
            {!template?.expect && <p className="text-muted">UI checks only. Review business expectations before running.</p>}
            {navigation && <p className="break-words text-muted">{module.fresh_install ? "Clean install · " + module.fresh_install.avd : serial ? "Selected device" : "Choose a device before running"} · {module.block.length} protected {module.block.length === 1 ? "path" : "paths"}</p>}
            {!repair && templates.length > 1 && <Select label="Reuse starting state and checks" value={source} onChange={(e) => selectTemplate(templates.find((s) => s.id === e.target.value))}>
              <option value="">Choose a scenario</option>
              {templates.map((s) => <option key={s.id} value={s.id}>{s.name} · {s.id}</option>)}
            </Select>}
            {isolation ? <div className="space-y-2 rounded-lg border border-line p-3">
              <p className="font-medium">{name}</p>
              <p className="text-muted">Isolate draft events on {module.local?.fixture?.service} for a new run. Verify routing and empty counters before starting {module.fresh_install?.avd}.</p>
              <p>Save a separate case and run it once. The service default stays unchanged.</p>
            </div> : <>
            <Input label="Scenario name" value={name} onChange={(e) => setName(e.target.value)} />
            <Input label="Feature" value={feature} onChange={(e) => setFeature(e.target.value)} />
            <Input label="Required starting state" value={requires} onChange={(e) => setRequires(e.target.value)} />
            {parameters(path).map((key) => <Input key={key} label={key} mono value={inputs[key] ?? ""}
              onChange={(e) => setInputs({ ...inputs, [key]: e.target.value })} />)}
            </>}
            {template?.expect && <Expectations scenario={template} />}
            {problem && <p role="alert" className="text-warn">{problem}</p>}
            {!isolation && <p className="text-muted">Review each node before saving. Run the saved scenario from the catalog when ready.</p>}
          </>}
        </fieldset>
      </aside>
    </div>
  </section>;
}
