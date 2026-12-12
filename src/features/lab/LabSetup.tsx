import { useState } from "react";
import clsx from "clsx";
import { useQueryClient } from "@tanstack/react-query";
import { Check, Copy, FolderOpen, Play, RefreshCw } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Checkbox } from "../../components/ui/Checkbox";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Input } from "../../components/ui/Input";
import { Modal } from "../../components/ui/Modal";
import { toast } from "../../components/ui/toast";
import { invoke, pickFolder } from "../../lib/tauri";
import { qError } from "../../lib/query";
import { labQueryKey, useLab, useLabArgent, useLabCommand, useLabReady, useRunLab } from "../../queries/lab";
import { useLocalApksQuery } from "../../queries/apks";
import { useTraffic } from "../../store/traffic";
import { testName } from "./summary";
import { useLabSession, useLabSetup, useRunEnvironment } from "./setupStore";
import { environmentTitle } from "./environment";
import { type ApkChoice, sortApks, suggestName } from "./apkChoice";
import type { LabEnvironment } from "./types";

const STEPS = [
  { title: "Device", subtitle: "Where tests run" },
  { title: "Argent", subtitle: "Runs the tests on the device" },
  { title: "Lab folder", subtitle: "Where tests live" },
  { title: "Environment", subtitle: "App, build and permissions" },
  { title: "Test account", subtitle: "Credentials for sign-in" },
  { title: "Sign-in test", subtitle: "Record how to sign in" },
];

const INSTALL_COMMAND = "npm i -g @swmansion/argent@latest";
const NAME = /^[A-Za-z0-9_-]+$/;
const PACKAGE = /^[A-Za-z0-9._]+$/;

const PERMISSIONS = [
  { value: "android.permission.ACCESS_FINE_LOCATION", label: "Precise location" },
  { value: "android.permission.ACCESS_COARSE_LOCATION", label: "Approximate location" },
  { value: "android.permission.ACCESS_BACKGROUND_LOCATION", label: "Background location" },
  { value: "android.permission.CAMERA", label: "Camera" },
  { value: "android.permission.POST_NOTIFICATIONS", label: "Notifications" },
];

function envName(file: string): string {
  return (file.split("/").pop() ?? file).replace(/\.toml$/, "");
}

function secretPrefix(file: string): string {
  return envName(file).toUpperCase().replace(/-/g, "_");
}

function isSensitive(name: string): boolean {
  return /PASSWORD|PASS|TOKEN|KEY/.test(name.toUpperCase());
}

function toPayload(env: LabEnvironment): Omit<LabEnvironment, "file" | "secretsNeeded"> {
  const rest: Partial<LabEnvironment> = { ...env };
  delete rest.file;
  delete rest.secretsNeeded;
  return rest as Omit<LabEnvironment, "file" | "secretsNeeded">;
}

async function copy(text: string) {
  await navigator.clipboard.writeText(text);
  toast("Copied");
}

function Mono({ children }: { children: string }) {
  return (
    <pre className="max-h-[140px] overflow-auto whitespace-pre-wrap break-all rounded-[8px] bg-surface-2 px-3 py-2 font-mono text-[11px] text-txt/90">
      {children}
    </pre>
  );
}

function CheckRow({ ok, title, detail }: { ok: boolean; title: string; detail?: string }) {
  return (
    <li className="flex items-start gap-2 text-[12px]">
      <span
        className={clsx(
          "mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded-full",
          ok ? "bg-ok/20 text-ok" : "bg-danger/15 text-danger",
        )}
        aria-hidden="true"
      >
        {ok ? <Check size={11} strokeWidth={3} /> : <span className="text-[10px] font-bold">!</span>}
      </span>
      <span className="min-w-0">
        <span className="block text-txt">{title}</span>
        {detail && <span className="block break-words text-[11px] text-muted">{detail}</span>}
      </span>
    </li>
  );
}

