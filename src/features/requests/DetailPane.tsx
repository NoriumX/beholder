import { useMemo, useState } from "react";
import clsx from "clsx";
import { Replace, X } from "lucide-react";
import type { Header, HttpExchange } from "../../store/types";
import { formatBytes, formatMs, formatTime } from "../../lib/format";
import { loadSlowMs } from "../../lib/prefs";
import { IconButton } from "../../components/ui/primitives";
import { Button } from "../../components/ui/Button";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { BodyView } from "./BodyView";
import { CopyButton, CopyMenu } from "./CopyActions";
import { FieldSection } from "./Fields";
import { fieldsFromParams, requestQuery } from "./params";
import { StatusPill } from "./RequestRow";
import { timingPhases } from "./timing";
import { GuardInLab } from "../lab/GuardInLab";
import { useMocks } from "../../queries/mocks";
import { isMocked, mockFor } from "../mocks/mocks";
import { useMockEditor } from "../mocks/store";

const TABS = [
  { value: "request", label: "Request" },
  { value: "response", label: "Response" },
  { value: "cookies", label: "Cookies" },
  { value: "timing", label: "Timing" },
] as const;
type Tab = (typeof TABS)[number]["value"];

function Fact({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0 px-3 py-2 @max-[380px]/detail:px-2">
      <p className="text-[11px] text-muted">{label}</p>
      <p className="mt-0.5 font-mono text-[12px] text-txt [overflow-wrap:anywhere]">{value}</p>
    </div>
  );
}

const PHASE_OPACITY = ["opacity-100", "opacity-60", "opacity-35"];

