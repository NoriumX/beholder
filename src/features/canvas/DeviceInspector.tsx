import { useState } from "react";
import clsx from "clsx";
import { ArrowUpRight, CircleCheck, CircleX, RefreshCw } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { qError } from "../../lib/query";
import { isTauri } from "../../lib/tauri";
import { useLabCommand } from "../../queries/lab";
import { useTraffic } from "../../store/traffic";
import { health, labMessages, outcome, scenario, step, stopTarget, textMismatch, type Observation, type Tile } from "./canvas";
import { ManualTap } from "./ManualTap";

const time = (ms: number) => new Date(ms).toLocaleTimeString("en-GB", { hour12: false });

function Request({ item }: { item: Observation }) {
  const available = useTraffic((s) => isTauri && s.exchanges.get(item.id)?.request.started_at === item.startedAt);
  function open() {
    const store = useTraffic.getState();
    if (store.exchanges.get(item.id)?.request.started_at === item.startedAt) store.requestSelect(item.id);
  }
  return (
    <details className="border-b border-line py-2 last:border-0">
      <summary className="focus-ring cursor-pointer break-all font-mono text-[11px]">
        <span className={clsx("mr-2", item.failed || (item.status ?? 0) >= 400 ? "text-danger" : "text-ok")}>
          {item.status ?? (item.failed ? "Error" : "Pending")}
        </span>
        {item.method} {item.path}
      </summary>
      <div className="mt-2 break-all text-muted">
        {item.host} · {time(item.startedAt)}{item.duration != null && ` · ${item.duration} ms`}
      </div>
      {available && <Button size="sm" className="mt-2" icon={ArrowUpRight} onClick={open}>Open in Requests</Button>}
    </details>
  );
}

function Verdict({ status }: { status: ReturnType<typeof outcome> }) {
  const Icon = status === "Passed" ? CircleCheck : status === "Failed" ? CircleX : null;
  return (
    <span className={clsx("inline-flex shrink-0 items-center gap-1 font-semibold",
      status === "Failed" ? "text-danger" : status === "Passed" ? "text-ok" : "text-muted")}>
      {Icon && <Icon size={14} aria-hidden="true" />}{status}
    </span>
  );
}

function StopRun({ target }: { target: NonNullable<ReturnType<typeof stopTarget>> }) {
  const [confirm, setConfirm] = useState(false);
  const stop = useLabCommand<typeof target>("canvas_stop_run");
  if (stop.isPending || stop.isSuccess) return <p role="status" className="mt-2 text-muted">Stopping Lab run…</p>;
  return <div className="mt-3">
    {confirm ? <>
      <p className="mb-2">Stop this run and its remaining tests on {target.serial}?</p>
      <Button size="sm" variant="danger" onClick={() => stop.mutate(target)}>Confirm stop</Button>
      <Button size="sm" variant="subtle" onClick={() => setConfirm(false)}>Cancel</Button>
    </> : <Button size="sm" variant="danger" onClick={() => setConfirm(true)}>Stop Lab run</Button>}
    {stop.error && <ErrorBox message={qError(stop.error) ?? "Could not stop the run."} />}
  </div>;
}

