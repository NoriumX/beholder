import { Channel } from "@tauri-apps/api/core";
import { CheckCircle2, CircleAlert, Network, Play, ShieldCheck, Square, X } from "lucide-react";
import { useRef, useState } from "react";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Modal } from "../../components/ui/Modal";
import { qError } from "../../lib/query";
import { invoke } from "../../lib/tauri";
import { caseLabels } from "./restoreState";

const labels = [caseLabels.control, "Empty catalog", caseLabels.server, caseLabels.loss];

interface Fleet {
  serials: string[];
  pin: string;
}

interface Progress {
  serial: string;
  phase: "Running" | "Finished";
  status?: "passed" | "failed" | "stopped";
  error?: string;
  captured?: number;
  receipts?: number;
  drafts?: number;
  elapsedMs?: number;
}

interface Report {
  results: Progress[];
  out: string;
  overlapMs: number;
  shared: { queued: number; received: number };
}

export function CheckoutRow({ label, row, serial, busy, stopping, stop }: {
  label: string; row?: Progress; serial: string; busy: boolean; stopping: boolean; stop: () => void;
}) {
  const active = busy && !row?.status;
  const verified = row?.status === "passed" && row.captured != null && row.receipts != null;
  return <li className="flex flex-wrap items-center gap-3 px-4 py-3">
    <div className="min-w-36 flex-1">
      <div className="font-medium">{label}</div>
      <div className="mt-1 font-mono text-[11px] text-muted">{serial}</div>
    </div>
    {active ? <>
      <span role="status" className="flex items-center gap-2 text-muted">
        <span className="live-pulse size-2 rounded-full bg-accent" />{stopping ? "Stopping…" : row?.phase ?? "Preparing…"}
      </span>
      <Button size="sm" icon={Square} variant="danger" onClick={stop} disabled={stopping} aria-label={"Stop " + label}>Stop</Button>
    </> : verified ? <>
      <span className="text-[12px] tabular-nums text-muted">{row.captured} HTTP · {row.receipts} {row.receipts === 1 ? "receipt" : "receipts"} · {row.drafts} SQLite {row.drafts === 1 ? "row" : "rows"}</span>
      <span className="flex items-center gap-1 text-ok"><CheckCircle2 size={14} />Passed</span>
    </> : row?.status === "stopped" ? <span className="text-warn">Stopped</span>
      : row ? <span className="flex items-center gap-1 text-danger"><CircleAlert size={14} />Unverified</span>
      : <span className="text-muted">Ready to check</span>}
    {row?.error && <p className="w-full select-text whitespace-pre-wrap break-words text-[12px] text-danger">{row.error}</p>}
  </li>;
}

export function ParallelCheckout() {
  const [open, setOpen] = useState(false);
  const [fleet, setFleet] = useState<Fleet>();
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<Record<string, Progress>>({});
  const [stopping, setStopping] = useState<string[]>([]);
  const [report, setReport] = useState<Report>();
  const [error, setError] = useState("");
  const job = useRef("");

  async function inspect() {
    setOpen(true);
    setError("");
    setFleet(undefined);
    setReport(undefined);
    setProgress({});
    try {
      setFleet(await invoke<Fleet>("lab_checkout_fleet"));
    } catch (e) {
      setError(qError(e) ?? "Could not open the private checkout fleet.");
    }
  }

  async function start() {
    if (!fleet || job.current) return;
    const id = job.current = crypto.randomUUID();
    setBusy(true);
    setError("");
    setStopping([]);
    setProgress({});
    setReport(undefined);
    const channel = new Channel<Progress>();
    channel.onmessage = (row) => {
      if (job.current === id) setProgress((rows) => ({ ...rows, [row.serial]: row }));
    };
    try {
      const result = await invoke<Report>("lab_checkout_run", { fleet, job: id, progress: channel });
      setReport(result);
      setProgress(Object.fromEntries(result.results.map((r) => [r.serial, r])));
    } catch (e) {
      setError(qError(e) ?? "Checkout could not finish.");
    } finally {
      job.current = "";
      setBusy(false);
    }
  }

  async function stop(serial: string) {
    setStopping((list) => [...list, serial]);
    try {
      await invoke("lab_checkout_stop", { serial, job: job.current });
    } catch (e) {
      setStopping((list) => list.filter((s) => s !== serial));
      setError(qError(e) ?? "Could not stop the selected checkout.");
    }
  }

  return <>
    <Button icon={Network} size="sm" className="w-full !justify-start" onClick={() => void inspect()}>Parallel checkout</Button>
    <Modal open={open} onClose={() => { if (!busy) setOpen(false); }} ariaLabel="Parallel checkout" width={640} className="!max-w-2xl">
      <div className="space-y-4 p-5 text-[13px]">
        <header className="flex items-center gap-2">
          <Network size={18} className="text-accent" />
          <h2 className="flex-1 text-base font-semibold">Parallel checkout</h2>
          <Button icon={X} size="icon" disabled={busy} aria-label="Close checkout" onClick={() => setOpen(false)} />
        </header>
        <p className="leading-relaxed text-muted">Lab restarts the synthetic app on four private emulators. Each device gets its own capture and draft. The scenarios share one service and stop before order submission.</p>
        {fleet && <ul className="divide-y divide-line rounded-xl bg-surface ring-1 ring-line">
          {fleet.serials.map((serial, i) => <CheckoutRow key={serial} serial={serial} label={labels[i]} row={progress[serial]}
            busy={busy} stopping={stopping.includes(serial)} stop={() => void stop(serial)} />)}
        </ul>}
        {report && <div className="space-y-2 rounded-xl bg-surface-2 p-3 text-[12px]">
          <div className="flex items-center gap-2 font-medium" role="status"><ShieldCheck size={15} />
            {report.results.filter((r) => r.status === "passed").length} of 4 passed · {report.overlapMs} ms overlap · {report.shared.queued} queued
          </div>
          <details><summary className="focus-ring cursor-pointer text-muted">Run folder</summary>
            <p className="mt-2 select-text break-all font-mono text-[11px]">{report.out}</p>
          </details>
        </div>}
        {error && <ErrorBox message={error} />}
        <footer className="flex items-center justify-between gap-3">
          <span className="text-[12px] text-muted">{busy ? "Stopping one device leaves the others running." : "Only the dedicated Lab fleet can run these checks."}</span>
          <Button icon={Play} variant="primary" disabled={!fleet || busy} onClick={() => void start()}>{busy ? "Running…" : "Run on 4 devices"}</Button>
        </footer>
      </div>
    </Modal>
  </>;
}
