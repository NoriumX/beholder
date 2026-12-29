import { useState } from "react";
import clsx from "clsx";
import { Activity, CheckCircle2, CircleAlert, CircleDashed, Database, ListChecks, Network, RotateCcw, Server, Smartphone, Workflow, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Modal } from "../../components/ui/Modal";
import { CanvasBoard, type BoardItem } from "../canvas/CanvasBoard";
import { ExceptionBadge, RunStatus } from "./LabPieces";
import type { probeVerdict } from "./ReleaseReport";
import type { BusinessCheck, LabRun } from "./types";

const layers = {
  UI: [Smartphone, "Interface"],
  HTTP: [Network, "Requests"],
  SQLite: [Database, "Device SQLite"],
  Events: [Activity, "Screen events"],
  SQL: [Server, "Business SQL"],
  Queue: [ListChecks, "External queue"],
  Recovery: [RotateCcw, "Recovery"],
} as const;

const states = {
  failed: [CircleAlert, "Failed", "text-danger"],
  missing: [CircleDashed, "Incomplete", "text-warn"],
  passed: [CheckCircle2, "Passed", "text-ok"],
} as const;

const priority = { failed: 0, missing: 1, passed: 2 };

function Status({ status }: { status: BusinessCheck["status"] }) {
  if (status === "passed") return <CheckCircle2 aria-label="Passed" size={15} className="text-muted" />;
  return <ExceptionBadge danger={status === "failed"}>{states[status][1]}</ExceptionBadge>;
}

type Probe = ReturnType<typeof probeVerdict>;

export function BusinessCanvas({ checks, run, probe }: { checks: BusinessCheck[]; run: LabRun; probe?: Probe }) {
  const sorted = [...checks].sort((a, b) => priority[a.status] - priority[b.status]);
  const first = sorted[0];
  const [focus, setFocus] = useState(first.layer);
  const visible = sorted.filter((c) => c.layer === focus);
  const passed = checks.filter((c) => c.status === "passed").length;
  const stale = run.revisionMatches === false;
  const status = stale ? "missing" : first.status === "passed" && !run.ok ? "failed" : first.status;
  const result = stale ? undefined : probe;
  const [Verdict, , color] = states[result === "Fault detected" ? "passed" : result === "Fault missed" ? "failed" : status];
  const groups = (Object.keys(layers) as BusinessCheck["layer"][]).filter((id) => checks.some((c) => c.layer === id));
  const left = groups.slice(0, Math.ceil(groups.length / 2));
  const right = groups.slice(left.length);
  const items: BoardItem[] = [{
    id: "result", x: 0, y: -63, width: 146, height: 126, content: (
      <div className="flex h-full flex-col items-center justify-center gap-2 rounded-2xl border border-line bg-surface shadow-[var(--shadow-2)]">
        <Verdict size={24} className={color} />
        {result ? <RunStatus status={result} /> : <span className={clsx("text-sm font-semibold", color)}>{stale ? "Revision changed" : states[status][1]}</span>}
        <div className="flex items-baseline gap-1.5 tabular-nums">
          <strong className="text-3xl">{passed}</strong><span className="text-muted">/ {checks.length} checks</span>
        </div>
      </div>
    ),
  }];
  for (const column of [left, right]) {
    column.forEach((id, index) => {
      const [Icon, title] = layers[id];
      const rows = sorted.filter((c) => c.layer === id);
      const main = rows[0];
      items.push({
        id, x: column === left ? -210 : 178, y: (index - (column.length - 1) / 2) * 96 - 40, width: 178, height: 80,
        content: (
          <button type="button" aria-label={`Inspect ${title}`} aria-pressed={focus === id} onClick={() => setFocus(id)}
            className={clsx("focus-ring flex h-full w-full cursor-[inherit] flex-col justify-center gap-1 rounded-lg border bg-surface px-3 text-left",
              focus === id ? "border-accent ring-4 ring-accent/10" : "border-line hover:border-muted")}>
            <span className="flex w-full items-center gap-2 text-[15px] font-medium">
              <Icon size={17} className="text-accent" />{title}
            </span>
            <span className="flex w-full items-center justify-between gap-2 text-[13px]">
              <Status status={main.status} />
              <span className="tabular-nums text-muted">{rows.filter((c) => c.status === "passed").length} / {rows.length}</span>
            </span>
          </button>
        ),
      });
    });
  }
  const [Icon, title] = layers[focus];
  return <div className="flex min-h-0 flex-1">
    <CanvasBoard items={items} selected={focus} links={groups.map((from) => ({ from, to: "result" }))} />
    <aside key={focus} className="flex w-[27%] min-w-[264px] max-w-[336px] flex-col overflow-y-auto border-l border-line bg-surface" aria-label="Check details">
      <div className="border-b border-line p-4">
        <div className="flex items-center gap-2 text-[14px] font-semibold"><Icon size={17} className="text-accent" />{title}</div>
      </div>
      <dl className="divide-y divide-line tabular-nums">
        {visible.map((row) => <div key={row.label} className="space-y-2 px-4 py-3">
          <dt className="flex flex-wrap justify-between gap-1 font-medium">{row.label}<Status status={row.status} /></dt>
          {row.status === "passed" && row.observed != null && row.observed === row.expected ? <dd className="break-words text-muted">{row.observed}</dd> : <dd className="grid grid-cols-2 gap-3">
            <span className="break-words"><span className="mb-1 block text-muted">Expected</span>{row.expected}</span>
            <span className={clsx("break-words font-medium", row.status !== "passed" && states[row.status][2])}><span className="mb-1 block font-normal text-muted">Observed</span>{row.observed ?? "No evidence"}</span>
          </dd>}
        </div>)}
      </dl>
    </aside>
  </div>;
}

export function BusinessChecks({ name, run, probe, compact }: { name: string; run: LabRun; probe?: Probe; compact?: boolean }) {
  const [open, setOpen] = useState(false);
  const checks = run.businessChecks;
  if (!checks?.length || run.attempt?.status === "stopped") return null;
  return <>
    <Button icon={Workflow} className={compact ? "shadow-none tabular-nums" : undefined} size={compact ? "sm" : "md"} aria-label={compact ? "Business checks · " + name : undefined} onClick={() => setOpen(true)}>
      {compact ? checks.filter((c) => c.status === "passed").length + "/" + checks.length + " checks" : "Business checks"}
    </Button>
    <Modal open={open} onClose={() => setOpen(false)} ariaLabel="Business checks" width={1320}
      className="h-[85vh] !max-w-[calc(100vw-3rem)] !overflow-hidden bg-bg text-[12px] text-txt">
      <header className="flex items-center gap-3 border-b border-line bg-surface px-5 py-3">
        <Workflow className="text-accent" size={19} />
        <h2 className="shrink-0 text-[15px] font-semibold">Business checks</h2>
        <span className="truncate border-l border-line pl-3 text-muted">{name}</span>
        <Button className="ml-auto shrink-0" size="icon" icon={X} aria-label="Close checks" onClick={() => setOpen(false)} />
      </header>
      <BusinessCanvas run={run} checks={checks} probe={probe} />
    </Modal>
  </>;
}
