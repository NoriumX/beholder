import { useEffect, useState } from "react";
import clsx from "clsx";
import { Users } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Toggle } from "../../components/ui/Toggle";
import type { ShareStatus } from "../../store/types";
import { Badge } from "../../components/ui/primitives";
import { denyMessage, formatRemaining, peerName, shareTone, type ShareTone } from "./share";
import { useConnect } from "./connectStore";
import { leaveShare, setShareEnabled } from "./shareStore";

export const ROUTES_UNKNOWN_MESSAGE = "Routes unknown until the first contact";

export const ENDED_MESSAGE = "The share ended";

function useNow(intervalMs: number): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), intervalMs);
    return () => window.clearInterval(timer);
  }, [intervalMs]);
  return now;
}

const TONES: Record<ShareTone, { icon: string; border: string }> = {
  accent: { icon: "bg-accent/14 text-accent", border: "border-line" },
  warn: { icon: "bg-warn/14 text-warn", border: "border-warn/30" },
  muted: { icon: "bg-muted/14 text-muted", border: "border-line" },
};

export function servicesSummary(status: ShareStatus): { label: string; dot: string; title: string } {
  const total = status.routes.length;
  const down = status.routes.filter((r) => r.health === "down").length;
  const up = status.routes.filter((r) => r.health === "up").length;
  const label = down > 0 ? `${up} of ${total} up` : `${total} service${total === 1 ? "" : "s"}`;
  const dot = down > 0 ? "bg-warn" : up > 0 ? "bg-ok" : "bg-muted/50";
  const title = status.routes
    .map((r) => `${r.id}: ${r.health === "up" ? "running" : r.health === "down" ? "not running" : "checking"}`)
    .join("\n");
  return { label, dot, title };
}

function ServicesChip({ status }: { status: ShareStatus }) {
  if (status.routes.length === 0) return null;
  const { label, dot, title } = servicesSummary(status);
  const down = status.routes.some((r) => r.health === "down");
  const up = status.routes.some((r) => r.health === "up");
  return (
    <Badge tone={down ? "warn" : up ? "ok" : "muted"} className="shrink-0">
      <span title={title} className="inline-flex items-center">
        <span aria-hidden="true" className={clsx("mr-1 h-1.5 w-1.5 rounded-full", dot)} />
        {label}
      </span>
    </Badge>
  );
}

export function ShareGroup({ status, updatedAt }: { status: ShareStatus; updatedAt: number }) {
  const now = useNow(30_000);
  const paste = useConnect((s) => s.openTeammate);
  const peer = peerName(status);
  const broken = !status.joined;
  const ended = status.state === "ended";
  const denied = status.state === "denied";
  const unreachable = status.state === "notReachable";
  const tone = TONES[broken ? "muted" : shareTone(status)];
  const remaining =
    status.remainingMs === null ? null : formatRemaining(status.remainingMs - Math.max(0, now - updatedAt));
  return (
    <section
      aria-label="Shared environment"
      className={clsx("flex flex-col gap-2 rounded-[10px] border bg-surface-2/60 px-3 py-2", tone.border)}
    >
      <div className="flex min-w-0 items-center gap-3">
        <span className={clsx("flex h-8 w-8 shrink-0 items-center justify-center rounded-full", tone.icon)}>
          <Users size={15} aria-hidden="true" />
        </span>
        <div className="min-w-0 flex-1">
          <h3 className="truncate text-[12px] font-semibold text-txt">{status.name || "Shared environment"}</h3>
          {!broken && !ended && !denied && !unreachable && (
            <p className="truncate text-[11px] text-muted">
              {peer}
              {remaining !== null && <span className="font-mono">{` · ${remaining}`}</span>}
              {status.reach === "internet" && " · over the internet"}
            </p>
          )}
          {denied && (
            <p className="truncate text-[11px] text-muted">
              {denyMessage(status.denyReason ?? "removed", status.host)}
            </p>
          )}
          {unreachable && (
            <p className="truncate text-[11px] text-warn" title={status.reason ?? undefined}>
              {`Can't reach ${peer}. Retrying…`}
              {status.countries.length === 0 && (
                <span className="text-muted">{` ${ROUTES_UNKNOWN_MESSAGE}`}</span>
              )}
            </p>
          )}
          {ended && <p className="truncate text-[11px] text-muted">{ENDED_MESSAGE}</p>}
        </div>
        {!ended && !denied && !broken && <ServicesChip status={status} />}
        {!ended && !denied && !broken && (
          <Toggle checked={status.enabled} onChange={setShareEnabled} label="Use the shared environment" />
        )}
        {(ended || denied) && (
          <Button size="sm" variant="primary" onClick={paste}>
            Paste a new link
          </Button>
        )}
        <Button
          size="sm"
          aria-label={ended || denied || broken ? "Remove the shared environment" : "Leave the shared environment"}
          onClick={leaveShare}
        >
          {ended || denied || broken ? "Remove" : "Leave"}
        </Button>
      </div>
      {status.configError && (
        <div role="alert" className="rounded-[8px] bg-warn/14 px-3 py-2 text-[12px] text-txt">
          {status.configError}
        </div>
      )}
    </section>
  );
}
