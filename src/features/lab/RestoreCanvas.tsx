import { useRef, useState } from "react";
import { ArrowLeft, CheckCircle2, Database, FolderOpen, GitFork, History, Layers, RotateCcw, ShieldCheck, Square } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Modal } from "../../components/ui/Modal";
import { Select } from "../../components/ui/Select";
import { qError } from "../../lib/query";
import { invoke, pickFolder } from "../../lib/tauri";
import { useTraffic } from "../../store/traffic";
import { RestoreMap } from "./RestoreMap";
import { caseLabels, checkResult, useLabCanvas, type DraftFolder, type RestoreResult, type SavedDraft } from "./restoreState";

export function RestoreButton({ from }: { from: "lab" | "canvas" }) {
  return <Button size="sm" icon={RotateCcw} className={from === "lab" ? "w-full !justify-start" : ""} onClick={() => {
    useLabCanvas.setState({ from, tool: "restore" });
    useTraffic.getState().setActiveView("canvas");
  }}>Restore state</Button>;
}

function Evidence({ draft, report }: { draft: SavedDraft; report?: RestoreResult }) {
  return <section className="space-y-3 border-b border-line p-4 [@media(max-height:760px)]:space-y-1.5 [@media(max-height:760px)]:py-2">
    <h2 className="flex items-center gap-2 text-[13px] font-semibold">
      <ShieldCheck size={16} className="text-ok" />{report ? "Restoration verified" : "Saved evidence"}
    </h2>
    <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-2.5 tabular-nums [@media(max-height:760px)]:gap-y-1 [&>dd]:text-right [&>dt]:text-muted">
      <dt>Screen</dt><dd>Saved draft</dd>
      <dt>SQLite</dt><dd>1 row · Item {draft.item}</dd>
      <dt>Catalog</dt><dd>HTTP {draft.catalog.join(" → ")}</dd>
      <dt>Build</dt><dd className="font-mono" title={draft.build}>{draft.build.slice(0, 12)}</dd>
      <dt>Source trace</dt><dd className="font-mono" title={draft.traceSha256}>{draft.traceSha256.slice(0, 12)}</dd>
    </dl>
    <p className="leading-relaxed text-muted [@media(max-height:760px)]:hidden">{report ? "The screen, draft and service history matched before payment." :
      "Offline replay passed. Lab checks the device and service again before continuing."}</p>
  </section>;
}

