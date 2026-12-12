import { useState } from "react";
import clsx from "clsx";
import { Check, CircleCheck, CircleAlert, FileText, Plus, Shield, Trash2, User, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { Select } from "../../components/ui/Select";
import { Toggle } from "../../components/ui/Toggle";
import { useAvdsQuery } from "../../queries/emulators";
import { toast } from "../../components/ui/toast";
import { qError } from "../../lib/query";
import { useLabCommand, useLabReady } from "../../queries/lab";
import { useRoutesStatus } from "../../queries/routes";
import type { RouteStatus } from "../../store/types";
import { RunRecipe } from "./RunSettings";
import { useLabSession } from "./setupStore";
import {
  accountFields,
  environmentTitle,
  fromRecipe,
  isSecretName,
  secretLabel,
  stored,
  toRecipe,
} from "./environment";
import type { Lab, LabEnvironment, LabGuardRequest } from "./types";

const fail = (fallback: string) => (e: unknown) => toast(qError(e) ?? fallback, "danger");

function Section({ title, icon: Icon, hint, actions, children }: { title: string; icon?: typeof User; hint?: string; actions?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section className="mb-4 rounded-[10px] bg-surface ring-1 ring-line">
      <header className="flex items-center gap-2 border-b border-line px-3.5 py-2.5">
        {Icon && <Icon size={14} className="text-muted" />}
        <h2 className="text-[13px] font-semibold">{title}</h2>
        {hint && <span className="min-w-0 flex-1 truncate text-[12px] text-muted">{hint}</span>}
        {actions && <span className="ml-auto flex shrink-0 gap-1">{actions}</span>}
      </header>
      {children}
    </section>
  );
}

function Readiness({ env, serial, version }: { env: LabEnvironment; serial: string | null; version: unknown }) {
  const ready = useLabReady(env.file, serial, version);
  const [open, setOpen] = useState(false);
  const checks = ready.data ?? [];
  const failing = checks.filter((c) => !c.ok);
  const allOk = checks.length > 0 && failing.length === 0;
  const shown = open ? checks : failing;
  return (
    <div className="mb-4 rounded-[10px] bg-surface-2 px-4 py-2.5" role="status" aria-label="Ready to run">
      <div className="flex items-center gap-2 text-[13px] font-semibold">
        {allOk ? <CircleCheck size={15} className="text-ok" /> : <CircleAlert size={15} className={checks.length ? "text-danger" : "text-muted"} />}
        {ready.isLoading ? "Checking" : allOk ? "Ready to run" : `${failing.length} ${failing.length === 1 ? "thing" : "things"} to fix before running`}
        {ready.error && <span className="font-normal text-danger">{qError(ready.error)}</span>}
        {checks.length > 0 && (
          <button type="button" onClick={() => setOpen((o) => !o)} className="focus-ring ml-auto rounded px-1 text-[12px] font-normal text-muted hover:text-txt">
            {open ? "Hide checks" : `Show all ${checks.length} checks`}
          </button>
        )}
      </div>
      {shown.length > 0 && (
        <ul className="mt-2 grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-x-4 gap-y-1">
          {shown.map((c) => (
            <li key={c.id} className="flex min-w-0 items-start gap-1.5 text-[12px]" title={c.detail}>
              {c.ok ? <Check size={13} className="mt-[2px] shrink-0 text-ok" /> : <X size={13} className="mt-[2px] shrink-0 text-danger" />}
              <span className="min-w-0">
                <span className="font-medium">{c.title}</span>
                <span className={clsx("block truncate", c.ok ? "text-muted" : "text-danger")}>{c.detail}</span>
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function SecretRow({ name, isSet, onSaved }: { name: string; isSet: boolean; onSaved: () => void }) {
  const [value, setValue] = useState("");
  const save = useLabCommand<{ name: string; value: string }>("lab_set_secret");
  return (
    <form
      className="flex items-end gap-2 px-3.5 py-2"
      onSubmit={(e) => {
        e.preventDefault();
        if (!value) return;
        save.mutate({ name, value }, { onSuccess: () => { setValue(""); onSaved(); }, onError: fail("Could not save this value") });
      }}
    >
      <div className="min-w-0 flex-1">
        <Input
          label={`${secretLabel(name)} ${isSet ? "(saved)" : ""}`.trim()}
          mono
          type="password"
          autoComplete="off"
          value={value}
          placeholder={isSet ? "Type to replace" : name.endsWith("_USER") ? "User ID or employee number" : "Enter value"}
          onChange={(e) => setValue(e.target.value)}
        />
      </div>
      <Button type="submit" size="sm" disabled={!value || save.isPending}>
        Save
      </Button>
    </form>
  );
}

function AccountCard({ env, lab, save }: { env: LabEnvironment; lab: Lab; save: (next: LabEnvironment) => void }) {
  const [adding, setAdding] = useState("");
  const names = accountFields(env);
  const set = lab.secretsSet ?? [];
  const unsupported = env.secrets?.some((name) => !isSecretName(name));
  const valid = isSecretName(adding) && !names.includes(adding);
  return (
    <Section title="Test account" icon={User} hint="stays on this Mac, ignored by git">
      <p className="px-3.5 pt-3 text-[12px] text-muted">Save the user ID and password separately. Tests refer to the names above each field.</p>
      {unsupported && (
        <div role="alert" className="mx-3.5 mt-2 flex items-center gap-3 rounded-lg bg-warn/10 p-3 text-[12px] text-warn">
          <p className="flex-1">Argent cannot resolve a key starting with a digit. Save both login fields, then unlink unsupported names. Stored values stay on this Mac.</p>
          <Button
            size="sm"
            disabled={!names.slice(0, 2).every((name) => set.includes(name))}
            onClick={() => save({ ...env, secrets: names })}
          >
            Unlink unsupported names
          </Button>
        </div>
      )}
      <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,310px),1fr))]">
        {names.map((name) => (
          <SecretRow
            key={name}
            name={name}
            isSet={set.includes(name)}
            onSaved={() => {
              if (!env.secrets?.includes(name)) save({ ...env, secrets: [...(env.secrets ?? []), name] });
            }}
          />
        ))}
      </div>
      <form
        className="flex items-end gap-2 border-t border-line px-3.5 py-2.5"
        onSubmit={(e) => {
          e.preventDefault();
          if (!valid) return;
          save({ ...env, secrets: [...(env.secrets ?? []), adding] });
          setAdding("");
        }}
      >
        <div className="min-w-0 flex-1">
          <Input mono label="Additional key name" placeholder="APP_API_KEY" value={adding} onChange={(e) => setAdding(e.target.value.toUpperCase())} />
          {adding && !valid && (
            <span className="mt-1 block text-[11px] text-warn" role="status">
              {names.includes(adding) ? "This key already has a field." : "Use a name like APP_PIN. Enter the value after adding the key."}
            </span>
          )}
        </div>
        <Button type="submit" size="sm" icon={Plus} disabled={!valid}>
          Add
        </Button>
      </form>
    </Section>
  );
}

type RouteMode = "off" | "use" | "block";

function RoutesList({ env, save }: { env: LabEnvironment; save: (next: LabEnvironment) => void }) {
  const { files } = useRoutesStatus();
  const routes = [...new Map<string, RouteStatus>(files.flatMap((f) => f.routes).map((r) => [r.id, r])).values()];
  const used = env.routes ?? [];
  const requests = env.guard?.requests ?? [];
  if (routes.length === 0) {
    return <p className="px-3.5 pt-3 text-[12px] text-muted">No routes loaded. Add a route file in Routes to send requests to a local service.</p>;
  }
  const blockRule = (r: RouteStatus): LabGuardRequest => ({ method: "*", path: `${r.path_prefix}*`, ...(r.host ? { host: r.host } : {}) });
  const isBlock = (r: RouteStatus) => (q: LabGuardRequest) => q.method === "*" && q.path === blockRule(r).path;
  const mode = (r: RouteStatus): RouteMode => (used.includes(r.id) ? "use" : requests.some(isBlock(r)) ? "block" : "off");
  const set = (r: RouteStatus, next: RouteMode) => {
    const rest = requests.filter((q) => !isBlock(r)(q));
    save({
      ...env,
      routes: next === "use" ? [...used.filter((id) => id !== r.id), r.id] : used.filter((id) => id !== r.id),
      guard: { ...env.guard, requests: next === "block" ? [...rest, blockRule(r)] : rest },
    });
  };
  return (
    <ul className="px-3.5 pt-2">
      {routes.map((r) => (
        <li key={r.id} className="flex items-center gap-2 py-1 text-[12px]">
          <div className="min-w-0 flex-1">
            <p className="truncate font-semibold text-txt">{r.id}</p>
            <p className="truncate font-mono text-[11px] text-muted">
              {r.host ? `${r.host}` : ""}
              {r.path_prefix} → {r.target}
            </p>
          </div>
          <div role="radiogroup" aria-label={`${r.id} during a run`} className="flex rounded-[8px] bg-surface-2 p-0.5">
            {(
              [
                ["off", "Off"],
                ["use", "Local"],
                ["block", "Block"],
              ] as const
            ).map(([value, label]) => (
              <button
                key={value}
                type="button"
                role="radio"
                aria-checked={mode(r) === value}
                onClick={() => set(r, value)}
                className={clsx(
                  "focus-ring rounded-[6px] px-2 py-0.5 text-[11px]",
                  mode(r) !== value && "text-muted hover:text-txt",
                  mode(r) === value && value === "use" && "bg-accent/[0.18] text-txt",
                  mode(r) === value && value === "block" && "bg-danger/10 text-danger",
                  mode(r) === value && value === "off" && "text-txt ring-1 ring-line",
                )}
              >
                {label}
              </button>
            ))}
          </div>
        </li>
      ))}
    </ul>
  );
}

function GuardCard({ env, save }: { env: LabEnvironment; save: (next: LabEnvironment) => void }) {
  const allowWrites = useLabSession((s) => s.allowWrites);
  const setAllowWrites = useLabSession((s) => s.setAllowWrites);
  const [method, setMethod] = useState("POST");
  const [path, setPath] = useState("");
  const requests = env.guard?.requests ?? [];
  const setRequests = (next: LabGuardRequest[]) => save({ ...env, guard: { ...env.guard, requests: next } });
  const valid = path.startsWith("/") && !/\s/.test(path) && !requests.some((r) => r.method === method && r.path === path);
  return (
    <Section title="Protection" icon={Shield} hint="send requests to your routes or refuse them during a run">
      <p className="px-3.5 pt-3 text-[11px] font-medium text-muted">Your routes</p>
      <RoutesList env={env} save={save} />
      <p className="mt-2 border-t border-line px-3.5 pt-3 text-[11px] font-medium text-muted">Blocked requests</p>
      {requests.length === 0 && <p className="px-3.5 pt-1 text-[12px] text-muted">None. Add one here, or with Block in Lab on a request in Requests.</p>}
      <ul className="px-3.5 pt-1">
        {requests.map((r, i) => (
          <li key={`${r.method} ${r.path}`} className="flex items-center gap-2 py-1 font-mono text-[12px]">
            <span className="w-12 font-semibold">{r.method === "*" ? "ANY" : r.method}</span>
            <span className="min-w-0 flex-1 truncate">{r.path}</span>
            <span className={clsx("rounded-full px-2 py-0.5 font-sans text-[11px]", allowWrites ? "bg-surface-2 text-muted" : "bg-danger/10 text-danger")}>
              {allowWrites ? "allowed" : "blocked"}
            </span>
            <Button size="icon" icon={X} aria-label={`Remove ${r.method} ${r.path}`} onClick={() => setRequests(requests.filter((_, j) => j !== i))} />
          </li>
        ))}
      </ul>
      <form
        className="flex items-end gap-2 px-3.5 py-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (!valid) return;
          setRequests([...requests, { method, path }]);
          setPath("");
        }}
      >
        <select aria-label="Method" value={method} onChange={(e) => setMethod(e.target.value)} className="focus-ring h-8 rounded-[8px] bg-surface-2 px-2 font-mono text-[12px] ring-1 ring-line">
          {["POST", "PUT", "PATCH", "DELETE", "*"].map((m) => (
            <option key={m} value={m}>
              {m === "*" ? "ANY" : m}
            </option>
          ))}
        </select>
        <div className="min-w-0 flex-1">
          <Input mono aria-label="Path pattern" placeholder="/orders/*" value={path} onChange={(e) => setPath(e.target.value)} />
        </div>
        <Button type="submit" size="sm" icon={Plus} disabled={!valid}>
          Add
        </Button>
      </form>
      <label className="flex items-center gap-2 border-t border-line px-3.5 py-2.5 text-[12px]">
        <Toggle checked={allowWrites} onChange={setAllowWrites} label="Let blocked requests through on the next runs" />
        <span>Let blocked requests through on the next runs</span>
        <span className="text-muted">until Beholder restarts</span>
      </label>
    </Section>
  );
}

function DetailsCard({ env, save }: { env: LabEnvironment; save: (next: LabEnvironment) => void }) {
  const commit = (patch: Partial<LabEnvironment>) => save({ ...env, ...patch });
  const vars = env.vars ?? {};
  const avds = useAvdsQuery().data ?? [];
  return (
    <Section title="Details">
      <div className="grid grid-cols-4 gap-3 px-3.5 py-3">
        <Input label="App package" mono defaultValue={env.app} onBlur={(e) => e.target.value !== env.app && commit({ app: e.target.value })} />
        <Input label="Country" defaultValue={vars.country ?? ""} onBlur={(e) => e.target.value !== (vars.country ?? "") && commit({ vars: { ...vars, country: e.target.value } })} />
        <Input label="Role" defaultValue={env.role ?? ""} onBlur={(e) => e.target.value !== (env.role ?? "") && commit({ role: e.target.value })} />
        <Select label="Emulator to start" value={env.avd ?? ""} onChange={(e) => commit({ avd: e.target.value || undefined })}>
          <option value="">The device in the top bar</option>
          {avds.map((a) => (
            <option key={a.name} value={a.name}>
              {a.name.replace(/_/g, " ")}
            </option>
          ))}
          {env.avd && !avds.some((a) => a.name === env.avd) && <option value={env.avd}>{env.avd}</option>}
        </Select>
      </div>
    </Section>
  );
}

export function EnvironmentPanel({
  env,
  lab,
  serial,
  runBar,
  busy,
  onDelete,
}: {
  env: LabEnvironment;
  lab: Lab;
  serial: string | null;
  runBar: React.ReactNode;
  busy: boolean;
  onDelete: () => void;
}) {
  const saveEnv = useLabCommand<{ file: string; environment: unknown }, string>("lab_save_environment");
  const open = useLabCommand<{ path: string }>("lab_open");
  const save = (next: LabEnvironment) => saveEnv.mutate({ file: env.file, environment: stored(next) }, { onError: fail("Could not save the environment") });
  const apk = env.apk?.split("/").pop();
  const subtitle = [env.app, apk, env.vars?.country, env.role].filter(Boolean).join(" · ");

  return (
    <div className="min-w-0 flex-1 overflow-auto px-6 py-5">
      {runBar}
      <div className="mb-4 flex items-start gap-4">
        <div className="min-w-0">
          <h1 className="text-[22px] font-semibold tracking-tight">{environmentTitle(env.file)}</h1>
          <p className="mt-1 truncate text-[12px] text-muted">{subtitle}</p>
        </div>
        <div className="ml-auto flex shrink-0 items-center gap-1.5">
          <Button icon={FileText} onClick={() => open.mutate({ path: env.file }, { onError: fail("Could not open the file") })}>
            Open file
          </Button>
          <Button variant="danger" icon={Trash2} disabled={busy} onClick={onDelete}>
            Delete
          </Button>
        </div>
      </div>

      <Readiness env={env} serial={serial} version={lab} />

      <Section title="Before each test" hint="what happens to the app before every test that runs in this environment">
        <RunRecipe value={toRecipe(env)} tests={lab.tests} appHint={env.app} rowsLabel="The test" onChange={(next) => save(fromRecipe(env, next))} />
        <div className="flex flex-wrap items-center gap-x-5 gap-y-2 border-t border-line px-3.5 py-2.5 text-[12px]">
          <label className="flex items-center gap-2" title="After clearing data, open the app and wait until a CodePush update is downloaded, applied and the app has restarted">
            <Toggle checked={Boolean(env.wait_updates)} onChange={(v) => save({ ...env, wait_updates: v })} label="Wait for the app update" />
            Wait for the app update
          </label>
          <label className="flex items-center gap-2">
            <Toggle checked={Boolean(env.sync_clock)} onChange={(v) => save({ ...env, sync_clock: v })} label="Sync the device clock" />
            Sync the device clock
          </label>
          <label className="flex items-center gap-2">
            <Toggle checked={Boolean(env.capture)} onChange={(v) => save({ ...env, capture: v })} label="Capture traffic" />
            Capture traffic
          </label>
        </div>
      </Section>

      <div className="grid grid-cols-2 gap-4">
        <AccountCard env={env} lab={lab} save={save} />
        <GuardCard env={env} save={save} />
      </div>

      <DetailsCard key={env.file} env={env} save={save} />

    </div>
  );
}
