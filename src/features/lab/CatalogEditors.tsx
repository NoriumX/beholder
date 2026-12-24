import { useState } from "react";
import { Check, Plus, Undo2, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { Select } from "../../components/ui/Select";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Modal } from "../../components/ui/Modal";
import { qError } from "../../lib/query";
import { useLabCommand } from "../../queries/lab";
import { useScreenMap } from "../../queries/screenmap";
import { actionMode, catalogId, compatibleActions, makeScenario, parameters, proposeActions, type CatalogAction, type CatalogModule, type CatalogScenario, type CatalogStep } from "./catalog";

function Editor({ title, onClose, children, onSave, disabled, pending, error }: {
  title: string; onClose: () => void; children: React.ReactNode; onSave: () => void; disabled: boolean; pending: boolean; error: unknown;
}) {
  return (
    <Modal open ariaLabel={title} onClose={onClose} width={570}>
      <form onSubmit={(e) => { e.preventDefault(); if (!disabled && !pending) onSave(); }}>
        <header className="flex items-center justify-between border-b border-line px-5 py-3">
          <h2 className="text-[15px] font-semibold">{title}</h2>
          <Button size="icon" icon={X} aria-label="Close editor" disabled={pending} onClick={onClose} />
        </header>
        <div className="flex max-h-[62vh] flex-col gap-4 overflow-y-auto p-5">
          {children}
          {error != null && <ErrorBox message={qError(error) ?? "Could not save"} compact />}
        </div>
        <footer className="flex justify-end gap-2 border-t border-line px-5 py-3">
          <Button disabled={pending} onClick={onClose}>Cancel</Button>
          <Button type="submit" variant="primary" icon={Check} disabled={pending || disabled}>{pending ? "Saving…" : "Save"}</Button>
        </footer>
      </form>
    </Modal>
  );
}

export function NewModule({ modules, onClose, onCreated }: { modules: CatalogModule[]; onClose: () => void; onCreated: (file: string) => void }) {
  const [name, setName] = useState("");
  const [app, setApp] = useState("");
  const create = useLabCommand<{ id: string; name: string; package: string }, string>("lab_catalog_create");
  const id = catalogId(name, modules.map((m) => m.file.slice(8, -5)), "module");
  return (
    <Editor title="New module" onClose={onClose} error={create.error} pending={create.isPending} disabled={!name.trim() || !app.trim()}
      onSave={() => create.mutate({ id, name: name.trim(), package: app.trim() }, { onSuccess: onCreated })}>
      <Input label="Module name" data-autofocus value={name} placeholder="Order entry" onChange={(e) => setName(e.target.value)} />
      <Input label="Android package" mono value={app} placeholder="com.example.shop" onChange={(e) => setApp(e.target.value)} />
      <p className="text-[12px] text-muted">Start with screen checks. Add local routes or an external service provider and blocked paths in <code>catalog/{id}.toml</code> to enable navigation.</p>
    </Editor>
  );
}

interface Props {
  module: CatalogModule;
  onClose: () => void;
  onSaved: (id: string) => void;
}

function useSave({ module, onSaved }: Props) {
  const save = useLabCommand<{ file: string; revision: string; addition: { scenario: CatalogScenario } | { action: CatalogAction } }>("lab_catalog_save");
  return {
    pending: save.isPending,
    error: save.error,
    add: (addition: { scenario: CatalogScenario } | { action: CatalogAction }) => {
      save.mutate({ file: module.file, revision: module.revision, addition }, {
        onSuccess: () => onSaved("action" in addition ? addition.action.id : addition.scenario.id),
      });
    },
  };
}

