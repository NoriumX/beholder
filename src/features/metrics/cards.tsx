import { useState } from "react";
import clsx from "clsx";
import { ChevronRight } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { formatBytes, formatMs } from "../../lib/format";
import { loadSlowMs } from "../../lib/prefs";
import { useTraffic } from "../../store/traffic";
import { Bars, Card, Heatmap, Hint, Keys, LatencyRange, TimeChart } from "./charts";
import { clock, endpointName, percent, type AppReport, type Choice, type EndpointStat, type Finding, type Kind, type Report } from "./report";

const LISTED = 6;
const LEAK_BYTES_PER_MINUTE = 3 * 1024 * 1024;

const number = (value: number) => value.toLocaleString("en");
const share = (value: number | null) => (value == null ? null : `${value}%`);

export function ResponseTime({ report: { network, series } }: { report: Report }) {
  const { latency } = network;
  return (
    <Card
      title="Response time"
      value={formatMs(latency?.p95)}
      note={latency ? `p95, half answer in ${formatMs(latency.p50)}` : "no finished requests here"}
      read={(i) => (series.p95[i] == null ? null : formatMs(series.p95[i]))}
    >
      <TimeChart label="Response time, p95 and p50" lines={[{ kind: "area", values: series.p95 }, { kind: "line", values: series.p50, className: "stroke-txt" }]} />
      <Keys items={[["bg-accent", "p95"], ["bg-txt", "p50"]]} />
    </Card>
  );
}

export function EveryRequest({ report: { network } }: { report: Report }) {
  return (
    <Card title="Every request" span={8} value={number(network.count)} note="by when it started and how long it took">
      <Heatmap />
      <Keys items={[["bg-accent/35", "1 request"], ["bg-accent", "several"], ["bg-txt", "most"]]} />
    </Card>
  );
}

export function Spread({ report: { network } }: { report: Report }) {
  const { latency, spread } = network;
  const max = Math.max(1, ...spread);
  return (
    <Card title="How response times spread" value={formatMs(latency?.p99)} note={latency ? "1 in 100 is slower than this" : undefined}>
      <div className="flex h-[104px] items-end gap-0.5" role="img" aria-label="Number of requests by response time">
        {spread.map((n, i) => (
          <span key={i} className="flex-1 rounded-t-[3px] bg-accent" style={{ height: `${(n / max) * 100}%`, minHeight: n ? 2 : 0 }} />
        ))}
      </div>
      <div className="mt-1.5 flex justify-between border-t border-line pt-1 font-mono text-[10px] text-muted">
        <span>10 ms</span><span>100 ms</span><span>1 s</span><span>10 s</span>
      </div>
      {latency && (
        <dl className="mt-3 grid grid-cols-5 gap-2 text-[11px] text-muted">
          {(["p50", "p75", "p90", "p95", "max"] as const).map((name) => (
            <div key={name} className="min-w-0">
              <dt>{name}</dt>
              <dd className="truncate font-mono text-[12px] text-txt">{formatMs(latency[name])}</dd>
            </div>
          ))}
        </dl>
      )}
    </Card>
  );
}

export function MemoryCard({ app, report }: { app: AppReport; report: Report }) {
  const { memory } = app;
  if (!memory) return null;
  const growth = memory.growth_per_minute ?? 0;
  const grows = growth > LEAK_BYTES_PER_MINUTE && report.ranges.length === 0;
  const { memory: values } = report.series;
  return (
    <Card
      title="Memory"
      value={formatBytes(memory.peak)}
      note={grows ? `peak, grows ${formatBytes(growth)} a minute` : `peak, now ${formatBytes(memory.last)}`}
      tone={grows ? "warn" : undefined}
      read={(i) => (values[i] == null ? null : formatBytes(values[i]))}
    >
      <TimeChart label="Memory over time" lines={[{ kind: "area", values }]} />
      <Hint>
        {memory.exact
          ? `What ${app.package} holds. Lowest ${formatBytes(memory.lowest)}.`
          : "Includes pages shared with other apps. Use a debug build for the exact number."}
      </Hint>
    </Card>
  );
}