function Option({
  selected,
  onClick,
  title,
  detail,
}: {
  selected: boolean;
  onClick: () => void;
  title: string;
  detail?: string;
}) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      onClick={onClick}
      className={clsx(
        "focus-ring flex min-w-0 flex-col rounded-[8px] px-3 py-2 text-left",
        selected ? "bg-accent/[0.1] ring-1 ring-accent/60" : "bg-surface-2 hover:brightness-110",
      )}
    >
      <span className="truncate text-[12px] font-semibold text-txt">{title}</span>
      {detail && <span className="truncate text-[11px] text-muted">{detail}</span>}
    </button>
  );
}

function Heading({ title, children }: { title: string; children?: React.ReactNode }) {
  return (
    <div className="mb-3">
      <h2 className="text-[14px] font-semibold text-txt">{title}</h2>
      {children && <p className="mt-1 text-[12px] text-muted">{children}</p>}
    </div>
  );
}

function DeviceStep({ serial }: { serial: string | null }) {
  return (
    <>
      <Heading title="Device">Tests run on the device picked in the top bar.</Heading>
      <ul className="flex flex-col gap-2">
        <CheckRow ok={Boolean(serial)} title={serial ? `Selected: ${serial}` : "No device selected"} />
      </ul>
      {!serial && <p className="mt-3 text-[12px] text-muted">Pick a device or start an emulator in the top bar. You can also do it later, before the first run.</p>}
    </>
  );
}

function RobotStep() {
  const argent = useLabArgent();
  const data = argent.data;
  return (
    <>
      <Heading title="Argent">
        Beholder shows your tests. Argent is the robot that taps through your app to run them.
      </Heading>
      {argent.error && <ErrorBox message={qError(argent.error) ?? ""} className="mb-3" />}
      {data && (
        <div className="flex flex-col gap-3">
          <ul className="flex flex-col gap-2">
            <CheckRow ok={data.found} title="Argent found" />
            <CheckRow
              ok={data.ok}
              title={data.version ? `Version ${data.version}` : "Version unknown"}
              detail={`Minimum required: ${data.minimum}`}
            />
          </ul>
          {data.command && <Mono>{`$ ${data.command}`}</Mono>}
          {data.output && <Mono>{data.output}</Mono>}
        </div>
      )}
      {!data?.ok && (
        <div className="mt-3 flex flex-col gap-2">
          <Mono>{INSTALL_COMMAND}</Mono>
          <div className="flex gap-2">
            <Button icon={Copy} onClick={() => copy(INSTALL_COMMAND)}>
              Copy
            </Button>
            <Button icon={RefreshCw} onClick={() => argent.refetch()} disabled={argent.isFetching}>
              Check again
            </Button>
          </div>
          <p className="text-[11px] text-muted">
            Installed with nvm? Beholder runs Argent through your login shell, so nvm must load in ~/.zshrc.
          </p>
        </div>
      )}
    </>
  );
}

function FolderStep({ dir }: { dir?: string }) {
  const init = useLabCommand<{ dir: string }>("lab_init");
  async function choose() {
    const picked = await pickFolder();
    if (picked) init.mutate({ dir: picked });
  }
  return (
    <>
      <Heading title="Lab folder">
        Tests, their data, environments and suites live in one folder. Choosing it creates .argent/e2e, matrices and environments, and
        ignores .argent/secrets.env in .gitignore.
      </Heading>
      <ul className="mb-3 flex flex-col gap-2">
        <CheckRow ok={Boolean(dir)} title={dir ? "Lab folder set" : "No lab folder yet"} />
      </ul>
      {dir && <Mono>{dir}</Mono>}
      <div className="mt-3">
        <Button icon={FolderOpen} onClick={choose} disabled={init.isPending}>
          Choose folder
        </Button>
      </div>
      {init.error && <ErrorBox message={qError(init.error) ?? ""} className="mt-3" />}
    </>
  );
}

