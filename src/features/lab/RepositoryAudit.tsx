import { useRef, useState } from "react";
import { FileCode2, FileUp, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Modal } from "../../components/ui/Modal";
import { Select } from "../../components/ui/Select";
import { invoke, isTauri } from "../../lib/tauri";
import { qError } from "../../lib/query";
import { CanvasBoard } from "../canvas/CanvasBoard";
import { compareRetries, readScope, retryCase, retryModel, type RetryEvidence, type Scope, type Strategy } from "./repositoryModel";
import { ReplayResult, type Decision } from "./ReplayTrace";

function RetryFixture({ lost }: { lost: number }) {
  const [rows, setRows] = useState<ReturnType<typeof compareRetries>>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);
  const verified = rows?.every((r) => r.matches);
  async function run(save = false) {
    setBusy(true);
    setError("");
    setSaved(false);
    try {
      if (save) setSaved(await invoke<boolean>("lab_retry_export", { lost }));
      else {
        setRows(undefined);
        setRows(compareRetries(lost, await invoke<RetryEvidence>("lab_retry_fixture", { lost })));
      }
    } catch (e) {
      setError(qError(e) ?? "Could not verify the retry fixture.");
    } finally {
      setBusy(false);
    }
  }
  return <section className="space-y-2 rounded-lg border border-line p-3">
    <div className="flex flex-wrap items-center gap-2">
      <h3 className="mr-auto font-semibold">Disposable fixture · {lost} lost {lost === 1 ? "response" : "responses"}</h3>
      <Button size="sm" disabled={busy || !isTauri} onClick={() => void run()}>Run in Lab</Button>
      {verified && <Button size="sm" disabled={busy} onClick={() => void run(true)}>{saved ? "Saved" : "Save regression"}</Button>}
    </div>
    <p className="text-xs text-muted">Runs three local HTTP receivers with separate in-memory SQLite databases. The control and both write strategies use synthetic data. This checks fixture behavior only.</p>
    {busy && <p role="status">Working…</p>}
    {error && <p role="alert" className="text-danger">{error}</p>}
    {rows && <>
      <table className="w-full text-left text-xs tabular-nums">
        <thead><tr><th>Strategy</th><th>POSTs</th><th>Disconnects</th><th>Model rows</th><th>SQLite rows</th><th>Final receipt</th></tr></thead>
        <tbody>{rows.map((row) => <tr key={row.label} className="border-t border-line">
          <th className="py-2">{row.label}</th><td>{row.requests}</td><td>{row.interruptions}</td>
          <td>{row.expected.join(" → ")}</td>
          <td className={row.rows.some((n) => n !== 1) ? "text-danger" : "text-ok"}>{row.rows.join(" → ")}</td><td>Matched</td>
        </tr>)}</tbody>
      </table>
      <p role="status" className={verified ? "text-ok" : "text-warn"}>{verified
        ? "Fixture reproduced duplicate writes. The per-ID strategy kept one row."
        : "The fixture diverged from the model. Review the counts."}</p>
    </>}
  </section>;
}

export function RetryPath({ path, lines }: { path: ReturnType<typeof retryModel>[number]; lines: { client: number; service: number } }) {
  const nodes = Array.from({ length: path.lost + 1 }, (_, i) => {
    const [send, write, reply] = path.events.slice(i * 3, i * 3 + 3);
    return {
      id: String(i), x: i * 218, y: 0, width: 184, height: 132,
      content: <div className={`flex h-full flex-col justify-between rounded-xl border bg-surface p-3 ${write.rows > 1 ? "border-danger" : "border-line"}`}>
        <div className="flex items-center justify-between text-[11px] text-muted">
          <span>Attempt {i + 1}</span><span className="font-mono">Client L{lines.client}</span>
        </div>
        <strong>{send.label}</strong>
        <div className="flex items-center justify-between text-xs">{write.label}<span className="text-muted">L{lines.service}</span></div>
        <div className="flex items-center justify-between border-t border-line pt-2 text-xs">
          <span className={i < path.lost ? "text-warn" : "text-ok"}>{reply.label}</span>
          <strong className={write.rows > 1 ? "text-danger" : ""}>{write.rows} {write.rows === 1 ? "row" : "rows"}</strong>
        </div>
      </div>,
    };
  });
  return <div className="flex h-[260px] overflow-hidden rounded-lg border border-line">
    <CanvasBoard key={path.lost} items={nodes} links={nodes.slice(1).map((node, i) => ({ from: nodes[i].id, to: node.id }))} />
  </div>;
}