export function DeviceInspector({ tile, now, retry, reattach }: { tile: Tile; now: number; retry: () => void; reattach?: () => void }) {
  const tapsEnabled = useTraffic((s) => isTauri && s.uiConfig?.lab?.canvas_taps === true);
  const target = isTauri && stopTarget(tile);
  const { frame } = tile;
  const run = frame?.run;
  const status = outcome(run);
  const logs = labMessages(run);
  const mismatch = textMismatch(run?.stepFailure?.reason);
  const heading = "mb-2 text-[12px] font-semibold text-txt";
  return (
    <aside aria-label="Device inspector" className="min-h-0 w-[30%] min-w-[245px] max-w-[360px] shrink-0 overflow-y-auto border-l border-line bg-surface">
      <section className="border-b border-line p-4">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <h2 className="font-mono font-semibold">{tile.serial}</h2>
          <span className={tile.offline || tile.error ? "text-warn" : "text-muted"}>{health(tile, now)}</span>
        </div>
        {tile.videoError && !tile.offline && (
          <div className="mb-2 break-words rounded-md bg-warn/10 p-2 text-warn" role="status">
            <strong>Using snapshots</strong>
            <p className="mt-1 whitespace-pre-wrap">{tile.videoError}</p>
            <Button className="mt-2" size="sm" variant="subtle" icon={RefreshCw} onClick={retry}>Retry video</Button>
          </div>
        )}
        {tile.error && <ErrorBox message={tile.error} className="mt-3" />}
        {tile.offline && (
          <div className="mb-3 text-warn">
            <p>{reattach ? "Emulator available again. Reconnecting starts a fresh session." : "Emulator offline. Showing the last observation."}</p>
            {reattach && <Button className="mt-2" size="sm" icon={RefreshCw} onClick={reattach}>Reconnect</Button>}
          </div>
        )}
        <h3 className="mb-2 text-muted">Lab result</h3>
        <div className="flex items-center justify-between gap-2">
          <strong className="break-all">{scenario(run)}</strong>
          <Verdict status={status} />
        </div>
        {run ? (
          <>
            {run.row && <p className="mt-1 break-all text-muted">{run.row}</p>}
            <p className="mt-2 break-words">{step(run)}</p>
          </>
        ) : <p className="mt-1 leading-relaxed text-muted">Start a test in Lab after attaching this emulator.</p>}
        {target && <StopRun key={`${target.runId}-${target.startedAt}`} target={target} />}
        {logs.length > 0 && (
          <div className={clsx("mt-3 space-y-2 rounded-md border-l-2 p-2.5", status === "Failed" ? "border-danger bg-danger/10" : "border-warn bg-warn/10")}>
            <h3 className="font-semibold">{status === "Failed" ? "Failure details" : "Lab log"}</h3>
            {mismatch && (
              <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1">
                <dt className="text-muted">Expected</dt>
                <dd className="whitespace-pre-wrap break-words font-medium">{mismatch.expected || '""'}</dd>
                <dt className="text-muted">Actual</dt>
                <dd className="whitespace-pre-wrap break-words font-semibold text-danger">{mismatch.actual || '""'}</dd>
              </dl>
            )}
            {logs.map((entry, index) => {
              const message = <p className="whitespace-pre-wrap break-words font-mono text-[11px] leading-relaxed">{entry}</p>;
              return mismatch && index === 0 ? (
                <details key={index}>
                  <summary className="focus-ring cursor-pointer text-[11px] text-muted">Test output</summary>
                  {message}
                </details>
              ) : <div key={index}>{message}</div>;
            })}
          </div>
        )}
      </section>
      <section className="border-b border-line p-4">
        <h3 className={heading}>Observed requests</h3>
        {frame?.requests.length ? (
          <>
            <p className="mb-1 text-[11px] leading-relaxed text-muted">Up to 20 recent requests from this emulator.</p>
            {frame.requests.map((item) => <Request key={item.id} item={item} />)}
          </>
        ) : <p className="leading-relaxed text-muted">No requests observed. Capture must be running for this device.</p>}
      </section>
      {tapsEnabled && !tile.offline && <ManualTap tile={tile} now={now} />}
      <section className="p-4">
        <h3 className={heading}>Device details</h3>
        <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 break-words">
          <dt className="text-muted">Model</dt><dd>{tile.model || "Unknown"}</dd>
          <dt className="text-muted">OS build</dt><dd className="break-all">{frame?.build || "Unknown"}</dd>
          <dt className="text-muted">Screen</dt><dd>{frame ? `${frame.width} × ${frame.height}` : "Waiting"}</dd>
          {tile.video && <>
            <dt className="text-muted">Frames</dt>
            <dd className="tabular-nums" title="Decoded frames replaced by a newer frame before the next repaint. Excludes losses at the source.">
              {tile.video.drawn} drawn · {tile.video.dropped} skipped
            </dd>
          </>}
          <dt className="text-muted">Controller</dt><dd>{tapsEnabled ? "Argent · one tap at a time" : "View only"}</dd>
          <dt className="text-muted">Attached</dt><dd>{time(tile.since)}</dd>
        </dl>
      </section>
    </aside>
  );
}
