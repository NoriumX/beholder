import { useQuery } from "@tanstack/react-query";
import { Channel } from "@tauri-apps/api/core";
import clsx from "clsx";
import {
  ArrowLeft, Box, CheckCircle2, Circle, CircleAlert, CircleDashed, CreditCard, Fingerprint,
  RefreshCw, Play, ShieldCheck, Smartphone, Square, SquareCheck, Workflow,
} from "lucide-react";
import { useRef, useState } from "react";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { qError } from "../../lib/query";
import { invoke, isTauri } from "../../lib/tauri";
import { useTraffic } from "../../store/traffic";
import { CanvasBoard, type BoardItem, type BoardLink } from "../canvas/CanvasBoard";
import { useLabCanvas } from "./restoreState";

type From = "lab" | "canvas";
type Fleet = { serials: [string, string]; pin: string };
type Row = { serial: string; step: number; status?: "passed" | "failed" | "stopped"; elapsedMs?: number; error?: string };
type Report = { results: Row[]; verified: boolean; shared: { received: number; queued: number }; overlapMs: number; out: string };

const stages = [
  { name: "Emulator", icon: Smartphone, hint: "Private connection", done: "Connected",
    checks: ["Local provider ready", "Anonymous access denied"] },
  { name: "Sign-in", icon: Fingerprint, hint: "Synthetic identity", done: "Session verified",
    checks: ["Callback state matched", "Code reuse rejected", "Profile returned"] },
  { name: "Catalog", icon: Box, hint: "Read test item", done: "Item 042 matched",
    checks: ["Session accepted", "Catalog returned HTTP 200", "Item and price matched"] },
  { name: "Payment preview", icon: CreditCard, hint: "Read only", done: "Preview verified",
    checks: ["Anonymous preview denied", "Preview returned HTTP 200", "Both receipts matched"] },
];

export function PreviewButton({ from, sidebar }: { from: From; sidebar?: boolean }) {
  return <Button size="sm" icon={CreditCard} className={sidebar ? "w-full !justify-start" : ""} onClick={() => {
    useLabCanvas.setState({ from, tool: "preview" });
    useTraffic.getState().setActiveView("canvas");
  }}>Synthetic checkout</Button>;
}

function state(row: Row | undefined, index: number, busy: boolean) {
  if (index < (row?.step ?? 0) && (index < 3 || row?.status === "passed")) return "Passed";
  if (index === Math.min(row?.step ?? 0, 3)) {
    if (row?.status === "stopped") return "Stopped";
    if (row?.status === "failed") return "Failed";
    if (busy && !row?.status) return "Running";
  }
  return "Pending";
}

export function PreviewMap({ fleet, rows, busy, stopping, stop }: {
  fleet?: Fleet; rows: Record<string, Row>; busy: boolean; stopping: string[]; stop: (serial: string) => void;
}) {
  const [focus, select] = useState(1);
  const active = stages[focus % 4];
  const lane = Math.floor(focus / 4);
  const serial = fleet?.serials[lane];
  const status = state(serial ? rows[serial] : undefined, focus % 4, busy);
  const items: BoardItem[] = [];
  const links: BoardLink[] = [];
  for (const i of [0, 1]) {
    const device = fleet?.serials[i];
    const row = device ? rows[device] : undefined;
    stages.forEach(({ name, icon: Icon, hint, done }, index) => {
      const id = 4 * i + index;
      const first = index === 0;
      const title = first ? `Emulator ${i + 1}` : name;
      const current = state(row, index, busy);
      const passed = current === "Passed";
      const running = current === "Running";
      const failed = current === "Failed" || current === "Stopped";
      const Mark = passed ? CheckCircle2 : failed ? CircleAlert : running ? CircleDashed : Circle;
      if (!first) links.push({ from: String(id - 1), to: String(id) });
      items.push({ id: String(id), x: 235 * index, y: 178 * i, width: 190, height: 124,
        content: <div className={clsx("relative h-full rounded-2xl shadow-[var(--shadow-2)]",
          focus === id && "ring-2 ring-accent ring-offset-2 ring-offset-bg")}>
          <button type="button" onClick={() => select(id)} aria-pressed={focus === id}
            aria-label={`Inspect emulator ${i + 1} ${name} · ${current}`}
            className={clsx("focus-ring flex size-full cursor-[inherit] flex-col items-start rounded-2xl border p-3.5 text-left",
              first ? "border-transparent bg-txt text-bg" : "border-line bg-surface hover:border-muted",
              running && "border-accent!", failed && "border-danger!")}>
            <span className="flex w-full items-center justify-between">
              <Icon size={20} />
              <span className={clsx("flex items-center gap-1 text-[11px] font-medium",
                first ? "text-bg" : passed ? "text-ok" : failed ? "text-danger" : running ? "text-accent" : "text-muted")}>
                <Mark size={13} className={running ? "motion-safe:animate-spin" : ""} />{current}
              </span>
            </span>
            <span className="mt-auto text-[15px] font-semibold tracking-tight">{title}</span>
            <span className={clsx("mt-1 text-[12px]", first ? "opacity-85" : "text-muted")}>
              {first ? device ?? hint : passed ? done : hint}
            </span>
          </button>
          {first && device && busy && !row?.status && <div data-fixed className="absolute top-9 right-2">
            <Button size="icon" icon={Square} aria-label={`Stop ${device}`} disabled={stopping.includes(device)}
              title={`Stop ${device}`} onClick={() => stop(device)} className="bg-surface text-danger" />
          </div>}
        </div>,
      });
    });
  }
  return <>
    <CanvasBoard items={items} links={links} selected={String(focus)} />
    <section aria-label="Stage details" className="flex shrink-0 flex-wrap items-center gap-x-7 gap-y-2 border-t border-line bg-surface px-5 py-4">
      <div className="min-w-40">
        <p className="text-muted">{serial ?? `Emulator ${lane + 1}`}</p>
        <h2 className="mt-1 text-[14px] font-semibold">{active.name} checks</h2>
      </div>
      <ul className="flex flex-wrap gap-x-5 gap-y-2">
        {active.checks.map((check) => <li key={check} className="flex items-center gap-1.5">
          {status === "Passed" ? <SquareCheck size={15} className="text-ok" /> : <Circle size={13} className="text-muted" />}{check}
        </li>)}
      </ul>
    </section>
  </>;
}

