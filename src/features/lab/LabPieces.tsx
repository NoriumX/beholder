import type { ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import clsx from "clsx";
import { invoke } from "../../lib/tauri";
import { requestFailed } from "./summary";
import type { CellState } from "./combos";

export const STATE_LABEL: Record<CellState, string> = {
  passed: "Passed", failed: "Failed", blocked: "Blocked", stale: "Not run", untested: "Not run", running: "Running", waiting: "Waiting",
};

export function ExceptionBadge({ children, danger = false }: { children: ReactNode; danger?: boolean }) {
  return (
    <mark className={clsx("inline-flex shrink-0 items-center gap-1 rounded-[5px] px-1.5 text-[12px] font-medium leading-5",
      danger ? "bg-danger/10 text-danger" : "bg-warn/10 text-warn")}>
      {children}
    </mark>
  );
}

export function RunStatus({ status }: { status: string }) {
  if (status === "passed" || status === "Fault detected")
    return <span className="text-[12px] text-muted">{status === "passed" ? "Passed" : status}</span>;
  if (status === "running") return <span className="text-accent">Running</span>;
  const label = status === "stale" ? "Needs rerun" : status[0].toUpperCase() + status.slice(1);
  return <ExceptionBadge danger={["failed", "Fault missed", "Wrong layer"].includes(status)}>{label}</ExceptionBadge>;
}

export function StatePill({ state }: { state: CellState }) {
  return (
    <span className={clsx("inline-flex shrink-0 rounded-[5px] px-1.5 leading-[18px]",
      state === "failed" ? "bg-danger/15 font-semibold text-danger" : state === "blocked" ? "bg-warn/15 font-semibold text-warn"
        : state === "running" ? "bg-accent/14 font-medium text-accent" : "text-muted")}>
      {STATE_LABEL[state]}
    </span>
  );
}

export function Shot({ path, taken, label, width, bad, children }: { path?: string; taken?: number; label: string; width: number; bad?: boolean; children?: ReactNode }) {
  const shot = useQuery({
    queryKey: ["lab-artifact", path, taken],
    queryFn: () => invoke<string>("lab_artifact", { path }),
    enabled: Boolean(path),
    staleTime: Infinity,
    retry: 0,
  });
  return (
    <span style={{ width, borderRadius: Math.round(width * 0.09) }}
      className={clsx("flex aspect-[9/19.5] shrink-0 items-center justify-center overflow-hidden bg-surface-2 ring-1", bad ? "ring-danger" : "ring-line")}>
      {shot.data ? <img src={shot.data} alt={label} draggable={false} className="h-full w-full object-contain" />
        : <span className="break-words px-2 text-center text-muted">{children ?? (shot.isError ? "No picture" : "")}</span>}
    </span>
  );
}

export function RequestLine({ line, mock }: { line: string; mock?: boolean }) {
  const [, request, status] = /^(.*?)\s(\d{3})$/.exec(line) ?? [null, line, null];
  const failed = requestFailed(line);
  return (
    <span className="flex min-w-0 items-center gap-2 font-mono text-[11px]" title={line}>
      {status && <span className={clsx("shrink-0", failed ? "rounded-[5px] bg-danger/15 px-1.5 font-semibold leading-[18px] text-danger" : "text-muted")}>{status}</span>}
      {mock && <span className="shrink-0 rounded-[5px] bg-accent/14 px-1.5 text-[10px] font-semibold leading-4 text-accent">mock</span>}
      <span className={clsx("truncate", failed && !status ? "text-danger" : "text-txt")}>{request}</span>
    </span>
  );
}
