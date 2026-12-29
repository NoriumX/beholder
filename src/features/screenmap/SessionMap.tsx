import { useMemo, useState } from "react";
import { ChevronLeft, Gauge } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { formatMs } from "../../lib/format";
import { useTraffic } from "../../store/traffic";
import { useDeviceFilter } from "../capture/useDeviceTabs";
import { screenReadings } from "../metrics/insights";
import { sessionTransitions, useReport, type Report, type ScreenStat } from "../metrics/report";
import { ScreenGraph } from "./ScreenGraph";
import type { ScreenMap } from "./types";

function detailsMap(report: Report): ScreenMap {
  return {
    version: 2, app: report.build?.package ?? report.app?.package ?? "", generatedAt: report.started_at,
    screens: report.screens.map(s => ({
      name: s.screen, visits: s.visits, firstSeen: 0, lastSeen: 0, navigator: null, elements: [],
    })),
    transitions: sessionTransitions(report.visits), sessions: [],
  };
}

function Details({ data }: { data: ScreenStat }) {
  const open = useTraffic(s => s.openScreenMetrics);
  const [row] = screenReadings([data]);
  return <section aria-label="Session metrics" className="min-w-0 space-y-3 text-[13px]">
    {data.loaded_ms != null && <div>
      <p className="text-[12px] text-muted" title={row.why}>Network load time</p>
      <strong className="text-[20px] font-semibold tabular-nums">{formatMs(data.loaded_ms)}</strong>
    </div>}
    <dl className="divide-y divide-line">
      {row.facts?.filter(([,value]) => value !== "—").map(([label,value]) =>
        <div key={label} className="flex justify-between gap-2 py-1.5">
          <dt className="text-muted">{label}</dt>
          <dd className={label === "Failed" && data.failed ? "text-danger" : "tabular-nums"}>{value}</dd>
        </div>)}
    </dl>
    <Button icon={Gauge} onClick={() => open("metrics", data.screen)}>View in Metrics</Button>
  </section>;
}

export function ScreenMetrics({ app, screen }: { app: string; screen: string }) {
  const { device } = useDeviceFilter();
  const { data } = useReport(device);
  if (!app || (data?.build?.package ?? data?.app?.package) !== app) return null;
  const row = data?.screens.find(s => s.screen === screen);
  return row ? <div><h3 className="mb-2 font-semibold">Current session</h3><Details data={row} /></div> : null;
}

export function SessionMap({ report, initial, onBack }: { report: Report; initial: string; onBack: () => void }) {
  const [screen, select] = useState(initial);
  const map = useMemo(() => detailsMap(report), [report]);
  const rows = useMemo(() => new Map(report.screens.map(s => [s.screen,s])), [report]);
  const current = rows.get(screen) ?? report.screens[0];
  return <section aria-label="Session map" className="panel @container flex h-full min-h-0 flex-col">
    <div className="flex flex-wrap items-center gap-3 border-b border-line px-3 py-2">
      <Button size="sm" icon={ChevronLeft} onClick={onBack}>Screen map</Button>
      <h2 className="text-[14px] font-semibold">Current session</h2>
      <span className="text-[12px] text-muted">{map.screens.length} screens</span>
    </div>
    <div className="flex min-h-0 flex-1 flex-col @2xl:flex-row">
      <ScreenGraph map={map} metrics={rows} selected={current?.screen ?? null} matches={new Set(rows.keys())}
        path={[]} sessionStartedAt={null} onSelect={select} />
      {current && <aside className="max-h-[48%] overflow-y-auto border-t border-line p-4 @2xl:max-h-none @2xl:w-72 @2xl:border-t-0 @2xl:border-l">
        <h3 className="mb-4 text-[15px] font-semibold wrap-anywhere">{current.screen}</h3>
        <Details data={current} />
      </aside>}
    </div>
  </section>;
}
