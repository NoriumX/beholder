import { useEffect, useRef, useState } from "react";
import { Check, CircleDot, Download, FileUp, Pencil, Play, Square, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { Modal } from "../../components/ui/Modal";
import { qError } from "../../lib/query";
import { invoke, isTauri } from "../../lib/tauri";
import { boundaries, draft, repair, sentence, tapCounts, type CaseDocument, type CasePlan, type Recording } from "./caseDraft";
import { ReplayResult, type Decision } from "./ReplayTrace";

type Capture = Pick<Recording, "epoch" | "since">;
type Outcome = { offline?: boolean; decision: Decision; diagnostic?: string; trace?: unknown };
const readTaps = (cursor: Capture | null) =>
  invoke<Recording>("lab_case_recording", { epoch: cursor?.epoch ?? null, since: cursor?.since ?? null });

export function CaseEditor() {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  const [stopping, setStopping] = useState(false);
  const [session, setSession] = useState<Capture | null>(null);
  const [recorded, setRecorded] = useState<Recording | null>(null);
  const [serial, setSerial] = useState("");
  const [app, setApp] = useState("");
  const [field, setField] = useState("");
  const [before, setBefore] = useState("");
  const [goal, setGoal] = useState("");
  const [current, setCurrent] = useState<CaseDocument | null>(null);
  const [source, setSource] = useState("");
  const [fix, setFix] = useState("");
  const [target, setTarget] = useState("");
  const started = useRef<number | null>(null);
  const [timing, setTiming] = useState<{ authoring?: number; repair?: number }>({});
  const [undo, setUndo] = useState<CaseDocument | null>(null);
  const [result, setResult] = useState<Outcome | null>(null);
  const [previous, setPrevious] = useState<Decision | null>(null);
  const [confirm, setConfirm] = useState(false);
  const file = useRef<HTMLInputElement>(null);
  const evidence = useRef<HTMLInputElement>(null);
  const changed = current?.file !== source;

  useEffect(() => {
    if (!session || !open) return;
    let active = true;
    const poll = async () => {
      try {
        const next = await readTaps(session);
        if (active) setRecorded(next);
      } catch (reason) {
        if (active) {
          setSession(null);
          setRecorded(null);
          setError(qError(reason) ?? "Recording stopped.");
        }
      }
    };
    const timer = setInterval(() => void poll(), 600);
    return () => { active = false; clearInterval(timer); };
  }, [session, open]);

  if (!isTauri) return null;

  async function perform(work: () => Promise<void>) {
    setBusy(true);
    setConfirm(false);
    setError("");
    try {
      await work();
    } catch (reason) {
      setError(qError(reason) ?? "Could not update the case.");
    } finally {
      setBusy(false);
    }
  }

  function resetOutcome() {
    setResult(null);
    setConfirm(false);
    setSaved(false);
  }

  async function review(value: CasePlan | string, task?: "authoring" | "repair") {
    const document = typeof value === "string" ? value : JSON.stringify(value);
    const parsed = await invoke<CaseDocument>("lab_case_document", { document });
    const start = started.current;
    if (task && start !== null) {
      const duration = Math.round(performance.now() - start);
      setTiming((old) => ({ ...old, [task]: duration }));
    } else setTiming({});
    started.current = null;
    setUndo(task === "repair" ? current : null);
    setSource(parsed.file);
    setCurrent(parsed);
    setFix("");
    resetOutcome();
  }

  async function start() {
    const first = await readTaps(null);
    started.current = performance.now();
    setTiming({});
    setFix("");
    setUndo(null);
    setRecorded(first);
    setSession({ epoch: first.epoch, since: first.since });
    setApp(first.app);
    setSerial(first.serial);
    setPrevious(null);
    setCurrent(null);
    setSource("");
    setField("");
    setBefore("");
    setGoal("");
    resetOutcome();
  }

  function beginFix(id: string) {
    started.current = performance.now();
    setFix(id);
    setTarget(id);
    setConfirm(false);
  }

  async function run() {
    setStopping(false);
    setRunning(true);
    setResult(null);
    try {
      const outcome = await invoke<Outcome>("lab_case_run", { document: source, serial, app });
      setResult(outcome);
      if (outcome.decision.verdict === "pass") setPrevious(outcome.decision);
    } finally {
      setRunning(false);
    }
  }

  function close() {
    if (busy || session) return;
    setOpen(false);
    setConfirm(false);
    setSession(null);
  }

  const plan = current?.plan;
  const counts = plan && tapCounts(plan);
  return (
    <>
      <Button icon={CircleDot} size="sm" className="w-full !justify-start" onClick={() => setOpen(true)}>Case editor</Button>
      <Modal open={open} onClose={close} ariaLabel="Case editor" width={plan || recorded ? 930 : 600} className="!max-w-[calc(100vw-3rem)]">
        <div className="space-y-4 p-5 text-[13px] text-txt">
          <div className="flex items-center gap-2">
            <h2 className="mr-auto text-base font-semibold">Case editor</h2>
            <input type="file" ref={file} hidden accept=".yaml,.yml,.json" onChange={({ currentTarget }) => {
              const picked = currentTarget.files?.[0];
              currentTarget.value = "";
              if (picked) void perform(async () => {
                if (picked.size > 4 * 1024 * 1024) throw new Error("Plan exceeds 4 MiB");
                await review(await picked.text());
                setRecorded(null);
                setPrevious(null);
                setSerial("");
                setApp("");
              });
            }} />
            <Button icon={FileUp} disabled={busy || !!session} onClick={() => file.current?.click()}>Open plan</Button>
            {session ? <Button icon={Square} variant="subtle" disabled={busy} onClick={() => void perform(async () => {
              setRecorded(await readTaps(session));
              setSession(null);
            })}>Finish recording</Button> :
              <Button icon={CircleDot} variant="subtle" disabled={busy} onClick={() => void perform(start)}>Record taps</Button>}
            <Button size="icon" icon={X} aria-label="Close case editor" disabled={busy || !!session} onClick={close} />
          </div>

          {!plan && !recorded && (
            <div className="border-t border-line pt-4 leading-relaxed">
              <h3 className="mb-1 font-medium">Record a path from Screen Map</h3>
              <p className="text-muted">Start mapping one app, then record taps on the emulator. Finish recording before stopping the map. Only taps with stable IDs are imported.</p>
            </div>
          )}

          {!plan && recorded && <div className="space-y-3">
            <div className="flex items-center justify-between gap-3">
              <strong>{session ? "Recording" : "Recorded"} · {recorded.taps.length} {recorded.taps.length === 1 ? "tap" : "taps"}</strong>
              <span className="text-muted">{recorded.app} · {recorded.serial}</span>
            </div>
            {recorded.taps.map((tap, index) => (
              <div className="flex items-center gap-3" key={index}>
                <span className="text-muted">{index + 1}</span>
                {session ? <span>{tap ?? "Unidentified tap"}</span> :
                  <Input list="case-targets" aria-label={`Tap ${index + 1}`} placeholder="Choose an ID" value={tap ?? ""}
                    onChange={(e) => setRecorded({ ...recorded, taps: recorded.taps.map((id, i) => index === i ? e.target.value : id) })} />}
              </div>
            ))}
            {!session && <div className="space-y-3 border-t border-line pt-3">
              <h3 className="font-medium">Check the change</h3>
              <div className="grid grid-cols-3 gap-3">
                <Input label="Text field ID" list="case-targets" value={field} onChange={(e) => setField(e.target.value)} />
                <Input label="Before" value={before} onChange={(e) => setBefore(e.target.value)} />
                <Input label="Expected" value={goal} onChange={(e) => setGoal(e.target.value)} />
              </div>
              <Button variant="primary" disabled={busy} onClick={() => void perform(() => review(draft(recorded, field, before, goal), "authoring"))}>Review checks</Button>
            </div>}
          </div>}

          <datalist id="case-targets">{recorded?.candidates.map((id) => <option value={id} key={id} />)}</datalist>
          {plan && <div className="grid gap-4 md:grid-cols-2">
            <div className="min-w-0 space-y-3">
              <h3 className="break-words font-semibold">{plan.name}</h3>
              {Object.entries(plan.before).map(([key, value]) => <p key={key} className="break-words text-muted">Start · {key} = {String(value)}</p>)}
              <ol className="divide-y divide-line rounded-lg border border-line bg-bg">
                {plan.steps.map((step, index) => {
                  const tap = "tap" in step.action ? step.action.tap : "";
                  const typed = "type" in step.action ? step.action.type : null;
                  return <li key={index} className="space-y-1 p-3">
                    <div className="flex items-center gap-2">
                      <span className="text-xs tabular-nums text-muted">{index + 1}</span>
                      <span className="flex-1 truncate" title={sentence(step)}>{sentence(step)}</span>
                      {tap && <Button icon={Pencil} size="sm" disabled={busy || changed || !!fix} onClick={() => beginFix(tap)}>Fix ID</Button>}
                    </div>
                    {typed && /^-?\d+$/.test(typed.text) && <div className="mt-1 flex flex-wrap items-center gap-2 text-xs text-muted">
                      <span>Try a boundary and review expected values</span>
                      {[-1, 0, 1].map((delta, i) => <Button key={delta} size="sm" disabled={busy || changed}
                        onClick={() => void perform(() => review(boundaries(plan, typed.into, Number(typed.text))[i]))}>
                        {Number(typed.text) + delta}
                      </Button>)}
                    </div>}
                    {step.note && <p className="text-xs text-muted">{step.note}</p>}
                    {step.order && <p className="text-xs text-accent">Check POST {step.order.path} and SQLite · {step.order.id}</p>}
                    {Object.entries(step.expect ?? {}).map(([key, value]) => <p key={key} className="text-xs text-muted">Check {key} = {String(value)}</p>)}
                    {step.reject && <p className="break-words text-xs text-warn">
                      Fail if {Object.entries(step.reject).map(([key, value]) => `${key} = ${String(value)}`).join(" and ")}
                    </p>}
                  </li>;
                })}
              </ol>
              {counts && Object.keys(plan.flows ?? {}).length > 0 && !fix && (
                <select className="w-full rounded-md border border-line bg-bg p-2" aria-label="Fix a tap ID" value=""
                  disabled={busy || changed} onChange={(e) => beginFix(e.target.value)}>
                  <option value="" disabled>Fix a tap ID, including shared flows…</option>
                  {[...counts].map(([id, n]) => <option key={id} value={id}>{id} · {n}</option>)}
                </select>
              )}
              {fix && <p className="text-xs text-muted">Matching tap steps in this plan and shared flows · {counts?.get(fix)}</p>}
              {fix && <div className="flex items-end gap-2">
                <Input label={`Replace all taps on ${fix}`} list="case-targets" value={target} onChange={(e) => setTarget(e.target.value)} />
                <Button disabled={busy || changed || !target.trim() || target.trim() === fix} onClick={() => void perform(() => review(repair(plan, fix, target), "repair"))}>Apply fix</Button>
                <Button size="icon" icon={X} aria-label="Cancel repair" disabled={busy} onClick={() => setFix("")} />
              </div>}
              {!changed && !fix && (timing.authoring != null || timing.repair != null) &&
                <div className="flex flex-wrap items-center gap-3 text-xs tabular-nums text-muted">
                  {timing.authoring != null && <span>Record to review · {timing.authoring} ms</span>}
                  {timing.repair != null && <span>ID repair · {timing.repair} ms</span>}
                  {undo && <Button size="sm" disabled={busy} onClick={() => {
                    setSource(undo.file);
                    setCurrent(undo);
                    setUndo(null);
                    setTiming({ authoring: timing.authoring });
                    resetOutcome();
                    setError("");
                  }}>Undo fix</Button>}
                </div>}
              {Object.entries(plan.expect).map(([key, value]) => <p key={key} className="flex gap-2 break-all"><Check size={15} className="shrink-0 text-accent" />Expect {key} = {String(value)}</p>)}
              {result && <>
                <p className="text-xs text-muted">{result.offline ? "Offline replay" : "Device run"}</p>
                <ReplayResult decision={result.decision} />
                {result.diagnostic && <pre className="whitespace-pre-wrap text-warn">{result.diagnostic}</pre>}
                {previous && result.decision.verdict !== "pass" && <p className="text-xs text-muted">Last pass in this editor · {previous.confirmed} inputs · {previous.elapsedMs} ms</p>}
              </>}
            </div>
            <div className="flex min-h-64 flex-col gap-2">
              <div className="flex items-center justify-between">
                <h3 className="font-medium">YAML file</h3>
                {changed && <Button size="sm" variant="subtle" disabled={busy} onClick={() => void perform(() => review(source))}>Validate edits</Button>}
              </div>
              <textarea aria-label="Case YAML" spellCheck={false} value={source} disabled={busy} onChange={(e) => { setSource(e.target.value); resetOutcome(); setFix(""); }} className="min-h-56 flex-1 resize-y rounded-lg border border-line bg-bg p-3 font-mono text-xs leading-relaxed text-txt" />
              {changed && <p className="text-xs text-warn">The preview shows the last validated file.</p>}
            </div>
          </div>}
          {error && <p className="whitespace-pre-wrap break-words text-danger" role="alert">{error}</p>}
          {plan && <div className="space-y-2 border-t border-line pt-3">
            <div className="flex flex-wrap items-end gap-3">
              <div className="w-40"><Input label="Emulator" placeholder="emulator-5554" disabled={busy} value={serial} onChange={(e) => { setSerial(e.target.value); setConfirm(false); setResult(null); setPrevious(null); }} /></div>
              <div className="min-w-40 flex-1"><Input label="App package" disabled={busy} value={app} onChange={(e) => { setApp(e.target.value); setConfirm(false); setResult(null); setPrevious(null); }} /></div>
              <input type="file" ref={evidence} hidden accept=".json,.yaml,.yml" onChange={({ currentTarget }) => {
                const picked = currentTarget.files?.[0];
                currentTarget.value = "";
                if (picked) void perform(async () => {
                  setResult(null);
                  if (picked.size > 4 * 1024 * 1024) throw new Error("Recording exceeds 4 MiB");
                  const decision = await invoke<Decision>("lab_case_replay", { document: source, recording: await picked.text() });
                  setResult({ decision, offline: true });
                });
              }} />
              <Button disabled={busy || changed || !!fix} onClick={() => evidence.current?.click()}>Check trace</Button>
              <Button icon={Download} disabled={busy || changed || !!fix} onClick={() => void perform(async () => setSaved(await invoke<boolean>("lab_case_export", { document: source })))}>{saved ? "Saved" : "Save YAML"}</Button>
              {running ? <Button icon={Square} variant="danger" disabled={stopping} onClick={() => {
                setStopping(true);
                void invoke("lab_case_stop", { serial }).catch((reason) => {
                  setStopping(false);
                  setError(qError(reason) ?? "Could not stop.");
                });
              }}>{stopping ? "Stopping…" : "Stop run"}</Button> :
              <Button variant="primary" icon={Play} disabled={busy || changed || !serial || !app || !!fix} onClick={() => confirm ? void perform(run) : setConfirm(true)}>
                {confirm ? "Send input" : "Run on device"}
              </Button>}
            </div>
            {confirm && <p className="text-xs text-warn">This sends real input to {app} on {serial}. Use a dedicated fixture. Stop mapping first.</p>}
          </div>}
        </div>
      </Modal>
    </>
  );
}