export function NewScenario(props: Props) {
  const { module, onClose } = props;
  const { pending, error, add } = useSave(props);
  const [name, setName] = useState("");
  const [feature, setFeature] = useState("");
  const [requires, setRequires] = useState("");
  const [path, setPath] = useState<CatalogAction[]>([]);
  const [request, setRequest] = useState("");
  const [problem, setProblem] = useState("");
  const [inputs, setInputs] = useState<Record<string, string>>({});
  const params = parameters(path);
  const eligible = compatibleActions(module, path);
  const navigate = !!module.fresh_install || actionMode(path) === "navigate";
  const services = module.local ?? module.cockpit;
  const missing = navigate && (!services || !module.block.length);
  return (
    <Editor title="Compose scenario" onClose={onClose} error={error} pending={pending}
      disabled={missing || !!request.trim() || !path.length || !name.trim() || !feature.trim() || !requires.trim() || params.some((p) => !inputs[p]?.trim())}
      onSave={() => add({ scenario: makeScenario(module, path, name, feature, requires, inputs) })}>
      <div className="grid grid-cols-2 gap-3">
        <Input label="Scenario name" data-autofocus value={name} onChange={(e) => setName(e.target.value)} />
        <Input label="Feature" list="catalog-features" value={feature} onChange={(e) => setFeature(e.target.value)} />
        <datalist id="catalog-features">{[...new Set(module.scenarios.map((s) => s.feature))].map((f) => <option value={f} key={f} />)}</datalist>
      </div>
      <Input label="Required starting state" value={requires} placeholder="The screen and test data needed for this run" onChange={(e) => setRequires(e.target.value)} />
      <div className="space-y-2">
        <div className="flex items-end gap-2">
          <div className="min-w-0 flex-1">
            <Input label="Draft from action names" value={request} placeholder="Open cart, then check total"
              onChange={(e) => { setRequest(e.target.value); setProblem(""); }} />
          </div>
          <Button type="button" disabled={!request.trim() || pending} onClick={() => {
            try {
              setPath(proposeActions(module, request, path));
              setProblem("");
              setRequest("");
            } catch (reason) {
              setProblem(qError(reason) ?? "Check the action names.");
            }
          }}>Add to draft</Button>
        </div>
        {problem && <p className="text-xs text-danger" role="alert">{problem}</p>}
        {path.length > 0 && <p className="break-words text-xs text-muted">
          {module.fresh_install?.avd ?? "Select device before running"} · {services?.fixture?.id ?? "No fixture selected"} · {path.flatMap((a) => a.steps).filter((s) => s.tap || s.type_var).length} inputs
        </p>}
      </div>
      <div className="space-y-2">
        {path.map((a, i) => (
          <div className="anim-view-enter flex items-center gap-2 rounded-lg bg-surface-2 px-3 py-2 text-[12px]" key={i}>
            <span className="font-mono text-muted">{i + 1}</span>
            <div className="min-w-0 flex-1 break-words font-medium">
              {a.name}
              <details className="mt-1 text-muted">
                <summary className="cursor-pointer">Review {a.steps.length} steps</summary>
                {a.steps.map((s, index) => <div key={index} className="mt-1 font-mono">
                  {s.tap ? "Tap" : s.type_var ? "Type" : "Check"} {s.visible}
                  {s.equals_var ? ` = ${s.equals_var}` : s.equals != null ? ` = ${s.equals}` : ""}
                </div>)}
              </details>
            </div>
            <span className="max-w-[45%] truncate text-muted">{a.from} → {a.to}</span>
          </div>
        ))}
        <div className="flex items-end gap-2">
          <Select label={path.length ? "Next action from " + path[path.length - 1]?.to : "First action"} value="" disabled={!eligible.length}
            onChange={(e) => { const action = eligible.find((a) => a.id === e.target.value); if (action) setPath([...path, action]); }}>
            <option value="" disabled>{eligible.length ? "Choose an action" : "No matching actions"}</option>
            {eligible.map((a) => <option value={a.id} key={a.id}>{a.name} · {a.from} → {a.to}</option>)}
          </Select>
          <Button size="icon" icon={Undo2} aria-label="Remove last action" disabled={!path.length} onClick={() => setPath(path.slice(0, -1))} />
        </div>
      </div>
      {params.length > 0 && <div className="grid grid-cols-2 gap-3">
        {params.map((p) => <Input key={p} mono label={p} value={inputs[p] ?? ""} onChange={(e) => setInputs({ ...inputs, [p]: e.target.value })} />)}
      </div>}
      <p role="status" className="text-[12px] text-muted">{missing ? "Add services and blocked paths to the module before saving navigation." : navigate ? "Navigation requires local services. Only use non-sensitive test values." : "Read-only checks on the current screen."}</p>
    </Editor>
  );
}

const newStep = (): CatalogStep => ({ visible: "" });

