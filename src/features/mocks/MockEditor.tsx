import { useState } from "react";
import clsx from "clsx";
import { Braces, Inbox, PencilLine, RotateCcw, ServerCrash, Trash2, WifiOff, X } from "lucide-react";
import { useTraffic } from "../../store/traffic";
import { useCapturing } from "../../queries/deviceSessions";
import { useMockAction, useMockDevices, useMocks } from "../../queries/mocks";
import { Button, type ButtonIcon } from "../../components/ui/Button";
import { Chip } from "../../components/ui/Chip";
import { Drawer } from "../../components/ui/Drawer";
import { Input } from "../../components/ui/Input";
import { IconButton } from "../../components/ui/primitives";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { Select } from "../../components/ui/Select";
import { toast } from "../../components/ui/toast";
import {
  addressOf, answerOf, emptyJson, extraAnswers, formFrom, formOf, isMocked, mockFor, mockFrom, mockId, pasted, pathChoices, prettyJson, problemOf, realAnswer,
  rivals, splitPath, type Form, type Kind,
} from "./mocks";
import { useMockEditor, type MockTarget } from "./store";
import type { MockEntry } from "./types";

const METHODS = ["GET", "POST", "PUT", "PATCH", "DELETE"];

const KINDS: { kind: Kind; icon: ButtonIcon; label: string; hint: string }[] = [
  { kind: "own", icon: PencilLine, label: "Your answer", hint: "Edit what the server sent" },
  { kind: "empty", icon: Inbox, label: "Empty", hint: "Same answer, with no items" },
  { kind: "error", icon: ServerCrash, label: "Error", hint: "Once, or every time" },
  { kind: "offline", icon: WifiOff, label: "No connection", hint: "Your app gets no reply" },
];

function Problem({ text }: { text: string }) {
  return <p role="alert" className="break-words text-[12px] text-danger">{text}</p>;
}

