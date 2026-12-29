import { useId, useState, type FormEvent, type ReactNode } from "react";
import clsx from "clsx";
import { Check, KeyRound, Laptop, Replace, Sparkles, Trash2, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Chip } from "../../components/ui/Chip";
import { Drawer } from "../../components/ui/Drawer";
import { Input } from "../../components/ui/Input";
import type { MenuIcon } from "../../components/ui/Menu";
import { Select } from "../../components/ui/Select";
import { toast } from "../../components/ui/toast";
import { Toggle } from "../../components/ui/Toggle";
import { qError } from "../../lib/query";
import { useAvdsQuery } from "../../queries/emulators";
import { useLabCommand } from "../../queries/lab";
import { useMocks } from "../../queries/mocks";
import { useRouteFiles } from "../../queries/routes";
import { useTraffic } from "../../store/traffic";
import { fileName, readable } from "./combos";
import { environmentTitle, missingFrom, named, nameProblem, newEnvironment, ordersRule, protects, stored, whoAnswers, withMocks, withProtection, withServices } from "./environment";
import { buildLabel, useRemoteBuilds, VersionPicker } from "./RunSettings";
import { useLabSession } from "./setupStore";
import { testName } from "./summary";
import type { Lab, LabEnvironment, LabProfile, LabTest } from "./types";

const fail = (fallback: string) => (e: unknown) => toast(qError(e) ?? fallback, "danger");

interface CardProps {
  label: string;
  hint: string;
  icon: MenuIcon;
}

function Card({ label, hint, icon: Icon, name, checked, onChange }: CardProps & { name?: string; checked: boolean; onChange: (checked: boolean) => void }) {
  return (
    <label className={clsx("flex cursor-pointer items-start gap-2.5 rounded-[10px] p-3 has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-accent",
      checked ? "bg-accent/14 shadow-[inset_0_0_0_1px_var(--accent)]" : "bg-surface-2 hover:brightness-110")}>
      <input type={name ? "radio" : "checkbox"} name={name} className="sr-only" checked={checked} onChange={(e) => onChange(e.target.checked)} />
      <Icon size={16} className={clsx("mt-0.5 shrink-0", checked ? "text-accent" : "text-muted")} />
      <span className="min-w-0 flex-1"><span className="block font-semibold text-txt">{label}</span><span className="mt-0.5 block text-muted">{hint}</span></span>
      {!name && <Check size={14} aria-hidden="true" className={clsx("mt-0.5 shrink-0 text-accent", !checked && "invisible")} />}
    </label>
  );
}

function Cards({ legend, children }: { legend: string; children: ReactNode }) {
  return (
    <fieldset>
      <legend className="mb-2 font-medium text-txt">{legend}</legend>
      <div className="grid grid-cols-2 gap-2">{children}</div>
    </fieldset>
  );
}

function Chips({ label, children }: { label: string; children: ReactNode }) {
  const id = useId();
  return (
    <div>
      <p id={id} className="mb-2 font-medium text-txt">{label}</p>
      <div role="group" aria-labelledby={id} className="flex flex-wrap gap-1.5">{children}</div>
    </div>
  );
}

function Missing({ text, action, view, onClose }: { text: string; action: string; view: "mocks" | "routes"; onClose: () => void }) {
  return (
    <p className="mt-2 flex items-center gap-3 text-muted">
      {text}
      <Button onClick={() => { onClose(); useTraffic.getState().setActiveView(view); }}>{action}</Button>
    </p>
  );
}

function Shell({ kind, title, file, note, children, missing, busy, onClose, onSubmit, onDelete }: {
  kind: string; title: string; file?: string; note?: ReactNode; children: ReactNode; missing?: string; busy: boolean; onClose: () => void; onSubmit: () => void; onDelete: () => void;
}) {
  const [asking, setAsking] = useState(false);
  const reason = useId();
  const disabled = busy || Boolean(missing);
  const heading = file ? `Edit ${title}` : `New ${kind}`;
  function submit(e: FormEvent) {
    e.preventDefault();
    if (!disabled) onSubmit();
  }
  return (
    <Drawer open onClose={onClose} width={480} ariaLabel={heading}>
      <form className="flex min-h-0 flex-1 flex-col text-[12px]" onSubmit={submit}>
        <header className="flex shrink-0 items-start gap-3 border-b border-line px-5 py-4">
          <h2 className="min-w-0 flex-1 text-[15px] font-semibold text-txt">{heading}</h2>
          <Button size="icon" icon={X} aria-label="Close" title="Close" onClick={onClose} />
        </header>
        <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-5 py-4">{children}</div>
        <footer className="shrink-0 border-t border-line px-5 py-3">
          {asking ? (
            <div role="alertdialog" aria-label={`Delete ${title}?`} className="flex items-center gap-2">
              <span className="flex-1 text-txt">Delete {title}?</span>
              <Button autoFocus onClick={() => setAsking(false)}>Keep it</Button>
              <Button variant="danger" onClick={onDelete}>Delete</Button>
            </div>
          ) : (
            <div className="flex items-center gap-2">
              {file && <Button variant="danger" icon={Trash2} onClick={() => setAsking(true)}>Delete</Button>}
              {note}
              <span id={reason} aria-live="polite" className="min-w-0 flex-1 text-right text-muted">{missing}</span>
              <Button type="submit" variant="primary" disabled={disabled} aria-describedby={reason}>{file ? "Save" : `Create ${kind}`}</Button>
            </div>
          )}
        </footer>
      </form>
    </Drawer>
  );
}