export function PreviewCanvas({ from }: { from: From }) {
  const devices = useQuery({
    queryKey: ["preview-fleet"], queryFn: () => invoke<Fleet>("lab_checkout_fleet", { preview: true }),
    retry: false, refetchOnWindowFocus: false, gcTime: 0, enabled: isTauri,
  });
  const [busy, setBusy] = useState(false);
  const [rows, setRows] = useState<Record<string, Row>>({});
  const [stopping, setStopping] = useState<string[]>([]);
  const [report, setReport] = useState<Report>();
  const [error, setError] = useState("");
  const job = useRef("");
  const fleet = devices.data;
  const clear = () => { setRows({}); setReport(undefined); setStopping([]); setError(""); };

  async function run() {
    if (!fleet || job.current) return;
    const id = job.current = crypto.randomUUID();
    clear();
    setBusy(true);
    const progress = new Channel<Row>();
    progress.onmessage = (row) => {
      if (job.current === id) setRows((prev) => ({ ...prev, [row.serial]: row }));
    };
    try {
      const next = await invoke<Report>("lab_checkout_run", { fleet, job: id, progress, preview: true });
      setReport(next);
      setRows(Object.fromEntries(next.results.map((row) => [row.serial, row])));
    } catch (e) {
      setError(qError(e) ?? "Could not verify both sessions. Refresh the devices and retry.");
    } finally {
      job.current = "";
      setBusy(false);
    }
  }

  async function stop(serial: string) {
    const id = job.current;
    if (!id) return;
    setStopping((prev) => [...prev, serial]);
    try {
      await invoke("lab_checkout_stop", { serial, job: id });
    } catch (e) {
      if (job.current !== id) return;
      setStopping((prev) => prev.filter((s) => s !== serial));
      setError(qError(e) ?? "Could not stop the device.");
    }
  }

  const summary = busy ? "Testing both devices…" : report?.verified ? "Both previews verified"
    : report ? "Pair incomplete" : devices.isFetching ? "Checking devices…" : fleet ? "Ready to run" : "Connect a private pair";
  const issue = devices.error ? qError(devices.error) : error;
  return <div className="flex h-full min-h-0 flex-col overflow-hidden rounded-xl border border-line bg-bg text-[12px] text-txt tabular-nums">
    <header className="flex flex-wrap items-center gap-2 border-b border-line bg-surface px-4 py-3">
      <Button icon={ArrowLeft} disabled={busy} onClick={() => {
        useLabCanvas.setState({ from: null });
        useTraffic.getState().setActiveView(from);
      }}>{from === "lab" ? "Lab" : "Live devices"}</Button>
      <h1 className="mr-auto ml-2 flex items-center gap-2 text-[15px] font-semibold"><Workflow size={17} />Synthetic checkout</h1>
      <Button icon={RefreshCw} disabled={busy || devices.isFetching || !isTauri}
        onClick={() => { clear(); void devices.refetch(); }}>Refresh devices</Button>
      <Button icon={Play} variant="primary" disabled={busy || !fleet || devices.isFetching || !!devices.error}
        onClick={() => void run()}>{busy ? "Running…" : report ? "Run again" : "Run both devices"}</Button>
    </header>
    <section className="flex flex-wrap items-center justify-between gap-3 border-b border-line bg-surface px-5 py-4">
      <div>
        <h2 role="status" className="text-[20px] font-semibold tracking-tight">{summary}</h2>
        <p className="mt-1 flex items-center gap-1.5 text-muted"><ShieldCheck size={14} />Android shell clients only. No app sign-in or order submission.</p>
      </div>
      {report && <div className="flex gap-6">
        {[[report.shared.received + " / 4", "Receipts"], [(report.overlapMs / 1000).toFixed(2) + " s", "Overlap"],
          [report.shared.queued, "Pending"]].map(([value, label]) => <div key={label} className="text-right">
          <div className="text-[19px] font-semibold">{value}</div><div className="text-muted">{label}</div>
        </div>)}
      </div>}
    </section>
    {issue && <ErrorBox className="mx-4 mt-3" message={issue} />}
    {Object.values(rows).map((row) => row.error && <ErrorBox key={row.serial} className="mx-4 mt-3" message={row.serial + " · " + row.error} />)}
    <PreviewMap fleet={fleet} rows={rows} busy={busy} stopping={stopping} stop={(s) => void stop(s)} />
    {report && <details className="border-t border-line bg-surface px-5 py-2 text-muted">
      <summary className="focus-ring cursor-pointer">Run folder</summary>
      <p className="mt-1 select-text break-all">{report.out}</p>
    </details>}
  </div>;
}
