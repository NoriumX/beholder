import clsx from "clsx";
import { AlertTriangle, ArrowUpRight, ChevronRight, CircleAlert, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { formatBytes, formatMs } from "../../lib/format";
import { useTraffic } from "../../store/traffic";
import { LatencyRange } from "./charts";
import { endpoints, issues, performance, quantity, screenReadings, type Page, type Reading } from "./insights";
import { percent, type Report } from "./report";

type Group = { title: string; rows: Reading[]; more?: Page; unit?: string };

function networkGroups(net: Report["network"]): Group[] {
  const { latency, answers, compressed, cacheable } = net;
  const total = Math.max(1, net.wire_bytes);
  const answer = (name: string, n: number): Reading => ({
    id: name, name, value: quantity(n), share: n / Math.max(1, net.count),
    note: percent(n, net.count), facts: [["Total requests", quantity(net.count)]],
  });
  const response: Reading[] = latency ? [{
    id: "response", name: "Response times", value: formatMs(latency.p95), note: "95% within",
    why: "95% of timed requests finished within this time. Long-lived connections are excluded.",
    facts: [["Median", formatMs(latency.p50)], ["75% within", formatMs(latency.p75)], ["90% within", formatMs(latency.p90)],
      ["95% within", formatMs(latency.p95)], ["99% within", formatMs(latency.p99)], ["Maximum", formatMs(latency.max)],
      ["First byte", formatMs(net.first_byte_ms)]],
  }] : [];
  response.push({
    id: "traffic", name: "Transferred", value: formatBytes(net.wire_bytes), note: "Down",
    facts: [["Decoded", formatBytes(net.decoded_bytes)], ["Uploaded", formatBytes(net.sent_bytes)],
      ["Peak in flight", quantity(net.peak_in_flight)], ["Pending", quantity(net.pending)],
      ["Compressed", compressed.part + " of " + compressed.of], ["Cacheable", cacheable.part + " of " + cacheable.of]],
  });
  return [
    { title: "Slowest endpoints", unit: "95% within", rows: endpoints(net.slowest) },
    { title: "Traffic", rows: response },
    { title: "Answers", rows: [answer("Success · 2xx", answers.success), answer("Revalidated · 304", answers.revalidated), answer("Redirect · 3xx", answers.redirect),
      answer("Rejected · 4xx", answers.rejected), answer("Server error · 5xx", answers.server),
      answer("No answer", answers.none), answer("Pending", net.pending)].filter(r => r.share) },
    { title: "Time spent", unit: "Total", rows: endpoints(net.most_time, true) },
    { title: "By host", unit: "Downloaded", rows: net.hosts.map(h => ({
      id: "host:" + h.host, name: h.host, value: formatBytes(h.wire_bytes), share: h.wire_bytes / total,
      facts: [["Requests", quantity(h.count)], ["Failed", quantity(h.failed)], ["95% within", formatMs(h.p95_ms)],
        ["Uploaded", formatBytes(h.sent_bytes)], ["Decoded", formatBytes(h.decoded_bytes)]],
    })) },
    { title: "By type", unit: "Downloaded", rows: net.kinds.map(k => ({
      id: "type:" + k.kind, name: k.kind === "json" ? "JSON" : k.kind[0].toUpperCase() + k.kind.slice(1),
      value: formatBytes(k.wire_bytes), share: k.wire_bytes / total, facts: [["Requests", quantity(k.count)]],
    })) },
  ];
}

export function groups(page: Page, report: Report, slow: number): Group[] {
  const { network, app, screens, ranges } = report;
  if (page === "performance") {
    if (!app) return [];
    const { resources, stability } = performance(app);
    return [{ title: "App performance", rows: resources }, { title: "Stability", rows: stability }].filter(g => g.rows.length);
  }
  if (page === "assets") return [];
  if (page === "network") return network.count ? networkGroups(network).filter(g => g.rows.length) : [];
  const findings = issues(report, slow);
  if (page === "issues") return findings.length ? [{ title: "Issues", rows: findings }] : [];
  const overview: Group[] = [];
  if (findings.length) overview.push({ title: "Needs attention", rows: findings.slice(0, 3), more: "issues" });
  const timed = screens.filter(s => s.loaded_ms != null);
  if (!ranges.length && timed.length) overview.push({ title: "Slowest screens", rows: screenReadings(timed.slice(0, 4)), unit: "Load time" });
  if (network.slowest.length) overview.push({ title: "Slowest endpoints", rows: endpoints(network.slowest).slice(0, 4), unit: "95% within", more: "network" });
  if (app && (app.memory || app.cpu || app.frames || app.starts.length)) {
    overview.push({ title: "App performance", rows: performance(app).resources.slice(0, 4), more: "performance" });
  }
  return overview;
}

interface Selection {
  selected?: Reading;
  onSelect: (id: string) => void;
}

function Meter({ share }: { share: number }) {
  return <span aria-hidden="true" className="block h-1.5 overflow-hidden rounded-sm bg-line/60">
    <span className="block h-full rounded-sm bg-accent/75" style={{ width: Math.min(100, share * 100) + "%" }} />
  </span>;
}

export function Readings({ group, selected, onSelect, onPage }: Selection & { group: Group; onPage: (page: Page) => void }) {
  const { title, more, rows, unit } = group;
  const maxLatency = Math.max(1, ...rows.map(row => row.endpoint?.latency.p99 ?? 0));
  return (
    <section aria-label={title} className="min-w-0">
      <div className="mb-1.5 flex flex-wrap items-center gap-2">
        <h2 className="text-[14px] font-semibold">{title}</h2>
        {more && <button className="focus-ring flex items-center gap-0.5 rounded text-[12px] text-muted hover:text-txt"
          aria-label={`View all ${title.toLowerCase()}`} onClick={() => onPage(more)}>View all <ChevronRight size={12} /></button>}
        <span className="ml-auto pr-2.5 text-[12px] text-muted">{unit === "95% within" ? "Median to p99 · Dot at p95" : unit}</span>
      </div>
      <div className="divide-y divide-line/60">
        {rows.map(row => (
          <button key={row.id} type="button" aria-pressed={row.id === selected?.id} onClick={() => onSelect(row.id)}
            className="focus-ring flex min-h-9 w-full items-center gap-2.5 rounded-md px-2.5 py-1 text-left hover:bg-surface-2 aria-pressed:bg-accent/10">
            {row.tone === "danger" && <CircleAlert aria-label="Error" size={14} className="shrink-0 text-danger" />}
            {row.tone === "warn" && <AlertTriangle aria-label="Warning" size={14} className="shrink-0 text-warn" />}
            {row.endpoint && <span className="w-10 shrink-0 font-mono text-[12px] text-muted">{row.note}</span>}
            <span title={row.name} className={clsx("min-w-0 flex-1 truncate", row.endpoint && "font-mono")}>{row.name}</span>
            {row.note && !row.endpoint && <span className={clsx("max-w-[35%] truncate text-[12px] text-muted",row.failure?.retry_id != null && "metric-warning")}>{row.note}</span>}
            {row.share != null ? <span className="w-[23%]"><Meter share={row.share} /></span> :
              row.endpoint && <span className="w-[23%]"><LatencyRange latency={row.endpoint.latency} max={maxLatency} /></span>}
            <span className={clsx("shrink-0 text-right font-medium tabular-nums", (row.endpoint || row.share != null) && "min-w-16", row.tone === "danger" && "text-danger")}>{row.value}</span>
          </button>
        ))}
      </div>
    </section>
  );
}

export function Inspector({ row, report, onClose, onScreen }: {
  row: Reading; report: Report; onClose: () => void; onScreen: (name: string) => void;
}) {
  const request = useTraffic(s => row.ids?.find(id => s.exchanges.has(id)));
  const open = useTraffic(s => s.requestSelect);
  const retry = useTraffic(s => row.failure?.retry_id != null && s.exchanges.has(row.failure.retry_id) ? row.failure.retry_id : null);
  const spread = report.network.spread;
  const max = Math.max(1, ...spread);
  const facts = row.facts?.filter(([,value]) => value !== "—");
  return (
    <aside aria-label="Inspector" className="metric-inspector min-w-0 self-start rounded-[10px] border border-line bg-surface-2/60 p-4 wrap-anywhere">
      <div className="flex items-start justify-between gap-2">
        <h3 className="text-[13px] font-semibold">{row.name}</h3>
        <button aria-label="Close inspector" onClick={onClose} className="focus-ring -mr-1 -mt-1 rounded p-1 text-muted hover:bg-line hover:text-txt"><X size={14} /></button>
      </div>
      <div className="mt-2 flex flex-wrap items-center gap-2">
        {!row.failure && <p className={clsx("mr-auto text-[20px] font-semibold tabular-nums", row.tone === "danger" && "text-danger")}>{row.value}</p>}
        {row.screen && <Button size="sm" icon={ArrowUpRight} onClick={() => onScreen(row.name)}>View requests</Button>}
        {request != null && <Button size="sm" icon={ArrowUpRight} onClick={() => open(request)}>{row.failure ? "View request" : row.endpoint ? "Open slowest request" : "Open request"}</Button>}
        {retry != null && <Button size="sm" icon={ArrowUpRight} onClick={() => open(retry)}>View retry</Button>}
      </div>
      {row.why && <p className={clsx("mt-2 leading-5", row.endpoint ? "font-mono text-[12px]" : "text-muted")}>{row.why}</p>}
      {row.id === "response" && <div className="my-3">
        <div className="flex h-16 items-end gap-0.5" role="img" aria-label="Requests by response time">
          {spread.map((n, i) => <span key={i} className="flex-1 rounded-t-sm bg-accent" style={{ height: n / max * 100 + "%", minHeight: n ? 2 : 0 }} />)}
        </div>
        <div className="mt-1 flex justify-between text-[10px] text-muted"><span>10 ms</span><span>100 ms</span><span>1 s</span><span>10 s</span></div>
      </div>}
      {!!facts?.length && <dl className="mt-3 divide-y divide-line">
        {facts.map(([name, value], index) => (
          <div key={index} className="flex items-baseline justify-between gap-3 py-1.5">
            <dt className={clsx("text-muted", /^\d+:\d+$/.test(name) && "whitespace-nowrap tabular-nums")}>{name}</dt>
            <dd className="min-w-0 text-right tabular-nums wrap-anywhere">{value}</dd>
          </div>
        ))}
      </dl>}
      {row.fix && <div className="mt-3 border-t border-line pt-3">
        <h4 className="font-semibold">Next step</h4><p className="mt-1 leading-5">{row.fix}</p>
      </div>}
      {!!row.ids?.length && request == null && <p className="mt-3 text-[12px] text-muted">The request has left the request list.</p>}
    </aside>
  );
}