function signInTests(lab: Lab, current?: string): LabTest[] {
  const used = new Set([...(lab.environments ?? []), ...(lab.profiles ?? [])].map((x) => x.sign_in));
  return lab.tests.filter((t) => t.path === current || used.has(t.path) || /(sign|log)[-_]?in\b/i.test(t.path));
}

function SignIn({ lab, value, none, onChange }: { lab: Lab; value?: string; none: string; onChange: (value?: string) => void }) {
  return (
    <Select label="Sign in with" value={value ?? ""} onChange={(e) => onChange(e.target.value || undefined)}>
      <option value="">{none}</option>
      {signInTests(lab, value).map((t) => <option key={t.path} value={t.path}>{testName(t.path)}</option>)}
    </Select>
  );
}

interface EditorProps<T> {
  lab: Lab;
  before?: T;
  onClose: () => void;
  onSaved: (file: string) => void;
}

export function EnvironmentEditor({ lab, before, base, onClose, onSaved }: EditorProps<LabEnvironment> & { base?: LabEnvironment }) {
  const [name, setName] = useState(before ? environmentTitle(before) : "");
  const [env, setEnv] = useState<LabEnvironment>(() => before ?? newEnvironment(base?.app ?? lab.tests.find((t) => t.app)?.app ?? "", base));
  const start = useId();
  const [picking, setPicking] = useState(false);
  const create = useLabCommand<{ name: string; app: string; environment: object }, string>("lab_create_environment");
  const save = useLabCommand<{ file: string; environment: object }, string>("lab_save_environment");
  const remove = useLabCommand<{ file: string }>("lab_delete_environment");
  const groups = [...new Set((useMocks().data ?? []).flatMap((m) => m.group ?? []))];
  const services = [...new Set([...(useRouteFiles().data ?? []).flatMap((f) => f.routes.map((r) => r.id)), ...(env.routes ?? [])])];
  const remote = useRemoteBuilds().find((b) => b.url === env.apk);
  const change = (patch: Partial<LabEnvironment>) => setEnv((current) => ({ ...current, ...patch }));
  const slug = fileName(name);
  const [mocked, local] = [env.mocks !== undefined, env.routes !== undefined];
  async function submit() {
    try {
      const environment = stored(named({ ...env, file: before?.file ?? slug }, name));
      onSaved(await (before ? save.mutateAsync({ file: before.file, environment }) : create.mutateAsync({ name: slug, app: env.app, environment })));
    } catch (e) {
      fail("Could not save the environment")(e);
    }
  }
  return (
    <Shell kind="environment" title={before ? environmentTitle(before) : name} file={before?.file} missing={nameProblem(before || slug ? name : "", before?.file, lab.environments) ?? missingFrom(env)} busy={create.isPending || save.isPending}
      note={before && <Button onClick={() => { onClose(); useLabSession.getState().selectTest(before.file); }}>More settings</Button>}
      onClose={onClose} onSubmit={submit}
      onDelete={() => before && remove.mutate({ file: before.file }, { onSuccess: onClose, onError: fail("Could not delete the environment") })}>
      <Input label="Name" autoFocus={!before} maxLength={60} placeholder="Shop QA with mocks" value={name} onChange={(e) => setName(e.target.value)} />
      {!before && !base && <Input label="App package" mono placeholder="com.example.app" value={env.app} onChange={(e) => change({ app: e.target.value.trim() })} />}
      <div>
        <p className="mb-2 font-medium text-txt">App</p>
        <div className="flex items-center gap-3 rounded-[10px] bg-surface-2 p-3">
          <span className="min-w-0 flex-1 truncate text-txt" title={env.apk}>{remote ? buildLabel(remote) : env.apk?.split("/").pop() ?? "Installed app"}</span>
          <Button aria-expanded={picking} onClick={() => setPicking(!picking)}>{picking ? "Done" : "Change"}</Button>
        </div>
        {picking && <div className="mt-3"><VersionPicker value={env.apk} onPick={(apk) => change({ apk })} /></div>}
      </div>
      <div>
        <Cards legend="Request handling">
          <Card label="Mocks" hint="Saved responses" icon={Replace} checked={mocked} onChange={(on) => setEnv(withMocks(env, on, groups))} />
          <Card label="Local service" hint="On this Mac" icon={Laptop} checked={local} onChange={(on) => setEnv(withServices(env, on, services))} />
        </Cards>
        <p aria-live="polite" className={clsx("mt-2", env.guard?.local_only ? "text-muted" : "text-warn")}>{whoAnswers(env)}</p>
        {mocked && (groups.length || env.mocks ? (
          <div className="mt-3">
            <Select label="Group of mocks" value={env.mocks ?? ""} onChange={(e) => change({ mocks: e.target.value })}>
              {[...new Set([...groups, ...(env.mocks ? [env.mocks] : [])])].map((group) => <option key={group}>{group}</option>)}
            </Select>
          </div>
        ) : <Missing text="Put your mocks in a group first." action="Open Mocks" view="mocks" onClose={onClose} />)}
        {local && (services.length ? (
          <div className="mt-3">
            <Chips label="Services">
              {services.map((id) => (
                <Chip key={id} selected={env.routes?.includes(id)} onClick={() => change({ routes: env.routes?.includes(id) ? env.routes.filter((r) => r !== id) : [...(env.routes ?? []), id] })}>{id}</Chip>
              ))}
            </Chips>
          </div>
        ) : <Missing text="Add the service in Routes first." action="Open Routes" view="routes" onClose={onClose} />)}
      </div>
      <label className="flex items-center justify-between gap-3">
        Local only
        <Toggle label="Local only" checked={!!env.guard?.local_only}
          onChange={(local_only) => change({ guard: { ...env.guard, local_only } })} />
      </label>
      <Cards legend="Starting state">
        <Card name={start} label="Keep app data" hint="Reuse the session" icon={KeyRound} checked={!env.clear_data} onChange={() => change({ clear_data: false })} />
        <Card name={start} label="Clean app" hint="Clear app data" icon={Sparkles} checked={Boolean(env.clear_data)} onChange={() => change({ clear_data: true })} />
      </Cards>
      <SignIn lab={lab} value={env.sign_in} none="No sign-in step" onChange={(sign_in) => change({ sign_in })} />
      <div className="flex items-center gap-3 rounded-[10px] bg-surface-2 p-3">
        <span className="min-w-0 flex-1">
          <span className="block font-semibold text-txt">Block real orders</span>
          <span className="mt-0.5 block break-words text-muted">{ordersRule(env)}</span>
        </span>
        {!env.guard?.local_only && <Toggle checked={protects(env)} label="Block real orders" onChange={(on) => setEnv(withProtection(env, on))} />}
      </div>
    </Shell>
  );
}

