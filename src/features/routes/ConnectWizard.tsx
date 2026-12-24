import { useEffect, useId, useRef, type FormEvent } from "react";
import clsx from "clsx";
import { FileCode2, SearchX, TriangleAlert, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Input } from "../../components/ui/Input";
import { Modal } from "../../components/ui/Modal";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { Badge } from "../../components/ui/primitives";
import { useShareStatus } from "../../queries/share";
import { useConnect, type ConnectStep } from "./connectStore";
import { TeammateTab } from "./TeammateTab";
import { useShare } from "./shareStore";
import { Footer, IconDisc, Spinner } from "./wizardParts";

const STEPS = ["1 Detect", "2 Choose", "3 Connect"];

const DISCOVERY_PATH = "/.well-known/beholder-routes";

type OpenStep = Exclude<ConnectStep, { kind: "closed" }>;
type StepOf<K extends OpenStep["kind"]> = Extract<OpenStep, { kind: K }>;

const INVALID_TITLES: Record<StepOf<"invalid">["problem"], string> = {
  file: "That file can't be used",
  response: "That service sent an invalid response",
  config: "config.toml couldn't be updated",
};

function activeStep(step: OpenStep): number {
  if (step.kind === "found") return step.connecting ? 2 : 1;
  if (step.kind === "invalid") return { response: 0, file: 1, config: 2 }[step.problem];
  return 0;
}

function Steps({ active }: { active: number }) {
  return (
    <ol aria-label="Progress" className="flex items-center gap-2 text-[11px]">
      {STEPS.map((label, index) => (
        <li key={label} className="flex items-center gap-2">
          {index > 0 && (
            <span aria-hidden="true" className="text-muted/60">
              ·
            </span>
          )}
          <span
            aria-current={index === active ? "step" : undefined}
            className={clsx(
              "rounded-full px-2 py-1 leading-none",
              index === active ? "bg-surface-2 font-semibold text-txt" : "text-muted",
            )}
          >
            {label}
          </span>
        </li>
      ))}
    </ol>
  );
}

function Detecting({ step }: { step: StepOf<"detecting"> }) {
  const close = useConnect((s) => s.close);
  return (
    <>
      <div role="status" className="flex flex-col items-center gap-3 px-6 py-8 text-center">
        <Spinner size={24} className="text-accent" />
        <p className="text-sm font-medium text-txt">Looking for local services…</p>
        <p className="max-w-full break-all font-mono text-[11px] text-muted">
          {`${step.address.replace(/\/$/, "")}${DISCOVERY_PATH}`}
        </p>
      </div>
      <Footer>
        <Button data-autofocus onClick={close}>
          Cancel
        </Button>
      </Footer>
    </>
  );
}