function MockForm({ target, mocks, onClose }: { target: MockTarget; mocks: MockEntry[]; onClose: () => void }) {
  const [start] = useState(() => {
    const source = target.mock ?? (target.exchange ? mockFor(mocks, target.exchange) : null);
    const own = target.exchange && !isMocked(target.exchange) ? target.exchange : null;
    const real = (own && answerOf(own).json) ?? (source && realAnswer(useTraffic.getState().exchanges.values(), source));
    return {
      source,
      before: target.copy ? null : source,
      real,
      form: source ? formOf(source, real) : formFrom(target.exchange ?? null),
      note: own && !source ? answerOf(own).note : null,
    };
  });
  const [form, setForm] = useState(start.form);
  const [asking, setAsking] = useState<"discard" | "delete" | null>(null);
  const [tried, setTried] = useState(false);
  const save = useMockAction("mocks_save");
  const remove = useMockAction("mocks_remove");
  const devices = useMockDevices();
  const capturing = useCapturing();

  const { source, before, real } = start;
  const byHand = !before && !target.exchange;
  const change = (patch: Partial<Form>) => setForm((f) => ({ ...f, ...patch }));
  const dirty = JSON.stringify(form) !== JSON.stringify(start.form);
  const typed = form.json !== start.form.json || form.host !== start.form.host || form.contains !== start.form.contains || (byHand && form.path !== start.form.path);
  const mock = mockFrom(form, source, before?.id ?? mockId(form.method, splitPath(form.path).path, mocks.map((m) => m.id)));
  const replaces = mocks.some((m) => m.enabled && rivals(m, mock));
  const groups = [...new Set(mocks.flatMap((m) => m.group ?? []))];
  const problem = problemOf(form);
  const showProblem = (field: string) => problem?.field === field && (tried || dirty) && !(field === "path" && form.path === "" && !tried) ? problem.text : null;
  const extra = extraAnswers(form, source).length;
  const choices = target.exchange ? pathChoices(addressOf(target.exchange.request).path) : [];
  const busy = save.isPending || remove.isPending;

  function close() {
    if (asking) setAsking(null);
    else if (typed) setAsking("discard");
    else onClose();
  }

  function submit(enabled: boolean) {
    setTried(true);
    if (problem || busy) return;
    save.mutateAsync({ mocks: [{ ...mock, enabled }] }).then(() => {
      if (enabled) toast(capturing ? "Mock on. Repeat the action in your app to see it." : "Mock on. Start the capture to use it.");
      onClose();
    }, () => {});
  }

  return (
    <Drawer open onClose={close} width={480} ariaLabel={before ? "Edit mock" : "New mock"}>
      <form className="flex min-h-0 flex-1 flex-col text-[12px]" onSubmit={(e) => { e.preventDefault(); submit(true); }}>
        <header className="flex shrink-0 items-start gap-3 border-b border-line px-5 py-4">
          <div className="min-w-0 flex-1">
            <h2 className="text-[15px] font-semibold text-txt">{before ? "Edit mock" : byHand ? "New mock" : "Mock this request"}</h2>
            {!byHand && (
              <p className="mt-1 break-words font-mono text-muted">
                {form.method} {form.host}<span className="text-txt">{form.path}</span>
              </p>
            )}
          </div>
          <IconButton title="Close" onClick={close}><X size={14} /></IconButton>
        </header>

        <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-5 py-4">
          {byHand && (
            <div className="flex flex-col gap-1.5">
              <div className="flex gap-2">
                <div className="w-28 shrink-0">
                  <Select label="Method" value={form.method} onChange={(e) => change({ method: e.target.value })}>
                    {METHODS.map((name) => <option key={name}>{name}</option>)}
                  </Select>
                </div>
                <Input label="Path or full URL" mono data-autofocus value={form.path} onChange={(e) => change(pasted(e.target.value))} placeholder="/v1/orders" />
              </div>
              {showProblem("path") && <Problem text={showProblem("path") ?? ""} />}
            </div>
          )}

          <fieldset>
            <legend className="mb-2 font-medium text-txt">What should your app get?</legend>
            <div className="grid grid-cols-2 gap-2">
              {KINDS.map(({ kind, icon: Icon, label, hint }) => (
                <label
                  key={kind}
                  className={clsx(
                    "flex cursor-pointer items-start gap-2.5 rounded-[10px] p-3 has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-accent",
                    form.kind === kind ? "bg-accent/14 shadow-[inset_0_0_0_1px_var(--accent)]" : "bg-surface-2 hover:brightness-110",
                  )}
                >
                  <input type="radio" name="mock-kind" className="sr-only" data-autofocus={!byHand && form.kind === kind ? "" : undefined} checked={form.kind === kind} onChange={() => change({ kind, ...(kind === "error" && Number(form.status) >= 400 && { status: "200" }) })} />
                  <Icon size={16} className={clsx("mt-0.5 shrink-0", form.kind === kind ? "text-accent" : "text-muted")} />
                  <span>
                    <span className="block font-semibold text-txt">{label}</span>
                    <span className="mt-0.5 block text-muted">{byHand && kind === "own" ? "Write the JSON yourself" : hint}</span>
                  </span>
                </label>
              ))}
            </div>
          </fieldset>

          {form.kind === "error" && (
            <div className="flex flex-col gap-1.5">
              <div className="flex items-end gap-3">
                <div className="w-24"><Input label="Error" mono inputMode="numeric" value={form.errorStatus} onChange={(e) => change({ errorStatus: e.target.value })} /></div>
                <SegmentedControl
                  ariaLabel="How often it fails"
                  value={form.once ? "once" : "always"}
                  onChange={(value) => change({ once: value === "once" })}
                  options={[{ value: "once", label: "Once, then works" }, { value: "always", label: "Every time" }]}
                />
              </div>
              {showProblem("errorStatus") && <Problem text={showProblem("errorStatus") ?? ""} />}
            </div>
          )}

          {form.kind === "empty" && (
            <div>
              <p className="mb-1.5 text-muted">Your app gets this</p>
              <pre className="max-h-64 select-text overflow-auto whitespace-pre-wrap rounded-[8px] bg-surface-2 p-3 font-mono leading-relaxed text-txt">{emptyJson(form.json)}</pre>
            </div>
          )}

          {(form.kind === "own" || (form.kind === "error" && form.once)) && (
            <div className="flex flex-col gap-1.5">
              <div className="flex items-end justify-between gap-3">
                <div className="w-24"><Input label={form.kind === "error" ? "Then" : "Status"} mono inputMode="numeric" value={form.status} onChange={(e) => change({ status: e.target.value })} /></div>
                <div className="flex gap-2">
                  {real !== null && form.json !== real && <Button icon={RotateCcw} onClick={() => change({ json: real })}>Use the real answer</Button>}
                  <Button icon={Braces} disabled={problem?.field === "json" || prettyJson(form.json) === form.json} onClick={() => change({ json: prettyJson(form.json) })}>Format</Button>
                </div>
              </div>
              {showProblem("status") && <Problem text={showProblem("status") ?? ""} />}
              {start.note && <p className="text-muted">{start.note}</p>}
              <textarea
                aria-label="JSON your app gets"
                rows={Math.min(18, Math.max(7, form.json.split("\n").length + 1))}
                spellCheck={false}
                aria-invalid={problem?.field === "json"}
                className="focus-ring w-full resize-y rounded-[8px] border border-line bg-bg p-3 font-mono leading-relaxed text-txt"
                value={form.json}
                onChange={(e) => change({ json: e.target.value })}
              />
              {problem?.field === "json" && <Problem text={problem.text} />}
              {extra > 0 && <p className="text-muted">After this one, {extra === 1 ? "another answer follows" : `${extra} more answers follow`}. They stay as they are.</p>}
            </div>
          )}

          <label className="flex items-center gap-2">Delay before reply (ms)
            <Input type="number" min={0} max={60000} placeholder="0" value={form.delay ?? ""}
              onChange={(e) => change({ delay: e.target.value })} aria-invalid={problem?.field === "delay"} />
          </label>
          {problem?.field === "delay" && <Problem text={problem.text} />}
          {choices.length > 0 && (
            <div>
              <p id="mock-when" className="mb-2 font-medium text-txt">When?</p>
              <div role="group" aria-labelledby="mock-when" className="flex flex-col gap-1">
                {choices.map((choice) => (
                  <button
                    key={choice.path}
                    type="button"
                    aria-pressed={form.path === choice.path}
                    onClick={() => change({ path: choice.path })}
                    className={clsx(
                      "press focus-ring flex min-h-8 items-baseline gap-3 rounded-[8px] px-3 py-1.5 text-left",
                      form.path === choice.path ? "bg-accent/14 text-txt shadow-[inset_0_0_0_1px_var(--accent)]" : "bg-surface-2 text-txt hover:brightness-110",
                    )}
                  >
                    <span className="shrink-0 font-medium">{choice.label}</span>
                    <span className="min-w-0 break-all font-mono text-muted">{choice.path}</span>
                  </button>
                ))}
              </div>
            </div>
          )}

          <div>
            <p id="mock-devices" className="mb-2 font-medium text-txt">Which devices?</p>
            <div role="group" aria-labelledby="mock-devices" className="flex flex-wrap gap-1.5">
              <Chip selected={form.devices.length === 0} onClick={() => change({ devices: [] })}>All devices</Chip>
              {devices.map(({ id, label, on }) => {
                const chosen = form.devices.includes(id);
                return (
                  <Chip key={id} selected={chosen} onClick={() => change({ devices: chosen ? form.devices.filter((d) => d !== id) : [...form.devices, id] })}>
                    {on && <span title="Running" className="h-1.5 w-1.5 rounded-full bg-ok" />}
                    {label}
                  </Chip>
                );
              })}
            </div>
          </div>

          <div>
            <Input label="Group. Turn related mocks on together" list="mock-groups" maxLength={60} value={form.group} onChange={(e) => change({ group: e.target.value })} placeholder="Example: new customer" />
            <datalist id="mock-groups">{groups.map((name) => <option key={name} value={name} />)}</datalist>
          </div>

          <details open={form.contains !== "" || undefined}>
            <summary className="focus-ring w-fit cursor-pointer rounded-[6px] text-muted hover:text-txt">More conditions</summary>
            <div className="mt-3 flex flex-col gap-3">
              {!byHand && <Input label="Path. Use * for a part that changes" mono value={form.path} onChange={(e) => change({ path: e.target.value })} />}
              {!byHand && showProblem("path") && <Problem text={showProblem("path") ?? ""} />}
              <Input label="Server. Empty means any" mono value={form.host} onChange={(e) => change({ host: e.target.value })} placeholder="api.example.com" />
              <Input label="Only if the request contains this text" mono value={form.contains} onChange={(e) => change({ contains: e.target.value })} />
            </div>
          </details>
        </div>

        <footer className="shrink-0 border-t border-line px-5 py-3">
          {asking ? (
            <div role="alertdialog" aria-label={asking === "delete" ? "Delete this mock?" : "Discard your changes?"} className="flex items-center gap-2">
              <span className="flex-1 text-txt">{asking === "delete" ? "Delete this mock?" : "Discard your changes?"}</span>
              <Button autoFocus onClick={() => setAsking(null)}>{asking === "delete" ? "Keep it" : "Keep editing"}</Button>
              <Button
                variant="danger"
                disabled={busy}
                onClick={() => {
                  if (asking === "discard" || !before) onClose();
                  else remove.mutateAsync({ ids: [before.id] }).then(onClose, () => setAsking(null));
                }}
              >
                {asking === "delete" ? "Delete" : "Discard"}
              </Button>
            </div>
          ) : (
            <div className="flex items-center gap-2">
              {before && <Button variant="danger" icon={Trash2} disabled={busy} onClick={() => setAsking("delete")}>Delete</Button>}
              <span className="min-w-0 flex-1 text-muted">
                {replaces ? "Turns off your other mock for this request." : !before && "Everything else keeps using the real server."}
              </span>
              {before && !before.enabled && <Button disabled={busy || problem !== null} onClick={() => submit(false)}>Save</Button>}
              <Button type="submit" variant="primary" disabled={busy || (problem !== null && (tried || dirty))}>
                {before?.enabled ? "Save" : before ? "Save and turn on" : "Turn on"}
              </Button>
            </div>
          )}
        </footer>
      </form>
    </Drawer>
  );
}

export function MockEditor() {
  const target = useMockEditor((s) => s.target);
  const close = useMockEditor((s) => s.close);
  const mocks = useMocks();
  if (!target || mocks.isPending) return null;
  return <MockForm target={target} mocks={mocks.data ?? []} onClose={close} />;
}