function Review({ scope }: { scope: Scope }) {
  const [lines, setLines] = useState({ client: 0, service: 0 });
  const [strategy, setStrategy] = useState<Strategy | "">("");
  const [limit, setLimit] = useState(1);
  const [selected, setSelected] = useState(1);
  const [result, setResult] = useState<Decision | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const ready = lines.client && lines.service && strategy;
  const paths = ready ? retryModel(ready, limit) : [];
  const path = paths[selected];
  async function replay(file: File) {
    setError("");
    setResult(null);
    setBusy(true);
    try {
      if (file.size > 4 * 1024 * 1024) throw new Error("Trace exceeds 4 MiB.");
      const decision = await invoke<Decision>("lab_replay_trace", { document: await file.text(), catalog: null });
      if (!decision.timeline?.length) throw new Error("Select a trace with order evidence.");
      setResult(decision);
    } catch (e) {
      setError(qError(e) ?? "Could not replay this trace.");
    } finally {
      setBusy(false);
    }
  }
  return <>
    <p className="text-muted">TypeScript {scope.parser} · Select the two call sites for one operation. Confirm the write behavior from the source before modeling a lost response.</p>
    <div className="grid gap-3 sm:grid-cols-2">
      {(["client", "service"] as const).map((role) => {
        const site = scope[role];
        return <div className="min-w-0 rounded-lg border border-line p-3" key={role}>
          <strong className="break-all">{role === "client" ? "Client" : "Service"} · {site.file}</strong>
          <p className="my-1 font-mono text-xs text-muted">{site.revision.slice(0, 10)} · {site.changed ? "Changed or untracked" : "Matches HEAD"}</p>
          {site.status === "review" ?
            <Select aria-label={role + " line"} value={lines[role]} disabled={busy} onChange={(e) => {
              setLines({ ...lines, [role]: Number(e.target.value) });
              setStrategy("");
            }}>
              <option disabled value={0}>Choose a line…</option>
              {site.lines.map((line) => <option key={line} value={line}>{role === "client" ? "Possible POST" : "Possible write"} · line {line}</option>)}
            </Select> : <p className="text-warn">Inconclusive · {site.status}</p>}
        </div>;
      })}
    </div>
    <div className="flex items-end gap-3">
      <Select label="Assumed service behavior" value={strategy} disabled={busy || !lines.client || !lines.service}
        onChange={(e) => setStrategy(e.target.value as Strategy)}>
        <option value="" disabled>Choose after review…</option>
        <option value="per-request">Commit each request</option>
        <option value="per-id">Commit once per ID</option>
      </Select>
      <Select label="Maximum retries" value={limit} disabled={busy} onChange={(e) => { setLimit(Number(e.target.value)); setSelected(1); }}>
        {[1, 2, 3].map((n) => <option key={n}>{n}</option>)}
      </Select>
    </div>
    {path && <>
      <div className="flex flex-wrap items-center gap-2">
        <strong className="mr-auto">{path.violated ? "Model counterexample" : !path.lost ? "Control · One request" : "No violation on this path"}</strong>
        {paths.map((p) => <Button key={p.lost} size="sm" variant={selected === p.lost ? "subtle" : "ghost"}
          aria-pressed={selected === p.lost} onClick={() => setSelected(p.lost)}>{p.lost ? `Lost · ${p.lost}` : "Control"}</Button>)}
      </div>
      <p className="text-xs text-muted">Retry model v1 · One user · one operation ID · {paths.length} paths checked · {paths.reduce((n, p) => n + p.events.length, 0)} events. The rule permits at most one committed row. The final response arrives. Concurrent clients and other failures are outside this model.</p>
      <RetryPath path={path} lines={lines} />
      {path.lost > 0 && <RetryFixture key={path.lost} lost={path.lost} />}
    </>}
    <section className="space-y-2 border-t border-line pt-3">
      <h3 className="font-semibold">Independent device evidence</h3>
      <p className="text-xs text-muted">Compare a recorded order with the model. A replay cannot establish which source revision ran. Verify the build and operation independently.</p>
      <input type="file" hidden ref={input} accept=".json" onChange={(e) => {
        const file = e.target.files?.[0];
        e.target.value = "";
        if (file) void replay(file);
      }} />
      <Button icon={FileUp} disabled={busy || !isTauri} onClick={() => input.current?.click()}>Replay order trace</Button>
      {error && <p role="alert" className="text-danger">{error}</p>}
      {result && <ReplayResult decision={result} />}
    </section>
  </>;
}

export function RepositoryAudit() {
  const [lost, setLost] = useState<number | null>(null);
  const [open, setOpen] = useState(false);
  const [scope, setScope] = useState<Scope | null>(null);
  const [error, setError] = useState("");
  const file = useRef<HTMLInputElement>(null);
  const generation = useRef(0);
  function close() {
    generation.current++;
    setOpen(false);
    setScope(null);
    setLost(null);
    setError("");
  }
  async function load(input: File) {
    const current = ++generation.current;
    setError("");
    setScope(null);
    setLost(null);
    try {
      if (input.size > 65536) throw new Error("Source review exceeds 64 KiB.");
      const document = await input.text();
      if (current !== generation.current) return;
      const count = retryCase(document);
      if (count !== null) setLost(count);
      else setScope(readScope(document));
    } catch {
      if (current === generation.current) setError("Expected a Beholder source review or retry regression up to 64 KiB.");
    }
  }
  return <>
    <Button icon={FileCode2} size="sm" className="w-full !justify-start" onClick={() => setOpen(true)}>Repository audit</Button>
    <Modal open={open} onClose={close} width={980} className="!max-w-[calc(100vw-3rem)]" ariaLabel="Repository audit">
      <div className="space-y-4 p-5 text-[13px] text-txt">
        <header className="flex items-center gap-2">
          <h2 className="mr-auto text-base font-semibold">Repository audit · Order retries</h2>
          <input type="file" hidden accept=".json" ref={file} onChange={(e) => {
            const selected = e.target.files?.[0];
            e.target.value = "";
            if (selected) void load(selected);
          }} />
          <Button icon={FileUp} onClick={() => file.current?.click()}>Open review or regression</Button>
          <Button size="icon" icon={X} aria-label="Close audit" onClick={close} />
        </header>
        {lost !== null && <RetryFixture key={lost} lost={lost} />}
        {!scope && lost === null && <div className="space-y-3 rounded-lg border border-line p-4">
          <p>Choose one client file and one service file in local Git checkouts. From Beholder, run the command with your paths and open the resulting JSON.</p>
          <code className="block break-all rounded-lg bg-bg p-3">node scripts/lab-pilot/audit.mjs client.ts service.ts review.json</code>
          <p className="text-muted">The scanner reads the two selected files. No repository code runs. Only relative file names, revisions, change flags and candidate line numbers enter the review.</p>
        </div>}
        {error && <p role="alert" className="text-danger">{error}</p>}
        {scope && <Review scope={scope} />}
      </div>
    </Modal>
  </>;
}