function Found({ step }: { step: StepOf<"found"> }) {
  const lab = useConnect((s) => s.labEnvironment);
  const select = useConnect((s) => s.select);
  const connect = useConnect((s) => s.connect);
  const back = useConnect((s) => s.back);
  const group = useId();
  const { discovery, selected, connecting } = step;
  const chosen = discovery.files.find((file) => file.id === selected);
  const idle = chosen !== undefined && chosen.routes > 0 && chosen.up === 0;
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        connect();
      }}
    >
      <div className="flex flex-col gap-3 px-4 py-4">
        <div className="flex min-w-0 items-center gap-2">
          <Badge tone="ok">Found</Badge>
          <span className="truncate text-[13px] font-semibold text-txt">{discovery.name}</span>
          <span className="ml-auto truncate font-mono text-[11px] text-muted">{discovery.address}</span>
        </div>
        <p id={`${group}-help`} className="text-[12px] text-muted">
          {lab ? discovery.files.length
            ? "Connecting this environment keeps your other route files."
            : "This environment was not advertised. Go back and check the discovery address."
            : "Choose one environment. Environments can share the same paths, so connect one at a time."}
        </p>
        <div
          role="radiogroup"
          aria-label="Environments"
          aria-describedby={`${group}-help`}
          className="flex max-h-[38vh] flex-col gap-1.5 overflow-y-auto p-0.5"
        >
          {discovery.files.map((file) => {
            const checked = file.id === selected;
            return (
              <label
                key={file.id}
                className={clsx(
                  "flex shrink-0 items-start gap-3 rounded-[10px] border px-3 py-2",
                  checked ? "border-accent bg-accent/10" : "border-line bg-surface",
                  file.error === null && !checked && "cursor-pointer hover:bg-surface-2",
                  file.error === null && checked && "cursor-pointer",
                )}
              >
                <input
                  type="radio"
                  name={group}
                  value={file.id}
                  checked={checked}
                  disabled={file.error !== null || connecting}
                  onChange={() => select(file.id)}
                  data-autofocus={checked ? true : undefined}
                  className="mt-0.5 accent-accent disabled:opacity-40"
                />
                <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                  <span
                    className={clsx(
                      "text-[12px] font-semibold",
                      file.error === null ? "text-txt" : "text-muted",
                    )}
                  >
                    {file.label}
                  </span>
                  <span className="truncate font-mono text-[11px] text-muted" title={file.path}>
                    {file.path}
                  </span>
                  {file.error !== null && (
                    <span className="break-words text-[11px] text-danger">{file.error}</span>
                  )}
                </span>
                {file.error === null && (
                  <span
                    className={clsx(
                      "shrink-0 font-mono text-[11px] tabular-nums",
                      file.up > 0 ? "text-ok" : "text-muted",
                    )}
                  >
                    {`${file.up} of ${file.routes} running`}
                  </span>
                )}
              </label>
            );
          })}
        </div>
        {idle && (
          <div role="status" className="flex items-start gap-2 rounded-[10px] bg-warn/14 px-3 py-2 text-[12px]">
            <TriangleAlert size={14} aria-hidden="true" className="mt-0.5 shrink-0 text-warn" />
            <div className="min-w-0 text-txt">
              <p className="font-semibold">{`No ${chosen.label} services are running.`}</p>
              {chosen.hint && isCommandHint(chosen.hint) && (
                <p className="text-muted">
                  Start them with{" "}
                  <code className="break-all font-mono text-txt">{chosen.hint}</code>, or connect now and
                  start them later.
                </p>
              )}
              {chosen.hint && !isCommandHint(chosen.hint) && <p className="text-muted">{chosen.hint}</p>}
            </div>
          </div>
        )}
      </div>
      <Footer>
        <Button data-autofocus={selected === null ? true : undefined} onClick={back}>
          Back
        </Button>
        <Button
          type="submit"
          variant="primary"
          icon={connecting ? Spinner : undefined}
          disabled={!chosen}
          aria-busy={connecting}
        >
          Connect
        </Button>
      </Footer>
    </form>
  );
}

const COMMAND_PREFIXES = ["make ", "npm ", "docker ", "./"];

function isCommandHint(hint: string) {
  return COMMAND_PREFIXES.some((prefix) => hint.startsWith(prefix));
}

function Address({ step }: { step: StepOf<"address"> }) {
  const lab = useConnect((s) => s.labEnvironment);
  const address = useConnect((s) => s.address);
  const setAddress = useConnect((s) => s.setAddress);
  const detect = useConnect((s) => s.detect);
  const chooseFile = useConnect((s) => s.chooseFile);
  const errorId = useId();
  function submit(e: FormEvent) {
    e.preventDefault();
    detect();
  }
  return (
    <div className="flex flex-col gap-4 px-4 py-5">
      <div className="flex flex-col items-center gap-2 text-center">
        <IconDisc icon={SearchX} />
        <p className="text-sm font-medium text-txt">
          {step.found ? "Look at another address" : "No local services found"}
        </p>
        <p className="max-w-full break-all font-mono text-[11px] text-muted">{step.address}</p>
      </div>
      <form onSubmit={submit} noValidate className="flex flex-col gap-2">
        <div className="flex items-end gap-2">
          <Input
            label="Address"
            mono
            data-autofocus
            value={address}
            spellCheck={false}
            autoComplete="off"
            aria-invalid={step.invalid}
            aria-describedby={step.invalid ? errorId : undefined}
            onChange={(e) => setAddress(e.target.value)}
          />
          <Button type="submit" variant="primary" className="h-[30px] shrink-0">
            Try again
          </Button>
        </div>
        {step.invalid && (
          <p id={errorId} role="alert" className="text-[11px] text-danger">
            Use a local address, like http://localhost:8090
          </p>
        )}
      </form>
      {!lab && <div className="flex items-center justify-between gap-3 border-t border-line pt-3">
        <span className="text-[12px] text-muted">Already have a route file?</span>
        <Button size="sm" icon={FileCode2} onClick={chooseFile}>
          Choose file…
        </Button>
      </div>}
    </div>
  );
}

