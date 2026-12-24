import { Loader2, RotateCcw, Check, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { formatRowCount } from "./dbdisplay";
import type { PendingWrite } from "./writes";

export type WritePanel = "none" | "history" | "apply";

export function PendingBar({
  writePanel, setWritePanel, pendingWrites, selectedDb, pkg, device, connected = true, applying, pulling, onRevert, onApplyToDevice, error, localOnly,
}: {
  writePanel: WritePanel;
  setWritePanel: (panel: WritePanel) => void;
  pendingWrites: PendingWrite[];
  selectedDb: string | null;
  pkg: string | null;
  device: string;
  connected?: boolean;
  applying: boolean;
  pulling: boolean;
  onRevert: () => void;
  onApplyToDevice: () => void;
  error: string | null;
  localOnly?: boolean;
}) {
  const count = pendingWrites.reduce((sum, w) => sum + w.changes, 0);
  const busy = applying || pulling;
  const confirming = writePanel === "apply";
  return (
    <div className="relative z-20 flex shrink-0 flex-col gap-2 border-t border-line bg-surface px-3 py-2 text-[12px]">
      {writePanel !== "none" && (
        <section className="popover absolute bottom-full right-2 mb-2 flex max-h-[50vh] w-[min(540px,96%)] flex-col gap-2 overflow-auto rounded-lg p-3">
          <header className="flex items-center justify-between gap-2">
            <strong className="font-semibold">{confirming ? "Apply changes" : "Pending changes"}</strong>
            <Button size="icon" icon={X} aria-label="Close review" disabled={busy} onClick={() => setWritePanel("none")} />
          </header>
          <div className="break-all rounded-md bg-surface-2 px-2 py-1.5 font-mono text-[11px]">{device} · {pkg} · {selectedDb}</div>
          <ul className="flex max-h-36 shrink-0 flex-col gap-1 overflow-y-auto">
            {pendingWrites.map((w, i) => (
              <li key={i} className="flex items-baseline gap-2 text-[11px]">
                <span className="shrink-0 tabular-nums text-muted">{formatRowCount(w.changes)} {w.changes === 1 ? "row" : "rows"}</span>
                <code className="min-w-0 break-all">{w.sql}</code>
              </li>
            ))}
          </ul>
          {confirming && <p className="text-muted">The app stays open. If a change conflicts with device data, the entire batch rolls back.</p>}
          {error && <div role="alert" className="whitespace-pre-wrap break-words rounded-md bg-danger/10 p-2 text-danger">
            {error}
            <p className="mt-1 text-txt">Your edits are still local. Review them or revert to load fresh device data.</p>
          </div>}
          {confirming && (
            <div className="flex items-center justify-end gap-2">
              <Button size="sm" disabled={busy} onClick={() => setWritePanel("none")}>Cancel</Button>
              <Button variant="primary" size="sm" icon={applying ? Loader2 : Check} onClick={onApplyToDevice} disabled={busy || !connected || !!error}>
                {applying ? "Applying…" : `Apply to ${device}`}
              </Button>
            </div>
          )}
        </section>
      )}
      <div role="status" className="flex flex-wrap items-center gap-2">
        <span className="mr-auto min-w-0 truncate font-medium">
          {localOnly ? "Local schema edits · Revert to resume device edits" : `${formatRowCount(count)} row ${count === 1 ? "change" : "changes"}`} · <span className="font-mono text-muted">{device}</span>
          {error && <span className="text-danger"> · Review needed</span>}
        </span>
        <Button size="sm" disabled={busy} onClick={() => setWritePanel(writePanel === "history" ? "none" : "history")}>Review</Button>
        <Button size="sm" disabled={busy || !connected} icon={RotateCcw} onClick={onRevert} title="Discard local changes and refresh from the device">Revert</Button>
        {!localOnly && <Button variant="primary" size="sm" icon={Check} disabled={busy || !connected} aria-expanded={confirming}
          onClick={() => setWritePanel(confirming ? "none" : "apply")}>Apply changes</Button>}
      </div>
    </div>
  );
}
