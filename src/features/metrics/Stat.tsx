import clsx from "clsx";
import { formatBytes, formatMs } from "../../lib/format";
import { quantity } from "./insights";
import type { Report } from "./report";

export function Summary({ report, overview }: { report: Report; overview: boolean }) {
  const { network: net, app } = report;
  const stats: [string, string, boolean?][] = [
    ["Requests", quantity(net.count)],
    ["Failed", quantity(net.failed), net.failed > 0],

    ["Downloaded", formatBytes(net.wire_bytes)],
  ];
  if (net.latency) stats.splice(2,0,["95% within",formatMs(net.latency.p95)]);
  if (overview && app?.memory) stats.push(["Peak memory", formatBytes(app.memory.peak)]);
  return (
    <dl className="metric-stats">
      {stats.map(([label, value, bad]) => (
        <div key={label} className="min-w-0">
          <dt className="text-[12px] text-muted">{label}</dt>
          <dd className={clsx("mt-0.5 text-[19px] font-semibold leading-6 tabular-nums", bad && "text-danger")}>{value}</dd>
        </div>
      ))}
    </dl>
  );
}