function ApkPicker({ value, onChange }: { value: ApkChoice | null; onChange: (choice: ApkChoice | null) => void }) {
  const apks = sortApks(useLocalApksQuery(true).data ?? []);
  const envs = [...new Set(apks.map((a) => a.env).filter(Boolean))];
  const [env, setEnv] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const shown = apks.filter((a) => (!env || a.env === env) && a.name.toLowerCase().includes(query.toLowerCase()));
  const row = (selected: boolean, onClick: () => void, children: React.ReactNode) => (
    <button
      type="button"
      aria-pressed={selected}
      onClick={onClick}
      className={clsx(
        "focus-ring flex w-full items-center gap-3 px-3 py-1.5 text-left text-[12px]",
        selected ? "bg-accent/[0.12] text-txt" : "text-muted hover:bg-surface-2 hover:text-txt",
      )}
    >
      {children}
    </button>
  );
  return (
    <div>
      <div className="mb-1.5 flex items-center gap-2">
        <span className="text-[11px] text-muted">App build</span>
        <div className="ml-auto flex gap-1">
          {[null, ...envs].map((e) => (
            <button
              key={e ?? "all"}
              type="button"
              onClick={() => setEnv(e)}
              className={clsx("focus-ring rounded-[6px] px-2 py-0.5 text-[11px]", env === e ? "bg-accent/[0.15] text-txt" : "text-muted hover:text-txt")}
            >
              {e ?? "All"}
            </button>
          ))}
        </div>
      </div>
      {apks.length > 6 && <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Filter builds" className="mb-1.5" />}
      <div className="max-h-52 overflow-y-auto rounded-[8px] bg-surface-2 ring-1 ring-line">
        {row(value === null, () => onChange(null), <span>Keep the installed app</span>)}
        {shown.map((a) =>
          row(
            value?.path === a.path,
            () => onChange(a),
            <>
              <span className="w-16 shrink-0 font-mono text-txt">{a.version || a.app}</span>
              <span className={clsx("w-12 shrink-0 font-semibold", a.env === "PROD" ? "text-warn" : "text-accent")}>{a.env}</span>
              <span className="w-20 shrink-0 font-mono">{a.build ? `build ${a.build}` : ""}</span>
              <span className="truncate">{a.date ?? a.name}</span>
            </>,
          ),
        )}
        {shown.length === 0 && <p className="px-3 py-2 text-[11px] text-muted">No downloaded builds match. Download one in APKs.</p>}
      </div>
    </div>
  );
}

function NewEnvironment({ onCreated }: { onCreated: (file: string) => void }) {
  const client = useQueryClient();
  const [typedName, setName] = useState<string | null>(null);
  const [typedApp, setApp] = useState<string | null>(null);
  const [apk, setApk] = useState<ApkChoice | null>(null);
  const [detected, setDetected] = useState("");
  const [country, setCountry] = useState("");
  const [role, setRole] = useState("");
  const [grant, setGrant] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const name = typedName ?? suggestName(apk, country);
  const app = typedApp ?? detected;
  const valid = NAME.test(name) && PACKAGE.test(app);

  async function pickApk(choice: ApkChoice | null) {
    setApk(choice);
    setDetected("");
    if (choice) setDetected((await invoke<string | null>("apk_package", { path: choice.path }).catch(() => null)) ?? "");
  }

  async function save() {
    setBusy(true);
    setError(null);
    try {
      const file = await invoke<string>("lab_create_environment", { name, app });
      const environment = {
        app,
        apk: apk?.path,
        role: role || undefined,
        vars: country ? { country } : {},
        grant,
        clear_data: true,
        sync_clock: true,
        capture: true,
      };
      await invoke<string>("lab_save_environment", { file, environment });
      await client.invalidateQueries({ queryKey: labQueryKey });
      onCreated(file);
    } catch (e) {
      setError(qError(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex flex-col gap-3">
      <ApkPicker value={apk} onChange={pickApk} />
      <div className="grid grid-cols-2 gap-3">
        <Input label="Country" value={country} onChange={(e) => setCountry(e.target.value)} placeholder="MX" />
        <Input label="Role" value={role} onChange={(e) => setRole(e.target.value)} placeholder="preseller" />
      </div>
      <div className="grid grid-cols-2 gap-3">
        <Input label="App package" mono value={app} onChange={(e) => setApp(e.target.value)} placeholder={apk ? "Reading the build" : "com.example.shop"} />
        <Input label="Name" mono value={name} onChange={(e) => setName(e.target.value)} placeholder="shop-qa-mx" />
      </div>
      <div>
        <p className="mb-1.5 text-[11px] text-muted">Permissions to grant before each run</p>
        <div className="grid grid-cols-2 gap-1.5">
          {PERMISSIONS.map((p) => (
            <Checkbox
              key={p.value}
              label={p.label}
              checked={grant.includes(p.value)}
              onChange={(e) => setGrant(e.target.checked ? [...grant, p.value] : grant.filter((g) => g !== p.value))}
            />
          ))}
        </div>
      </div>
      {error && <ErrorBox message={error} />}
      <div>
        <Button variant="primary" onClick={save} disabled={!valid || busy}>
          Create environment
        </Button>
      </div>
    </div>
  );
}

function EnvironmentStep({
  environments,
  chosen,
  onChoose,
}: {
  environments: LabEnvironment[];
  chosen: string | null;
  onChoose: (file: string | null) => void;
}) {
  const [creating, setCreating] = useState(environments.length === 0);
  return (
    <>
      <Heading title="Environment">An environment says which app, build, role and permissions a run uses.</Heading>
      {environments.length > 0 && (
        <div className="mb-3 grid grid-cols-2 gap-2">
          {environments.map((env) => (
            <Option
              key={env.file}
              selected={chosen === env.file && !creating}
              onClick={() => {
                setCreating(false);
                onChoose(env.file);
              }}
              title={environmentTitle(env.file)}
              detail={env.app}
            />
          ))}
          <Option selected={creating} onClick={() => setCreating(true)} title="New environment" detail="Create another one" />
        </div>
      )}
      {creating && (
        <NewEnvironment
          onCreated={(file) => {
            setCreating(false);
            onChoose(file);
          }}
        />
      )}
    </>
  );
}

function SecretRow({ name, isSet, onSave }: { name: string; isSet: boolean; onSave: (name: string, value: string) => Promise<void> }) {
  const [value, setValue] = useState("");
  const [busy, setBusy] = useState(false);
  return (
    <li className="flex items-end gap-2">
      <div className="w-[170px] shrink-0 pb-1.5">
        <p className="truncate font-mono text-[12px] text-txt" title={name}>
          {name}
        </p>
        <p className={clsx("text-[11px]", isSet ? "text-ok" : "text-warn")}>{isSet ? "Set" : "Missing"}</p>
      </div>
      <Input
        aria-label={`Value for ${name}`}
        type={isSensitive(name) ? "password" : "text"}
        value={value}
        onChange={(e) => setValue(e.target.value)}
        placeholder={isSet ? "Replace stored value" : "Value"}
      />
      <Button
        disabled={!value || busy}
        onClick={async () => {
          setBusy(true);
          try {
            await onSave(name, value);
            setValue("");
          } finally {
            setBusy(false);
          }
        }}
      >
        Save
      </Button>
    </li>
  );
}

function AccountStep({ env, secretsSet }: { env: LabEnvironment | undefined; secretsSet: string[] }) {
  const client = useQueryClient();
  const [error, setError] = useState<string | null>(null);
  if (!env) return <Heading title="Test account">Choose an environment first.</Heading>;
  const prefix = secretPrefix(env.file);
  const names = [...new Set([`${prefix}_USER`, `${prefix}_PASSWORD`, ...(env.secretsNeeded ?? []), ...(env.secrets ?? [])])];

  async function save(name: string, value: string) {
    if (!env) return;
    setError(null);
    try {
      await invoke("lab_set_secret", { name, value });
      const merged = [...new Set([...(env.secrets ?? []), ...names])];
      await invoke<string>("lab_save_environment", { file: env.file, environment: { ...toPayload(env), secrets: merged } });
      await client.invalidateQueries({ queryKey: labQueryKey });
    } catch (e) {
      setError(qError(e));
    }
  }

  return (
    <>
      <Heading title="Test account">
        Saved in .argent/secrets.env inside your lab folder. It never leaves this Mac and is ignored by git. A test types it
        as {"{{secret:NAME}}"}.
      </Heading>
      <ul className="flex flex-col gap-3">
        {names.map((name) => (
          <SecretRow key={name} name={name} isSet={secretsSet.includes(name)} onSave={save} />
        ))}
      </ul>
      {error && <ErrorBox message={error} className="mt-3" />}
    </>
  );
}

function ScenarioStep({
  env,
  dir,
  tests,
  serial,
  updatedAt,
}: {
  env: LabEnvironment | undefined;
  dir: string;
  tests: string[];
  serial: string | null;
  updatedAt: number;
}) {
  const client = useQueryClient();
  const run = useRunLab();
  const ready = useLabReady(env?.file, serial, updatedAt);
  const [error, setError] = useState<string | null>(null);
  if (!env) return <Heading title="Sign-in test">Choose an environment first.</Heading>;
  const prefix = secretPrefix(env.file);
  const prompt = `Record an Argent e2e test named sign-in in ${dir} for ${env.app}: open the app, sign in with {{secret:${prefix}_USER}} and {{secret:${prefix}_PASSWORD}}, and wait for the home screen.`;

  async function pick(test: string) {
    if (!env) return;
    setError(null);
    try {
      await invoke<string>("lab_save_environment", { file: env.file, environment: { ...toPayload(env), sign_in: test } });
      await client.invalidateQueries({ queryKey: labQueryKey });
    } catch (e) {
      setError(qError(e));
    }
  }

  return (
    <>
      <Heading title="Sign-in test">
        Tests are Argent YAML files under .argent/e2e in the lab. Record how to sign in once; the environment runs it before your tests, so they start signed in.
      </Heading>
      <div className="flex flex-col gap-3">
        <div>
          <p className="mb-1.5 text-[11px] text-muted">Record with your AI agent</p>
          <Mono>{prompt}</Mono>
          <div className="mt-2 flex gap-2">
            <Button icon={Copy} onClick={() => copy(prompt)}>
              Copy
            </Button>
            <Button icon={FolderOpen} onClick={() => invoke("lab_open", { path: "" })}>
              Open the lab folder
            </Button>
          </div>
        </div>
        <div>
          <p className="mb-1.5 text-[11px] text-muted">The test that signs in</p>
          {tests.length === 0 ? (
            <p className="text-[12px] text-muted">No tests yet. Record it, then it shows up here.</p>
          ) : (
            <div className="grid grid-cols-2 gap-2">
              {tests.map((t) => (
                <Option key={t} selected={env.sign_in === t} onClick={() => pick(t)} title={testName(t)} />
              ))}
            </div>
          )}
        </div>
        {env.sign_in && (
          <div>
            <Button
              icon={Play}
              disabled={run.isPending || !serial}
              onClick={() => run.mutate({ test: env.sign_in as string, rows: [], serial, options: {}, environment: env.file })}
            >
              Run once
            </Button>
          </div>
        )}
        {ready.data && (
          <ul className="flex flex-col gap-2">
            {ready.data.map((c) => (
              <CheckRow key={c.id} ok={c.ok} title={c.title} detail={c.detail} />
            ))}
          </ul>
        )}
        {(error || run.error) && <ErrorBox message={error ?? qError(run.error) ?? ""} />}
      </div>
    </>
  );
}

export function LabSetup() {
  const open = useLabSetup((s) => s.open);
  const hide = useLabSetup((s) => s.hide);
  const serial = useTraffic((s) => s.targetSerial);
  const labQuery = useLab();
  const argent = useLabArgent();
  const [step, setStep] = useState(0);
  const [picked, setEnvFile] = useState<string | null>(null);
  const active = useRunEnvironment(labQuery.data?.environments ?? []);
  const setActive = useLabSession((s) => s.setEnvironment);
  if (!open) return null;

  const lab = labQuery.data;
  const environments = lab?.environments ?? [];
  const envFile = picked ?? active?.file ?? null;
  const env = environments.find((e) => e.file === envFile);
  const secretsSet = lab?.secretsSet ?? [];
  const accountNames = env
    ? [...new Set([`${secretPrefix(env.file)}_USER`, `${secretPrefix(env.file)}_PASSWORD`, ...(env.secretsNeeded ?? []), ...(env.secrets ?? [])])]
    : [];

  const done = [
    Boolean(serial),
    Boolean(argent.data?.ok),
    Boolean(lab?.dir),
    Boolean(env),
    Boolean(env) && accountNames.every((n) => secretsSet.includes(n)),
    Boolean(env?.sign_in),
  ];
  const last = step === STEPS.length - 1;

  return (
    <Modal open onClose={hide} ariaLabel="Lab setup" width={760} className="max-w-none">
      <div className="flex min-h-[460px]">
        <nav className="flex w-[210px] shrink-0 flex-col gap-1 border-r border-line p-3" aria-label="Setup steps">
          {STEPS.map((s, i) => (
            <button
              key={s.title}
              type="button"
              aria-current={i === step ? "step" : undefined}
              onClick={() => setStep(i)}
              className={clsx(
                "focus-ring flex items-start gap-2.5 rounded-[8px] px-2 py-2 text-left",
                i === step ? "bg-surface-2" : "hover:bg-surface-2/60",
              )}
            >
              <span
                className={clsx(
                  "mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-[11px] font-semibold",
                  done[i] ? "bg-ok text-accent-fg" : i === step ? "bg-accent text-accent-fg" : "bg-surface-2 text-muted",
                )}
              >
                {done[i] ? <Check size={12} strokeWidth={3} /> : i + 1}
              </span>
              <span className="min-w-0">
                <span className="block text-[12px] font-semibold text-txt">{s.title}</span>
                <span className="block text-[11px] text-muted">{s.subtitle}</span>
              </span>
            </button>
          ))}
        </nav>
        <div className="flex min-w-0 flex-1 flex-col">
          <div className="min-h-0 flex-1 overflow-y-auto p-5">
            {step === 0 && <DeviceStep serial={serial} />}
            {step === 1 && <RobotStep />}
            {step === 2 && <FolderStep dir={lab?.dir} />}
            {step === 3 && (
              <EnvironmentStep
                environments={environments}
                chosen={envFile}
                onChoose={(file) => {
                  setEnvFile(file);
                  if (file) setActive(file);
                }}
              />
            )}
            {step === 4 && <AccountStep env={env} secretsSet={secretsSet} />}
            {step === 5 && (
              <ScenarioStep
                env={env}
                dir={lab?.dir ?? ""}
                tests={(lab?.tests ?? []).map((t) => t.path)}
                serial={serial}
                updatedAt={labQuery.dataUpdatedAt}
              />
            )}
          </div>
          <footer className="flex justify-between border-t border-line px-4 py-3">
            <Button onClick={() => setStep(step - 1)} disabled={step === 0}>
              Back
            </Button>
            <Button variant="primary" onClick={last ? hide : () => setStep(step + 1)}>
              {last ? "Finish" : "Next"}
            </Button>
          </footer>
        </div>
      </div>
    </Modal>
  );
}