export function Frames({ app, report: { series } }: { app: AppReport; report: Report }) {
  const { frames } = app;
  const drawn = frames != null && frames.total > 0;
  return (
    <Card
      title="Late frames"
      value={drawn ? percent(frames.late, frames.total) : "None drawn"}
      note={drawn ? `${number(frames.late)} of ${number(frames.total)} frames` : "the app did not redraw here"}
      read={(i) => share(series.late_frames[i])}
    >
      <TimeChart label="Late frames over time" lines={[{ kind: "bars", values: series.late_frames }]} />
      <Hint>{drawn ? `Half draw in ${formatMs(frames.p50_ms)}, 95% within ${formatMs(frames.p95_ms)}, slowest ${formatMs(frames.slowest_ms)}.` : "Android counts a frame as late when it misses its deadline."}</Hint>
    </Card>
  );
}

export function Cpu({ app, report: { series } }: { app: AppReport; report: Report }) {
  const { cpu } = app;
  if (!cpu) return null;
  const top = Math.max(0.1, ...cpu.threads.map((t) => t.percent));
  return (
    <Card title="CPU" value={`${Math.round(cpu.average)}%`} note={`of one core on average, peak ${Math.round(cpu.peak)}%`} read={(i) => share(series.cpu[i])}>
      <TimeChart label="CPU over time" minHeight={56} lines={[{ kind: "area", values: series.cpu }]} />
      <div className="mt-3">
        <Bars rows={cpu.threads.slice(0, LISTED).map((t) => ({ name: t.name, share: t.percent / top, value: `${t.percent}%` }))} />
      </div>
    </Card>
  );
}

export function AppStart({ app }: { app: AppReport }) {
  const latest = [...app.starts].reverse();
  const main = latest.find((s) => s.cold) ?? latest[0];
  const top = Math.max(1, ...latest.map((s) => s.ms));
  return (
    <Card title="App start" value={main ? formatMs(main.ms) : "Not seen"} note={main ? `${main.cold ? "cold" : "warm"}, until the first screen draws` : "close and open the app to time it"}>
      {main && <Bars rows={latest.slice(0, LISTED).map((s) => ({ name: `${s.cold ? "Cold" : "Warm"} at ${clock(s.at)}`, share: s.ms / top, value: formatMs(s.ms) }))} />}
      <Hint>A cold start creates the process. A warm one reuses it.</Hint>
    </Card>
  );
}

const EVENT_NAMES = { start: "Start", crash: "Crash", not_responding: "Not responding", js_error: "JS error" };