export function NewAction(props: Props) {
  const { module, onClose } = props;
  const { pending, error, add } = useSave(props);
  const [name, setName] = useState("");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [steps, setSteps] = useState<CatalogStep[]>([newStep()]);
  const [useSaved, setUseSaved] = useState(false);
  const saved = useScreenMap(module.app, false, useSaved);
  const map = useSaved ? saved.data?.map : undefined;
  const screens = map?.app === module.app ? map.screens : [];
  const states = [...new Set([...module.actions.flatMap((a) => [a.from, a.to]), ...screens.map((s) => s.name)])];
  const ids = [...new Set(screens.flatMap((s) => s.elements.filter((e) => e.kind === "testId").map((e) => e.id)))];
  const id = catalogId(name, module.actions.map((a) => a.id), "action");
  const update = (index: number, step: CatalogStep) => setSteps(steps.map((s, i) => i === index ? step : s));
  const endsWithInput = steps[steps.length - 1]?.tap || steps[steps.length - 1]?.type_var != null;
  const invalid = steps.some((s) => !s.visible.trim() || s.equals_var?.trim() === "" || s.type_var?.trim() === "" ||
    ((s.tap || s.type_var != null) && module.inspect_only.includes(s.visible)));
  return (
    <Editor title="New reusable action" pending={pending} error={error} onClose={onClose}
      disabled={!name.trim() || !from.trim() || invalid || endsWithInput}
      onSave={() => add({ action: { id, name: name.trim(), from: from.trim(), to: to.trim() || from.trim(), steps } })}>
      <Input label="Action name" data-autofocus value={name} onChange={(e) => setName(e.target.value)} />
      <div className="grid grid-cols-2 gap-3">
        <Input label="Start state" list="catalog-states" value={from} onChange={(e) => setFrom(e.target.value)} />
        <Input label="End state" list="catalog-states" value={to} placeholder={from || "Same state"} onChange={(e) => setTo(e.target.value)} />
        <datalist id="catalog-states">{states.map((s) => <option key={s} value={s} />)}</datalist>
        <datalist id="catalog-ids">{ids.map((s) => <option key={s} value={s} />)}</datalist>
      </div>
      {!useSaved && <Button size="sm" onClick={() => setUseSaved(true)}>Suggest IDs from saved map</Button>}
      {useSaved && !ids.length && <p className="text-[12px] text-muted">{saved.isPending ? "Loading saved IDs…" : "No saved testIDs available."}</p>}
      <p className="text-[12px] text-muted">{ids.length ? ids.length + " testIDs from Screen map. " : ""}Every step checks visibility. Finish with a check. Keep credentials out of actions.</p>
      {steps.map((s, i) => {
        const kind = s.tap ? "tap" : s.type_var != null ? "type" : s.equals_var != null ? "parameter" : "check";
        const protectedId = module.inspect_only.includes(s.visible);
        return (
          <div key={i} className="anim-view-enter grid grid-cols-[minmax(0,1fr)_148px_auto] items-end gap-2 border-t border-line pt-3">
            <Input label={"Step " + (i + 1) + " · testID"} list="catalog-ids" mono value={s.visible} onChange={(e) => update(i, { ...s, visible: e.target.value })} />
            <Select label="Action" value={kind} onChange={(e) => {
              const v = e.target.value;
              update(i, { visible: s.visible, tap: v === "tap", type_var: v === "type" ? "" : undefined, equals_var: v === "parameter" ? "" : undefined });
            }}>
              <option value="check">Check</option><option value="parameter">Check a value</option>
              <option value="tap" disabled={protectedId}>Check and tap</option><option value="type" disabled={protectedId}>Type a value</option>
            </Select>
            <Button icon={X} size="icon" aria-label={"Remove step " + (i + 1)} disabled={steps.length === 1} onClick={() => setSteps(steps.filter((_, j) => i !== j))} />
            <div className="col-span-2">
              {kind === "type" || kind === "parameter" ?
                <Input label="Parameter name" mono value={s.equals_var ?? s.type_var ?? ""} onChange={(e) => update(i, { ...s, [kind === "type" ? "type_var" : "equals_var"]: e.target.value })} /> :
                <Input label="Expected text (optional)" value={s.equals ?? ""} onChange={(e) => update(i, { ...s, equals: e.target.value || undefined })} />}
            </div>
            {protectedId && <span className="col-span-3 text-[12px] text-warn">This element is protected. Only checks are allowed.</span>}
          </div>
        );
      })}
      <div><Button icon={Plus} onClick={() => setSteps([...steps, newStep()])}>{endsWithInput ? "Add destination check" : "Add step"}</Button></div>
    </Editor>
  );
}