export function RestoreCanvas({ from }: { from: "lab" | "canvas" }) {
  const [folder, setFolder] = useState<DraftFolder & { dir: string }>();
  const [index, setIndex] = useState(0);
  const [variant, setVariant] = useState("");
  const [report, setReport] = useState<RestoreResult>();
  const [confirm, setConfirm] = useState(false);
  const [reading, setReading] = useState(false);
  const [job, setJob] = useState("");
  const [stopping, setStopping] = useState(false);
  const [error, setError] = useState("");
  const active = useRef(false);
  const draft = folder?.drafts[index];
  const target = draft?.choices.find((c) => c.variant === (variant || draft.source));
  const fork = target && target.variant !== draft?.source;
  const busy = reading || !!job;

  function reset() {
    setError("");
    setReport(undefined);
    setConfirm(false);
  }

  async function open() {
    if (active.current) return;
    active.current = true;
    setReading(true);
    try {
      const dir = await pickFolder();
      if (!dir) return;
      reset();
      setFolder(undefined);
      setIndex(0);
      setVariant("");
      const data = await invoke<DraftFolder>("lab_saved_states", { dir });
      setFolder({ ...data, dir });
    } catch (e) {
      setError(qError(e) ?? "Could not read this run folder.");
    } finally {
      active.current = false;
      setReading(false);
    }
  }

  async function start() {
    if (!confirm || !draft || !folder || !target || active.current) return;
    active.current = true;
    reset();
    const id = crypto.randomUUID();
    setJob(id);
    const { serial, variant, pin } = target;
    try {
      const result = await invoke<RestoreResult>("lab_restore_state", {
        dir: folder.dir, selection: { serial, variant, pin, source: draft.source, job: id },
      });
      setReport(checkResult(draft, target, result));
    } catch (e) {
      setError(qError(e) ?? "Could not restore the saved draft.");
    } finally {
      active.current = false;
      setJob("");
      setStopping(false);
    }
  }

  async function stop() {
    if (!job || !target || stopping) return;
    setStopping(true);
    try {
      await invoke("lab_restore_stop", { serial: target.serial, job });
    } catch (e) {
      setError(qError(e) ?? "Could not stop this run.");
      setStopping(false);
    }
  }

  return <div className="flex h-full min-h-0 flex-col overflow-hidden rounded-xl border border-line bg-bg text-[12px] text-txt">
    <header className="flex shrink-0 flex-wrap items-center gap-3 border-b border-line bg-surface px-4 py-3">
      <Button icon={ArrowLeft} size="sm" disabled={busy} onClick={() => {
        useLabCanvas.setState({ from: null });
        useTraffic.getState().setActiveView(from);
      }}>{from === "lab" ? "Lab" : "Live devices"}</Button>
      <h1 className="flex items-center gap-2 text-sm font-semibold"><RotateCcw size={16} />Restore state</h1>
      <span className="h-4 w-px bg-line" />
      <span className="text-muted">Draft checkout</span>
      <div className="ml-auto flex items-center gap-3">
        {folder && <span title={folder.dir} className="max-w-40 truncate text-muted">{folder.dir.split("/").pop()}</span>}
        <Button icon={FolderOpen} disabled={busy} onClick={() => void open()}>{reading ? "Checking…" : "Open run folder"}</Button>
      </div>
    </header>
    {!draft || !folder ? <div className="m-auto max-w-md space-y-3 p-6 text-center">
      <Layers className="mx-auto text-accent" size={28} />
      <h2 className="text-base font-semibold">{reading ? "Replaying saved traces…" : "Start from a saved draft"}</h2>
      <p className="text-[13px] leading-relaxed text-muted">Choose a synthetic checkout run folder. Review the saved screen, SQLite draft and service history before sending any input.</p>
      {folder?.issues.map((issue) => <p role="alert" key={issue} className="text-warn">{issue}</p>)}
      {error && <ErrorBox message={error} />}
      <Button variant="primary" icon={FolderOpen} disabled={reading} onClick={() => void open()}>Choose folder</Button>
    </div> : <div className="flex min-h-0 flex-1">
      <RestoreMap key={draft.traceSha256} draft={draft} target={target} result={report?.result} running={!!job} />
      <aside aria-label="State inspector" className="flex w-[29%] min-w-[268px] max-w-[338px] flex-col overflow-y-auto border-l border-line bg-surface">
        <div className="space-y-3 border-b border-line p-4 [@media(max-height:760px)]:space-y-1.5 [@media(max-height:760px)]:py-2">
          <h2 className="flex items-center gap-2 text-[13px] font-semibold"><History size={15} />Source run</h2>
          <Select aria-label="Source run" value={index} disabled={busy} onChange={(e) => {
            reset(); setIndex(Number(e.target.value)); setVariant("");
          }}>
            {folder.drafts.map((d, i) => <option key={d.source} value={i}>{caseLabels[d.source]}</option>)}
          </Select>
          {folder.issues.map((issue) => <p key={issue} className="break-words text-warn">{issue}</p>)}
        </div>
        <Evidence draft={draft} report={report} />
        {target ? <section className="space-y-3 px-4 pt-4 [@media(max-height:760px)]:space-y-1.5 [@media(max-height:760px)]:pt-2">
          <h2 className="flex items-center gap-2 text-[13px] font-semibold"><GitFork size={15} />Continue with</h2>
          <Select aria-label="Continue with" disabled={busy} value={target.variant} onChange={(e) => { reset(); setVariant(e.target.value); }}>
            {draft.choices.map((c) => <option key={c.variant} value={c.variant}>{caseLabels[c.variant]}{c.variant === draft.source ? " (same case)" : ""}</option>)}
          </Select>
          <div className="flex justify-between gap-2"><span className="text-muted">Device</span><span className="font-mono" title={target.avd}>{target.serial}</span></div>
          {report ? <div role="status" className="space-y-2 rounded-xl bg-ok/10 p-3 [@media(max-height:760px)]:space-y-1 [@media(max-height:760px)]:p-2">
            <strong className="flex items-center gap-2 text-[13px] text-ok"><CheckCircle2 size={15} />Payment preview reached</strong>
            <p>{report.result.steps.length} inputs · {(report.elapsedMs / 1000).toFixed(1)} s · 1 draft</p>
            <details><summary className="focus-ring cursor-pointer text-muted">New run folder</summary>
              <p className="mt-2 select-text break-all font-mono text-[11px]">{report.out}</p>
            </details>
          </div> : <p className="leading-relaxed text-muted" role="status">{job ? stopping ? "Stopping before the next action…" :
            "Rebuilding the draft and checking the device and service…" : "Uses a new session. Stops at payment preview without submitting an order."}</p>}
          {error && <ErrorBox message={error} />}
          <div className="sticky bottom-0 -mx-1 bg-surface px-1 pb-3">
            {job ? <Button variant="danger" className="w-full" icon={Square} disabled={stopping} onClick={() => void stop()}>Stop restore</Button>
              : <Button variant="primary" className="w-full" icon={fork ? GitFork : RotateCcw} onClick={() => setConfirm(true)}>
                {report ? "Run again" : fork ? "Restore as new branch" : "Restore and continue"}
              </Button>}
          </div>
        </section> : <p className="p-4 leading-relaxed text-muted">Review only. Start Lab with a matching private fleet to restore on a device. See the Lab guide for session setup.</p>}
        <div className="mt-auto flex items-center gap-2 border-t border-line p-4 text-muted"><Database size={14} />Original run preserved</div>
      </aside>
    </div>}
    <Modal open={confirm} ariaLabel="Confirm restoration" onClose={() => setConfirm(false)} width={438}>
      {target && draft && <div className="space-y-4 p-5 text-[13px]">
        <h2 className="text-base font-semibold">Restore on {target.serial}?</h2>
        <p className="leading-relaxed">Restart the synthetic checkout, rebuild item {draft.item} and run {caseLabels[target.variant].toLowerCase()} through payment preview. This sends real taps and writes a separate draft.</p>
        <p className="break-words text-muted">{target.avd} · Transport {target.transport}</p>
        <div className="flex justify-end gap-2"><Button onClick={() => setConfirm(false)}>Cancel</Button>
          <Button variant="primary" icon={RotateCcw} onClick={() => void start()}>Confirm restore</Button>
        </div>
      </div>}
    </Modal>
  </div>;
}