export function Stability({ app }: { app: AppReport }) {
  const items: [string, string, boolean?][] = [
    ["Crashes", String(app.crashes), app.crashes > 0],
    ["Not responding", String(app.not_responding), app.not_responding > 0],
    ["JS errors", String(app.js_errors), app.js_errors > 0],
    ["Threads", app.threads == null ? "—" : String(app.threads)],
    ["Open files", app.open_files == null ? "—" : String(app.open_files)],
    ["Device CPU", app.device?.busy == null ? "—" : `${Math.round(app.device.busy)}%`],
  ];
  return (
    <Card title="Stability">
      <dl className="grid grid-cols-3 gap-x-4 gap-y-3 pt-1">
        {items.map(([name, value, bad]) => (
          <div key={name} className="min-w-0">
            <dt className="truncate text-[11px] text-muted">{name}</dt>
            <dd className={clsx("text-[17px] font-semibold tabular-nums", bad ? "text-danger" : "text-txt")}>{value}</dd>
          </div>
        ))}
      </dl>
      {app.events.length > 0 && (
        <ul className="mt-3 flex flex-col gap-1.5 border-t border-line pt-3 text-[11px]">
          {app.events.slice(0, 4).map((e) => (
            <li key={`${e.kind}${e.at}`} title={`${EVENT_NAMES[e.kind]}: ${e.text}`} className="flex gap-2">
              <span className="w-9 shrink-0 font-mono tabular-nums text-muted">{clock(e.at)}</span>
              <span className="min-w-0 truncate text-txt">{e.text}</span>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

export function NoApp({ note }: { note: string | null }) {
  return (
    <Card title="Memory, CPU, frames and stability">
      <p className="text-[12px] text-txt">{note ?? "Capture a device to read its app."}</p>
    </Card>
  );
}

const COLUMNS = ["Screen", "Loaded in", "Visits", "Time on screen", "Requests per visit", "Down per visit", "Failed", "p95", "Late frames", "CPU", "Memory per visit"];
const CELL = "whitespace-nowrap pl-5 text-right font-mono tabular-nums text-muted";

export function Screens({ report, pick, onPick }: { report: Report; pick: Choice | null; onPick: (pick: Choice | null) => void }) {
  const { screens } = report;
  if (screens.length === 0) {
    return (
      <Card title="Screens" span={12}>
        <p className="max-w-[70ch] text-[12px] text-txt">
          No screen names yet. Beholder reads them from the screen views your app sends to its analytics. Tell it which request carries them in the [screenmap] section of the config file.
        </p>
      </Card>
    );
  }
  const slowest = Math.max(1, ...screens.map((s) => s.loaded_ms ?? 0));
  return (
    <Card title="Screens, slowest to load first" span={12}>
      <div className="overflow-x-auto">
        <table className="w-full text-left text-[12px]">
          <thead className="text-[11px] text-muted">
            <tr>
              {COLUMNS.map((name, i) => <th key={name} className={clsx("whitespace-nowrap pb-2 font-normal", i > 1 && "pl-5 text-right")}>{name}</th>)}
            </tr>
          </thead>
          <tbody>
            {screens.map((s) => {
              const active = pick?.screen === s.screen;
              return (
                <tr key={s.screen} className={clsx("h-9 border-t border-line hover:bg-surface-2", active && "bg-surface-2")}>
                  <td className="whitespace-nowrap pr-5">
                    <button
                      type="button"
                      aria-pressed={active && pick?.from == null}
                      title={`Measure every visit to ${s.screen}`}
                      onClick={() => onPick(active && pick?.from == null ? null : { screen: s.screen, from: null })}
                      className="focus-ring rounded-[4px] text-[13px] font-medium text-txt hover:underline"
                    >
                      {s.screen}
                    </button>
                  </td>
                  <td className="w-[24%] min-w-40">
                    <span className="flex items-center gap-2.5">
                      <span aria-hidden="true" className="h-2 flex-1">
                        <span className="block h-full rounded-[2px] bg-accent" style={{ width: `${((s.loaded_ms ?? 0) / slowest) * 100}%` }} />
                      </span>
                      <span className="w-14 text-right font-mono tabular-nums text-txt">{formatMs(s.loaded_ms)}</span>
                    </span>
                  </td>
                  {[String(s.visits), clock(s.time_ms), String(Math.round(s.requests_per_visit)), formatBytes(s.wire_bytes_per_visit)].map((v, i) => <td key={i} className={CELL}>{v}</td>)}
                  <td className={clsx(CELL, s.failed > 0 && "text-danger!")}>{s.failed}</td>
                  {[formatMs(s.p95_ms), share(s.late_frames) ?? "—", share(s.cpu) ?? "—", signed(s.memory_change)].map((v, i) => <td key={i} className={CELL}>{v}</td>)}
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      <Hint>Loaded in counts from the screen opening until its requests go quiet, without analytics or polling.</Hint>
    </Card>
  );
}

function signed(bytes: number | null): string {
  if (bytes == null) return "—";
  return `${bytes < 0 ? "−" : "+"}${formatBytes(Math.abs(bytes))}`;
}

export function Downloaded({ report: { network, series } }: { report: Report }) {
  return (
    <Card title="Downloaded" value={formatBytes(network.wire_bytes)} note={`${formatBytes(network.decoded_bytes)} decoded, ${formatBytes(network.sent_bytes)} uploaded`} read={(i) => formatBytes(series.wire_bytes[i])}>
      <TimeChart label="Downloaded over time" lines={[{ kind: "bars", values: series.wire_bytes }]} />
    </Card>
  );
}

export function InFlight({ report: { network, series } }: { report: Report }) {
  return (
    <Card title="Requests at the same time" value={String(network.peak_in_flight)} note="peak" read={(i) => String(series.in_flight[i])}>
      <TimeChart label="Requests in flight" lines={[{ kind: "bars", values: series.in_flight }]} />
    </Card>
  );
}

export function Answers({ report: { network } }: { report: Report }) {
  const { answers, compressed, cacheable } = network;
  const done = Math.max(1, network.count - network.pending);
  const row = (name: string, count: number, danger = false) => ({ name, share: count / done, value: number(count), danger });
  return (
    <Card title="Answers" value={percent(done - network.failed, done)} note={network.pending > 0 ? `succeeded, ${network.pending} still open` : "succeeded"}>
      <Bars rows={[
        row("Success, 2xx", answers.success),
        ...(answers.redirect > 0 ? [row("Redirect, 3xx", answers.redirect)] : []),
        row("Rejected, 4xx", answers.rejected, true),
        row("Server, 5xx", answers.server, true),
        ...(answers.none > 0 ? [row("No answer", answers.none, true)] : []),
        { name: "Compressed", share: compressed.part / Math.max(1, compressed.of), value: percent(compressed.part, compressed.of), hint: `${compressed.part} of ${compressed.of} text answers over 1 KB` },
        { name: "Cacheable", share: cacheable.part / Math.max(1, cacheable.of), value: percent(cacheable.part, cacheable.of), hint: `${cacheable.part} of ${cacheable.of} GET answers allow keeping a copy` },
      ]} />
    </Card>
  );
}

export function Slowest({ report: { network } }: { report: Report }) {
  const slow = loadSlowMs();
  const list = network.slowest.slice(0, LISTED);
  return (
    <Card title="Slowest endpoints" span={6}>
      <div aria-hidden="true" className="mb-1 flex justify-end pr-[76px] font-mono text-[10px] text-muted">
        <span className="flex w-[45%] justify-between"><span>10 ms</span><span>100 ms</span><span>1 s</span><span>10 s</span></span>
      </div>
      <ul className="-mx-1.5 flex flex-col">
        {list.map((e) => <SlowRow key={`${e.method} ${e.host}${e.path}`} endpoint={e} name={endpointName(e, list)} slow={slow} />)}
      </ul>
      <Hint>The mark is the median, the dot is p95 and the line ends at p99.</Hint>
    </Card>
  );
}

function SlowRow({ endpoint: e, name, slow }: { endpoint: EndpointStat; name: string; slow: number }) {
  const held = useTraffic((s) => s.exchanges.has(e.slowest_id));
  const open = useTraffic((s) => s.requestSelect);
  return (
    <li>
      <button
        type="button"
        disabled={!held}
        onClick={() => open(e.slowest_id)}
        title={`${e.method} ${e.host}${e.path}, ${e.count} requests\n${held ? "Open the slowest one" : "The slowest one has left the request list"}`}
        className="focus-ring flex h-7 w-full items-center gap-3 rounded-[var(--radius-sm)] px-1.5 text-left font-mono text-[12px] enabled:hover:bg-surface-2"
      >
        <span className="min-w-0 flex-1 truncate text-txt">{name}</span>
        <span className="w-[45%] shrink-0"><LatencyRange latency={e.latency} /></span>
        <span className={clsx("w-14 shrink-0 text-right tabular-nums", e.latency.p95 > slow ? "text-warn" : "text-muted")}>{formatMs(e.latency.p95)}</span>
      </button>
    </li>
  );
}

export function Fixes({ report: { findings } }: { report: Report }) {
  const [all, setAll] = useState(false);
  const exact = findings.reduce((n, f) => n + f.avoidable_bytes, 0);
  return (
    <Card title="Worth fixing" span={6} value={findings.length === 0 ? "Nothing found" : formatBytes(exact)} note={findings.length === 0 ? "no repeated, failing or uncompressed calls" : "could be skipped in the whole session"}>
      <ul className="-mx-1.5 flex flex-col text-[12px]">
        {(all ? findings : findings.slice(0, LISTED)).map((f) => <Fix key={`${f.kind} ${f.method} ${f.host}${f.path} ${f.title}`} finding={f} />)}
      </ul>
      {findings.length > LISTED && (
        <Button variant="ghost" size="sm" className="mt-2" onClick={() => setAll(!all)}>
          {all ? `Show the top ${LISTED}` : `Show all ${findings.length}`}
        </Button>
      )}
    </Card>
  );
}

function Fix({ finding: f }: { finding: Finding }) {
  const id = useTraffic((s) => f.request_ids.find((one) => s.exchanges.has(one)));
  const open = useTraffic((s) => s.requestSelect);
  return (
    <li>
      <details className="group">
        <summary className="focus-ring flex h-7 cursor-pointer list-none items-center gap-1.5 rounded-[var(--radius-sm)] px-1.5 hover:bg-surface-2 [&::-webkit-details-marker]:hidden">
          <ChevronRight size={13} aria-hidden="true" className="shrink-0 text-muted transition-transform group-open:rotate-90" />
          <span className="min-w-0 flex-1 truncate text-txt" title={f.title}>{f.title}</span>
          <span className="shrink-0 font-mono tabular-nums text-muted">
            {f.avoidable_bytes > 0 ? `${f.estimated ? "~" : ""}${formatBytes(f.avoidable_bytes)}` : f.avoidable_requests > 0 ? `${f.avoidable_requests} calls` : ""}
          </span>
        </summary>
        <div className="flex flex-col items-start gap-1.5 pb-2.5 pl-[25px] pr-1.5 text-muted">
          <p className="break-all font-mono text-[11px]">{f.method} {f.host}{f.path}</p>
          <p>{f.why}</p>
          <p className="text-txt">{f.fix}</p>
          {id != null && <Button variant="subtle" size="sm" onClick={() => open(id)}>Open a request</Button>}
        </div>
      </details>
    </li>
  );
}

export function Hosts({ report: { network } }: { report: Report }) {
  const [all, setAll] = useState(false);
  const { hosts } = network;
  const total = Math.max(1, network.wire_bytes);
  return (
    <Card title="Down by host" span={6}>
      <Bars rows={(all ? hosts : hosts.slice(0, LISTED)).map((h) => ({
        name: h.host,
        share: h.wire_bytes / total,
        value: formatBytes(h.wire_bytes),
        hint: `${h.count} requests, ${h.failed} failed, ${formatBytes(h.sent_bytes)} up, p95 ${formatMs(h.p95_ms)}`,
      }))} />
      {hosts.length > LISTED && (
        <Button variant="ghost" size="sm" className="mt-2" onClick={() => setAll(!all)}>
          {all ? `Show the top ${LISTED}` : `Show all ${hosts.length}`}
        </Button>
      )}
    </Card>
  );
}

const KIND_NAMES: Record<Kind, string> = { json: "JSON", text: "Text", image: "Images", video: "Video", audio: "Audio", other: "Other" };

export function Kinds({ report: { network } }: { report: Report }) {
  const total = Math.max(1, network.wire_bytes);
  const kinds = [...network.kinds].sort((a, b) => b.wire_bytes - a.wire_bytes);
  return (
    <Card title="Down by type" span={6}>
      <Bars rows={kinds.map((k) => ({ name: KIND_NAMES[k.kind], share: k.wire_bytes / total, value: formatBytes(k.wire_bytes), hint: `${k.count} requests` }))} />
    </Card>
  );
}

export function TimeSpent({ report: { network } }: { report: Report }) {
  const list = network.most_time.slice(0, LISTED);
  const top = Math.max(1, ...list.map((e) => e.wait_ms + e.download_ms));
  return (
    <Card title="Where the time goes" span={6}>
      <Bars rows={list.map((e) => {
        const total = e.wait_ms + e.download_ms;
        return { name: endpointName(e, list), share: total / top, split: e.wait_ms / Math.max(1, total), value: formatMs(total), hint: `${e.method} ${e.host}${e.path}, ${e.count} requests` };
      })} />
      <Keys items={[["bg-accent", "waiting on the server"], ["bg-accent/35", "downloading"]]} />
    </Card>
  );
}