export function ProfileEditor({ lab, before, onClose, onSaved }: EditorProps<LabProfile>) {
  const [name, setName] = useState(before ? environmentTitle(before) : "");
  const [profile, setProfile] = useState<LabProfile>(before ?? { file: "" });
  const save = useLabCommand<{ kind: string; file: string; value: LabProfile; create: boolean }, string>("lab_save_file");
  const remove = useLabCommand<{ kind: string; file: string }>("lab_delete_file");
  const avds = useAvdsQuery().data ?? [];
  const known = (values: (string | undefined)[]) => [...new Set(values.filter((v): v is string => Boolean(v)))];
  const roles = known([...(lab.profiles ?? []), ...(lab.environments ?? [])].map((x) => x.role));
  const countries = known([...(lab.profiles ?? []), ...(lab.environments ?? [])].map((x) => x.vars?.country));
  const change = (patch: Partial<LabProfile>) => setProfile((current) => ({ ...current, ...patch }));
  const slug = fileName(name);
  const lists = useId();
  return (
    <Shell kind="profile" title={before ? environmentTitle(before) : name} file={before?.file} missing={nameProblem(before || slug ? name : "", before?.file, lab.profiles)} busy={save.isPending}
      onClose={onClose}
      onSubmit={() => save.mutate({ kind: "profiles", file: before?.file ?? slug, value: named({ ...profile, file: before?.file ?? slug }, name), create: !before }, { onSuccess: onSaved, onError: fail("Could not save the profile") })}
      onDelete={() => before && remove.mutate({ kind: "profiles", file: before.file }, { onSuccess: onClose, onError: fail("Could not delete the profile") })}>
      <Input label="Name" autoFocus={!before} maxLength={60} placeholder="Preseller MX" value={name} onChange={(e) => setName(e.target.value)} />
      <div className="grid grid-cols-2 gap-3">
        <Input label="Role" list={`${lists}r`} value={profile.role ?? ""} onChange={(e) => change({ role: e.target.value })} />
        <Input label="Country" list={`${lists}c`} value={profile.vars?.country ?? ""} onChange={(e) => change({ vars: { ...profile.vars, country: e.target.value } })} />
        <datalist id={`${lists}r`}>{roles.map((role) => <option key={role} value={role} />)}</datalist>
        <datalist id={`${lists}c`}>{countries.map((country) => <option key={country} value={country} />)}</datalist>
      </div>
      <Chips label="Runs on">
        <Chip selected={!profile.avd} onClick={() => change({ avd: undefined })}>Same as the environment</Chip>
        {known([...avds.map((a) => a.name), profile.avd]).map((avd) => <Chip key={avd} selected={profile.avd === avd} onClick={() => change({ avd })}>{readable(avd)}</Chip>)}
      </Chips>
      <SignIn lab={lab} value={profile.sign_in} none="Same as the environment" onChange={(sign_in) => change({ sign_in })} />
    </Shell>
  );
}
