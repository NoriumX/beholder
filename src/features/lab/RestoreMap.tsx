import { useState } from "react";
import clsx from "clsx";
import { Bookmark, Check, CircleDashed, Expand, GitFork, History, WifiOff, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Modal } from "../../components/ui/Modal";
import { CanvasBoard, type BoardItem, type BoardLink } from "../canvas/CanvasBoard";
import { caseLabels, paths, type SavedDraft, type RestoreTarget } from "./restoreState";

export function RestoreMap({ draft, target, result, running }: {
  draft: SavedDraft; target?: RestoreTarget; result?: SavedDraft; running: boolean;
}) {
  const [focus, setFocus] = useState("");
  const { nodes, links, save } = paths(draft, result);
  const selected = nodes.find((n) => n.id === focus);
  const edges: BoardLink[] = [...links];
  const items: BoardItem[] = nodes.map((node) => {
    const { id, label, step } = node;
    const origin = id === "draft";
    const original = id.startsWith("original");
    const Icon = origin ? Bookmark : original ? History : GitFork;
    const lane = origin ? "Step " + (save + 1) : original ? "Original" : "Restored";
    return { ...node, content: (
      <button type="button" aria-label={`Inspect ${lane} · ${label}`} onClick={() => setFocus(id)}
        className={clsx("focus-ring group flex h-full w-full cursor-[inherit] flex-col overflow-hidden rounded-2xl border bg-surface text-left shadow-[var(--shadow-2)]",
          origin ? "border-accent ring-4 ring-accent/10" : "border-line hover:border-muted")}>
        <span className="flex w-full items-center justify-between gap-2 px-4 pt-3.5 text-[12px] font-medium">
          <span className={clsx("flex items-center gap-1.5", origin ? "text-accent" : original ? "text-muted" : "text-ok")}>
            <Icon size={14} />{lane}
          </span>
          <Expand size={13} className="text-muted group-hover:text-txt" />
        </span>
        <strong className="mb-3 mt-1.5 px-4 text-[15px]">{label}</strong>
        <span className="mx-3 flex min-h-0 flex-1 items-center justify-center self-stretch overflow-hidden rounded-lg bg-surface-2">
          {step.png ? <img draggable={false} className={clsx("h-full w-full object-cover", origin ? "object-[50%_29%]" : "object-[50%_30%]")}
            alt={step.screen} src={"data:image/png;base64," + step.png} /> : <span className="p-3">{step.screen}</span>}
        </span>
        <span className="flex w-full items-center justify-between px-4 py-3 text-[12px]">
          {origin ? <span className="font-medium">Item {draft.item} · {draft.price}</span> : step.interrupted
            ? <span className="flex items-center gap-1.5 text-warn"><WifiOff size={13} /> Offline</span>
            : <span className="flex items-center gap-1.5 text-ok"><Check size={14} />HTTP {step.status}</span>}
          <span className="text-muted">{step.rows} draft</span>
        </span>
      </button>
    ) };
  });
  if (!result && target) {
    items.push({ id: "planned", x: 502, y: 356, width: 248, height: 156, content: (
      <div className="flex h-full flex-col justify-center gap-2 rounded-2xl border border-dashed border-muted/60 bg-surface/95 p-5">
        <span className="flex items-center gap-2 text-muted"><CircleDashed size={14} />{running ? "Restoring…" : "Planned run"}</span>
        <strong className="text-[15px]">{caseLabels[target.variant]}</strong>
        <p className="text-[12px] leading-relaxed text-muted">{target.variant === "loss" ? "Disconnect at payment, then recover the saved draft." : "Rebuild the draft and continue to payment preview."}</p>
      </div>
    ) });
    edges.push({ from: "draft", to: "planned", evidence: true });
  }
  return <>
    <CanvasBoard key={result?.traceSha256 ?? draft.traceSha256} items={items} links={edges} selected={focus || "draft"} />
    <Modal open={!!selected} ariaLabel="State details" onClose={() => setFocus("")} width={440}>
      {selected && <div className="space-y-3 p-5">
        <div className="flex items-center justify-between"><h2 className="text-sm font-semibold">{selected.label}</h2>
          <Button size="icon" icon={X} aria-label="Close details" onClick={() => setFocus("")} /></div>
        {selected.step.png && <img src={"data:image/png;base64," + selected.step.png} alt={selected.step.screen}
          className="mx-auto max-h-[55vh] rounded-xl" />}
        <p className="font-semibold">{selected.step.screen}</p>
        <p className="text-muted">SQLite · {selected.step.rows} draft · {selected.step.interrupted ? "Connection interrupted" :
          selected.step.status ? "HTTP " + selected.step.status : "No request"}</p>
      </div>}
    </Modal>
  </>;
}
