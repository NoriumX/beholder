import { useRef, useState } from "react";
import { ReplayEvidence, ReplayHistory } from "./ReplayEvidence";
import { explore } from "./explore";
import clsx from "clsx";
import { FileJson, History, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { CompareRuns } from "./CompareRuns";
import { Modal } from "../../components/ui/Modal";
import { invoke, isTauri } from "../../lib/tauri";
import { qError } from "../../lib/query";
import order from "../../../crates/bh-engine/tests/traces/order.json";
import healthy from "../../../crates/bh-engine/tests/traces/cart.json";
import alreadyMet from "../../../crates/bh-engine/tests/traces/already-met.json";
import split from "../../../crates/bh-engine/tests/traces/split.json";

export interface Decision {
  verdict: "pass" | "fail" | "inconclusive";
  confirmed: number;
  skipped: number;
  alignment?: (number | null)[];
  elapsedMs: number;
  reason: string;
  step: number | null;
  timeline?: {
    step: number;
    atMs: number;
    id: string;
    observed: number;
    attempts: number;
    accepted: number;
    committed: number | null;
    linked: boolean;
  }[];
}

interface Selection {
  file: string;
  revision: string;
  scenario: string;
}

const examples = [
  { label: "Healthy cart", trace: healthy },
  { label: "Healthy order", trace: { ...order, attempts: order.attempts.map((entry) => ({
    ...entry, effects: { ...entry.effects, after: { ...entry.effects.after, rows: 1 } },
  })) } },
  { label: "Already at goal", trace: alreadyMet },
  { label: "Split observations", trace: split },
  { label: "Duplicate order", trace: order },
];

export function ReplayResult({ decision }: { decision: Decision }) {
  const { verdict, reason, step, confirmed, skipped, elapsedMs } = decision;
  return (
    <div role="status" className="rounded-lg border border-line bg-bg p-4">
      <div className="flex items-center justify-between">
        <strong className={clsx("text-[15px] capitalize", verdict === "pass" ? "text-ok" : verdict === "fail" ? "text-danger" : "text-warn")}>{verdict}</strong>
        {step !== null && <span className="text-muted">Step {step}</span>}
      </div>
      <p className="mt-1 leading-relaxed">{reason}</p>
      <div className="mt-3 flex flex-wrap gap-3 border-t border-line pt-3 tabular-nums text-muted">
        <span>{confirmed} confirmed</span><span>{skipped} skipped</span><span>{elapsedMs} ms in trace</span>
      </div>
      {decision.timeline?.map((entry) => (
        <div key={entry.step} className="mt-3 space-y-2 border-t border-line pt-3">
          <div className="flex items-center justify-between gap-2">
            <span className="truncate font-mono text-xs" title={entry.id}>{entry.id}</span>
            <span className={clsx("shrink-0 text-xs", entry.linked ? "text-ok" : "text-muted")}>
              {entry.linked ? "Linked" : "Observed"} · {entry.atMs} ms
            </span>
          </div>
          <dl className="grid grid-cols-3 gap-2 rounded-md bg-surface-2 px-3 py-2 text-xs">
            {([["POST attempts", entry.attempts], ["Receipts", entry.accepted], ["SQLite rows", entry.committed]] as const).map(([key, count]) => (
              <div key={key}>
                <dt className="text-muted">{key}</dt>
                <dd className={clsx("mt-1 text-base font-semibold tabular-nums", key === "SQLite rows" && count !== null && count > 1 && "text-danger")}>{count ?? "Unknown"}</dd>
              </div>
            ))}
          </dl>
          {entry.observed > 0 && <p className="text-xs text-muted">Other requests observed during this step · {entry.observed}</p>}
        </div>
      ))}
    </div>
  );
}

export function ReplayTrace({ catalog }: { catalog?: Selection }) {
  const [open, setOpen] = useState(false);
  const [mode, setMode] = useState<"trace" | "compare">("trace");
  const [label, setLabel] = useState("");
  const [result, setResult] = useState<{ decision: Decision; document: string } | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [seed, setSeed] = useState("1");
  const [report, setReport] = useState<Awaited<ReturnType<typeof explore>> | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const generation = useRef(0);
  if (!isTauri) return null;

  function close() {
    generation.current++;
    setMode("trace");
    setOpen(false);
    setReport(null);
    setLabel("");
    setResult(null);
    setBusy(false);
    setError("");
  }

  async function evaluate(name: string, source: string | File) {
    const current = ++generation.current;
    setLabel(name);
    setReport(null);
    setError("");
    setResult(null);
    setBusy(true);
    try {
      if (typeof source !== "string" && source.size > 4 * 1024 * 1024) throw new Error("Trace exceeds 4 MiB");
      let document = typeof source === "string" ? source : await source.text();
      if (/\.ya?ml$/i.test(name)) document = await invoke<string>("lab_trace_yaml", { document });
      if (current !== generation.current) return;
      const decision = await invoke<Decision>("lab_replay_trace", { document, catalog: catalog ?? null });
      if (current === generation.current) setResult({ decision, document });
    } catch (err) {
      if (current === generation.current) setError(qError(err) ?? "Could not replay the trace.");
    } finally {
      if (current === generation.current) setBusy(false);
    }
  }

  async function testFaults(document: string, finish = false) {
    const current = ++generation.current;
    setError("");
    setBusy(true);
    let cases = finish ? report?.cases ?? [] : [];
    if (!finish) setReport(null);
    try {
      do {
        const next = await explore(document, Number(seed), (variant) => {
          if (current !== generation.current) throw new Error("Exploration stopped.");
          return invoke<Decision>("lab_replay_trace", { document: variant, catalog: null });
        }, cases.length);
        if (current !== generation.current) return;
        cases = [...cases, ...next.cases];
        setReport({ ...next, cases });
        if (!next.remaining) return;
      } while (finish);
    } catch (err) {
      if (current === generation.current) setError(qError(err) ?? "Exploration failed.");
    } finally {
      if (current === generation.current) setBusy(false);
    }
  }

  return (
    <>
      <Button size="sm" icon={History} className={catalog ? "" : "w-full !justify-start"} onClick={() => setOpen(true)}>
        {catalog ? "Replay scenario" : "Replay trace"}
      </Button>
      <Modal open={open} onClose={close} ariaLabel="Offline replay" width={mode === "compare" ? 980 : 780} className="!max-w-[calc(100vw-3rem)]">
        <div className="space-y-4 p-5 text-[13px] text-txt">
          <div className="flex items-center justify-between">
            <h2 className="text-[16px] font-semibold">Offline replay</h2>
            {!catalog && <SegmentedControl ariaLabel="Review mode" value={mode} onChange={setMode}
              options={[{ value: "trace", label: "Single trace" }, { value: "compare", label: "Compare runs" }]} />}
            <Button size="icon" icon={X} aria-label="Close replay" onClick={close} />
          </div>
          {mode === "compare" ? <CompareRuns /> : <>
          {!result && <p className="leading-relaxed text-muted">
            {catalog ? `Check a recording against the UI steps in ${catalog.scenario}. Use a recording without an embedded plan.` :
              "Check a recorded sequence against its embedded plan. Try a sample or open a local trace."}
            {" "}Replay leaves devices, services and Lab history untouched.
          </p>}
          {!catalog && <div className="flex flex-wrap gap-2">
            {examples.map(({ label: name, trace }) => (
              <Button key={name} size="sm" variant={label === name ? "subtle" : "ghost"} disabled={busy}
                onClick={() => void evaluate(name, JSON.stringify(trace))}>{name}</Button>
            ))}
          </div>}
          {label && !examples.some((item) => item.label === label) && <h3 className="break-all font-medium">{label}</h3>}
          {result && (
            <div className={clsx("grid items-start gap-3", !catalog && "md:grid-cols-2")}>
              <ReplayResult decision={result.decision} />
              {!catalog && <ReplayEvidence document={result.document} />}
            </div>
          )}
          {!catalog && result && <ReplayHistory document={result.document} step={result.decision.step} />}
          {!catalog && result?.decision.verdict === "pass" && result.decision.confirmed > 0 && (
            <section className="space-y-2 rounded-lg border border-line p-3">
              <div className="flex flex-wrap items-center gap-2">
                <h3 className="mr-auto font-medium">Simulated faults</h3>
                <label>Seed <input type="number" min="0" max="4294967295" className="w-28 rounded border border-line bg-bg p-1"
                  value={seed} disabled={busy} onChange={(event) => { setSeed(event.target.value); setReport(null); }} /></label>
                <Button size="sm" disabled={busy || !seed} onClick={() => void testFaults(result.document)}>Explore faults</Button>
                {!!report?.remaining && (busy
                  ? <Button size="sm" onClick={() => { generation.current++; setBusy(false); }}>Pause</Button>
                  : <Button size="sm" onClick={() => void testFaults(result.document, true)}>Check remaining</Button>)}
              </div>
              <p className="text-xs text-muted">Each local copy changes one fact or event. Progress is saved in this view every 24 checks.</p>
              {report && <>
                <p role="status" className={report.cases.some((c) => c.actual !== c.expected) ? "text-danger" : "text-txt"}>
                  {report.cases.filter((c) => c.actual !== c.expected).length} mismatches · {report.cases.length} checked · {report.remaining} untested
                </p>
                <table className="w-full text-left text-xs">
                  <thead><tr><th>Input</th><th>Change</th><th>Expected</th><th>Observed</th></tr></thead>
                  <tbody>{report.cases.map((c) => (
                    <tr className={c.expected !== c.actual ? "text-danger" : "text-muted"} key={c.input + c.name}>
                      <td>{c.input}</td><td>{c.name}</td><td>{c.expected}</td><td>{c.actual}</td>
                    </tr>
                  ))}</tbody>
                </table>
              </>}
            </section>
          )}
          {error && <p role="alert" className="break-words text-danger">{error}</p>}
          <div className="flex items-center justify-between gap-3 border-t border-line pt-4">
            <span className="text-[12px] text-muted">YAML or JSON · v1 · Up to 4 MiB</span>
            <input ref={input} type="file" hidden accept=".json,.yaml,.yml" onChange={({ currentTarget }) => {
              const file = currentTarget.files?.[0];
              if (file) void evaluate(file.name, file);
              currentTarget.value = "";
            }} />
            <Button variant="primary" icon={FileJson} disabled={busy} onClick={() => input.current?.click()}>
              {busy ? "Checking…" : "Open trace"}
            </Button>
          </div>
          </>}
        </div>
      </Modal>
    </>
  );
}