function Invalid({ step }: { step: StepOf<"invalid"> }) {
  const back = useConnect((s) => s.back);
  const retry = useConnect((s) => s.retry);
  return (
    <>
      <div role="alert" className="flex flex-col gap-3 px-4 py-5">
        <div className="flex flex-col items-center gap-2 text-center">
          <IconDisc icon={TriangleAlert} tone="danger" />
          <p className="text-sm font-medium text-txt">{INVALID_TITLES[step.problem]}</p>
        </div>
        <ErrorBox message={step.message} />
        <p className="break-all text-center font-mono text-[11px] text-muted">{step.target}</p>
      </div>
      <Footer>
        <Button onClick={back}>Back</Button>
        <Button variant="primary" data-autofocus onClick={retry}>
          {step.retry.action === "choose" ? "Choose another file" : "Try again"}
        </Button>
      </Footer>
    </>
  );
}

type Tab = "mac" | "teammate";

const TABS = [
  { value: "mac", label: "On this Mac" },
  { value: "teammate", label: "From a teammate" },
] as const;

function StepBody({ step }: { step: OpenStep }) {
  if (step.kind === "teammate") return <TeammateTab />;
  if (step.kind === "detecting") return <Detecting step={step} />;
  if (step.kind === "found") return <Found step={step} />;
  if (step.kind === "address") return <Address step={step} />;
  return <Invalid step={step} />;
}

export function ConnectWizard() {
  const step = useConnect((s) => s.step);
  const lab = useConnect((s) => s.labEnvironment);
  const close = useConnect((s) => s.close);
  const open = useConnect((s) => s.open);
  const openTeammate = useConnect((s) => s.openTeammate);
  const shareClosed = useShare((s) => s.step.kind === "closed");
  const ready = useShare((s) => s.step.kind === "open" && s.step.phase.kind === "ready");
  const { data } = useShareStatus(false);
  const connected = !!data && data.joined && data.state !== "ended";
  const attempt = data?.join?.state ?? "none";
  const bodyRef = useRef<HTMLDivElement>(null);
  const teammate = step.kind === "teammate";
  const focusKey = `${step.kind}:${ready}:${connected}:${attempt}`;
  useEffect(() => {
    bodyRef.current?.querySelector<HTMLElement>("[data-autofocus]")?.focus();
  }, [focusKey]);
  useEffect(() => {
    if (teammate && shareClosed) close();
  }, [teammate, shareClosed, close]);
  if (step.kind === "closed" || (teammate && shareClosed)) return null;
  const tab: Tab = teammate ? "teammate" : "mac";
  return (
    <Modal open onClose={close} width={480} ariaLabel="Connect services" className="max-w-full!">
      <div ref={bodyRef} className="flex flex-col">
        <header className="flex flex-col gap-2 border-b border-line px-4 py-3">
          <div className="flex items-center gap-2">
            <h2 className="flex-1 text-[13px] font-semibold text-txt">Connect services</h2>
            <Button size="icon" icon={X} aria-label="Close" onClick={close} />
          </div>
          {lab ? <p className="break-all text-[12px] text-muted">{`Lab requires ${lab}`}</p> : <SegmentedControl
            ariaLabel="Source"
            className="self-start"
            value={tab}
            options={TABS}
            onChange={(value) => {
              if (value === tab) return;
              if (value === "teammate") openTeammate();
              else open();
            }}
          />}
          {step.kind !== "teammate" && <Steps active={activeStep(step)} />}
        </header>
        <StepBody step={step} />
      </div>
    </Modal>
  );
}