export function DetailPane({ ex, device, onClose }: { ex: HttpExchange; device?: string; onClose: () => void }) {
  const [tab, setTab] = useState<Tab>("request");
  const query = useMemo(() => fieldsFromParams(requestQuery(ex.request.url)), [ex.request.url]);
  const mocks = useMocks();
  const openMock = useMockEditor((s) => s.open);

  const cookies = useMemo(() => {
    const rows: Header[] = [];
    for (const h of [...ex.request.headers, ...(ex.response?.headers ?? [])]) {
      const lower = h.name.toLowerCase();
      if (lower === "cookie" || lower === "set-cookie") {
        for (const part of h.value.split(";")) {
          const idx = part.indexOf("=");
          if (idx > 0) {
            rows.push({ name: part.slice(0, idx).trim(), value: part.slice(idx + 1).trim() });
          }
        }
      }
    }
    return rows;
  }, [ex]);

  const slowMs = loadSlowMs();
  const t = ex.timing;
  const phases = timingPhases(t);
  const totalSlow = t.total_ms != null && t.total_ms > slowMs;

  return (
    <div className="@container/detail flex h-full min-h-0 flex-col select-text">
      <div className="shrink-0 px-[18px] pb-3.5 pt-1">
        <div className="flex min-w-0 flex-wrap items-center gap-2 text-[12px] @max-[380px]/detail:gap-1">
          <StatusPill ex={ex} failLabel="Connection failed" className="py-0.5 font-mono" />
          <span className="shrink-0 font-mono text-muted">{ex.request.method}</span>
          <span className="min-w-0 truncate font-mono text-[11px] text-muted/70">{ex.protocol}</span>
          {device && <span className="min-w-0 truncate text-muted">{device}</span>}
          <span className="flex-1" />
          <IconButton title="Close" onClick={onClose}>
            <X size={14} />
          </IconButton>
        </div>
        <div className="mt-2.5 flex items-start gap-2">
          <p className="max-h-20 min-w-0 flex-1 cursor-text select-text overflow-auto py-1 font-mono text-[13px] leading-[18px] text-txt [overflow-wrap:anywhere]">
            {ex.request.url}
          </p>
          <CopyButton label="Copy URL" text={ex.request.url} />
        </div>
        {isMocked(ex) && (
          <p className="mt-1.5 text-[12px] text-accent">{ex.error ? "A mock cut this connection." : "Answered by a mock, not by the real server."}</p>
        )}
        {ex.request.routed && !isMocked(ex) && (
          <p className="mt-1.5 flex min-w-0 flex-wrap items-center gap-1.5 text-[12px] text-muted">
            <span>Routed to</span>
            <span className="font-semibold text-accent">{ex.request.routed.route_id}</span>
            <span className="break-all font-mono text-txt">{ex.request.routed.target}</span>
          </p>
        )}
        {ex.error && <p className="mt-1.5 max-h-16 overflow-auto font-mono text-[12px] text-danger [overflow-wrap:anywhere]">{ex.error}</p>}
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <Button size="sm" icon={Replace} className="shrink-0 whitespace-nowrap" onClick={() => openMock({ exchange: ex })}>
            {mockFor(mocks.data ?? [], ex) ? "Edit mock" : "Mock"}
          </Button>
          <CopyMenu ex={ex} />
          <GuardInLab method={ex.request.method} path={ex.request.path} />
        </div>
        <div className="mt-3 grid grid-cols-[0.8fr_1.1fr_1.25fr] divide-x divide-line rounded-[10px] bg-surface-2">
          <Fact label="Duration" value={t.total_ms == null ? "none" : formatMs(t.total_ms)} />
          <Fact label="Response size" value={formatBytes(ex.response?.body?.size)} />
          <Fact label="Started at" value={formatTime(ex.request.started_at)} />
        </div>
      </div>

      <div className="shrink-0 px-[18px] pb-2">
        <SegmentedControl
          options={TABS}
          className="w-full [&>button]:flex-1 [&>button]:px-1"
          value={tab}
          onChange={setTab}
          ariaLabel="Detail tabs"
        />
      </div>

      <div key={tab} className="min-h-0 flex-1 space-y-3 overflow-auto px-[18px] pb-4">
        {tab === "request" && (
          <>
            {query.length > 0 && <FieldSection title="Query parameters" rows={query} separator="=" />}
            <BodyView label="Request body" body={ex.request.body} />
            <FieldSection title="Request headers" rows={ex.request.headers} />
          </>
        )}
        {tab === "response" && (
          <>
            <BodyView label="Response body" body={ex.response?.body} />
            <FieldSection title="Response headers" rows={ex.response?.headers ?? []} />
          </>
        )}
        {tab === "cookies" && <FieldSection title="Cookies" rows={cookies} separator="=" />}
        {tab === "timing" && (
          <div className="flex flex-col gap-3">
            <h3 className="text-[12px] font-semibold text-txt">Timing</h3>
            <div className="flex h-2.5 gap-0.5 overflow-hidden rounded-full bg-surface-2">
              {phases.map((p, i) => (
                <span
                  key={p.label}
                  className={clsx("h-full rounded-full bg-accent", PHASE_OPACITY[i])}
                  style={{ flexGrow: p.ms, flexBasis: 0 }}
                />
              ))}
            </div>
            <div className="flex flex-col gap-1.5">
              {phases.map((p, i) => (
                <div key={p.label} className="flex items-center gap-2.5 text-[12px]">
                  <span className={clsx("h-2 w-2 rounded-[2px] bg-accent", PHASE_OPACITY[i])} />
                  <span className="text-txt">{p.label}</span>
                  <span className="ml-auto font-mono text-muted tabular-nums">{formatMs(p.ms)}</span>
                </div>
              ))}
              <div className="mt-1 flex items-center gap-2.5 border-t border-line pt-2 text-[12px]">
                <span className="h-2 w-2" />
                <span className="text-txt">Total</span>
                <span className={clsx("ml-auto font-mono tabular-nums", totalSlow ? "font-semibold text-warn" : "text-muted")}>
                  {formatMs(t.total_ms)}
                </span>
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
