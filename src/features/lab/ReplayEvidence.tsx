import clsx from "clsx";
import { useMemo, useState } from "react";
import { Select } from "../../components/ui/Select";
import { sentence } from "./caseDraft";
import { atInput, display, fact, linear, type Recording } from "./traceHistory";

export function ReplayHistory({ document, step }: { document: string; step?: number | null }) {
  const trace = useMemo(() => JSON.parse(document) as Recording, [document]);
  const [input, setInput] = useState(() => step && linear(trace) && trace.attempts[step - 1] ? step - 1 : 0);
  const [sample, setSample] = useState<number | null>(null);
  if (!trace.attempts.length) return null;
  const { attempt, before, expected, reject, forbidden } = atInput(trace, input);
  const position = sample ?? (forbidden >= 0 ? forbidden : attempt.observations.length - 1);
  const current = attempt.observations[position]?.facts;
  const keys = [...new Set([...Object.keys(expected), ...reject.map(([key]) => key), ...Object.keys(current ?? {}), ...Object.keys(before ?? {})])];
  return <section className="space-y-3 rounded-lg border border-line p-3" aria-label="Input history">
    <div className="flex flex-wrap items-baseline justify-between gap-2">
      <h3 className="font-semibold">Input history</h3>
      <span className="text-xs text-muted">Read only · {attempt.ack} at {attempt.atMs} ms</span>
    </div>
    <div className="grid gap-3 sm:grid-cols-2">
      <Select aria-label="Recorded input" value={input} onChange={(e) => {
        setInput(Number(e.target.value));
        setSample(null);
      }}>
        {trace.attempts.map((item, i) => <option key={i} value={i}>{i + 1} · {sentence(item)}</option>)}
      </Select>
      <Select aria-label="Observation" value={position} disabled={!current} onChange={(e) => setSample(Number(e.target.value))}>
        {!current && <option value={-1}>No observation</option>}
        {attempt.observations.map((item, i) => <option key={i} value={i}>
          {i + 1} of {attempt.observations.length} · {item.atMs} ms
        </option>)}
      </Select>
    </div>
    {reject.length > 0 && <p className={clsx("break-words text-xs", forbidden >= 0 ? "text-danger" : "text-muted")}>
      {forbidden >= 0 ? `Forbidden state at observation ${forbidden + 1}` : "Forbidden state"} · {reject.map(([key, value]) => `${key} = ${display(value)}`).join(" and ")}
    </p>}
    <div className="max-h-64 overflow-auto">
      <table className="w-full table-fixed break-words text-left text-xs tabular-nums">
        <thead className="sticky top-0 bg-surface-2"><tr>
          {["Field", "Before", "Observed", "Expected"].map((label) => <th key={label} className="p-2 font-medium">{label}</th>)}
        </tr></thead>
        <tbody>{keys.map((key) => {
          const actual = fact(current, key);
          const goal = fact(expected, key);
          return <tr key={key} className="border-t border-line">
            <th className="p-2 font-medium">{key}</th>
            <td className="p-2 text-muted">{display(fact(before, key))}</td>
            <td className={clsx("p-2", actual === undefined ? "text-warn" : goal !== undefined && actual !== goal && "text-danger")}>{display(actual)}</td>
            <td className="p-2">{goal === undefined ? "—" : display(goal)}</td>
          </tr>;
        })}</tbody>
      </table>
    </div>
  </section>;
}

export function ReplayEvidence({ document }: { document: string }) {
  const trace = JSON.parse(document) as Recording;
  if (!trace.plan) return null;
  const { expect } = trace.plan;
  const last = trace.attempts[trace.attempts.length - 1]?.observations ?? [];
  const rows = [
    { time: "Start", facts: trace.initial },
    ...last.slice(-4).map(({ atMs, facts }) => ({ time: `${atMs} ms`, facts })),
    { time: "Goal", facts: expect },
  ];
  const keys = Object.keys(expect).slice(0, 8);
  return (
    <div className="overflow-auto rounded-lg border border-line">
      <table className="w-full text-left text-[12px] tabular-nums">
        <caption className="px-3 py-2 text-left text-muted">
          Recorded states{last.length > 4 ? " · Last four updates" : ""}{Object.keys(expect).length > 8 ? " · First eight fields" : ""}
        </caption>
        <thead className="bg-surface-2">
          <tr>
            <th className="px-3 py-1.5 font-medium">Time</th>
            {keys.map((key) => <th key={key} className="max-w-44 truncate px-3 font-medium" title={key}>{key}</th>)}
          </tr>
        </thead>
        <tbody>
          {rows.map(({ time, facts }, i) => (
            <tr key={i} className="border-t border-line">
              <th className="whitespace-nowrap px-3 py-1.5 font-medium">{time}</th>
              {keys.map((key) => {
                const actual = Object.prototype.hasOwnProperty.call(facts, key) ? facts[key] : undefined;
                const value = actual === undefined ? "Missing" : JSON.stringify(actual);
                return <td key={key} title={value} className={clsx("max-w-44 truncate px-3 font-mono",
                  actual === undefined ? "text-warn" : time === "Goal" ? "font-semibold" :
                  actual === expect[key] ? "text-ok" : time !== "Start" && "text-danger")}>{value}</td>;
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
