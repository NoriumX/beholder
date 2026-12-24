import { Activity, useEffect, useRef, useState } from "react";
import clsx from "clsx";
import { ArrowUpRight, CircleCheck, CircleX, Eye, FlaskConical, LayoutGrid, Maximize2, Minimize2, MonitorSmartphone, RefreshCw, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { qError } from "../../lib/query";
import { isTauri } from "../../lib/tauri";
import { useLabCommand } from "../../queries/lab";
import { useTraffic } from "../../store/traffic";
import { health, labMessages, outcome, scenario, screenLimit, step, stopTarget, textMismatch, type Observation, type Tile } from "./canvas";
import { CanvasBoard } from "./CanvasBoard";
import { Screen } from "./Screen";
import { ManualTap } from "./ManualTap";
import { RestoreButton, RestoreCanvas } from "../lab/RestoreCanvas";
import { useLabCanvas } from "../lab/restoreState";
import { PreviewButton, PreviewCanvas } from "../lab/PreviewCanvas";
import { useCanvas } from "./useCanvas";

const layouts = [{ value: "free", label: "Freeform" }, { value: "grid", label: "Grid" }, { value: "list", label: "List" }] as const;
const time = (ms: number) => new Date(ms).toLocaleTimeString("en-GB", { hour12: false });

const modes = [{ value: "snapshots", label: "Snapshots" }, { value: "video", label: "Live video" }] as const;

function sourceLabel(tile: Tile, now: number, video: boolean) {
  const state = health(tile, now);
  if (state === "Live") return tile.video?.fps ? `Live · ${tile.video.fps} fps` : "Live";
  if (state !== "Connected") return state;
  if (tile.videoError) return "Snapshot fallback";
  return video ? "Starting video…" : "Snapshot";
}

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

function Inspector({ tile, now, retry, reattach }: { tile: Tile; now: number; retry: () => void; reattach?: () => void }) {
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

export function CanvasView() {
  const { from, tool } = useLabCanvas();
  return <>
    <Activity mode={from ? "hidden" : "visible"}><DeviceCanvas /></Activity>
    {from && (tool === "preview" ? <PreviewCanvas from={from} /> : <RestoreCanvas from={from} />)}
  </>;
}

function DeviceCanvas() {
  const [layout, setLayout] = useState<"free" | "grid" | "list">("free");
  const [focused, setFocused] = useState(false);
  const { tiles, active, now, available, devices, add, stop, select, mode, changeMode, report, retryVideo, reattach, setHidden, source } =
    useCanvas(focused || layout === "list", layout === "free");
  const selectedButton = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (focused) selectedButton.current?.focus();
  }, [focused]);
  const list = !focused && layout === "list";
  const error = qError(devices.error);
  const visible = focused && active ? [active] : tiles;
  const cards = visible.map((tile) => {
    const { serial, frame } = tile;
    const live = source(tile) === "video";
    const state = source(tile) === "paused" && !tile.offline ? "Screen paused" : sourceLabel(tile, now, live);
    const status = outcome(frame?.run);
    return (
      <article key={serial} className={clsx("relative flex min-w-0 flex-col overflow-hidden rounded-xl border bg-surface",
        active === tile ? "border-accent" : "border-line", layout === "free" ? "h-full" : !list && "flex-1")}>
        <button ref={active === tile ? selectedButton : undefined} type="button" aria-pressed={active === tile} aria-label={`Inspect ${serial}`}
          className="focus-ring flex cursor-[inherit] min-h-0 w-full flex-1 flex-col text-left"
          onClick={() => select(serial)} onDoubleClick={() => { select(serial); setFocused(true); }}>
          <span className="flex w-full shrink-0 flex-wrap items-center gap-x-2 px-3 py-3 pr-16">
            <span className={clsx("h-2 w-2 rounded-full", state.startsWith("Live") ? "bg-ok" : state === "Snapshot" ? "bg-muted" : "bg-warn")} />
            <span className="font-mono font-semibold">{serial}</span>
            <span className={clsx("text-[11px] tabular-nums", state.startsWith("Live") ? "text-ok" : "text-muted")}>{state}</span>
          </span>
          {!list && <Screen tile={tile} now={now} mode={live ? "video" : "snapshots"} report={report} />}
          <span className={clsx("w-full shrink-0 px-3", focused ? "flex items-center justify-between gap-4 py-2" : "space-y-1.5 py-3")}>
            <span className="flex min-w-0 items-center justify-between gap-2">
              <span className="truncate font-medium">{scenario(frame?.run)}</span>
              <Verdict status={status} />
            </span>
            {!focused && <span className="block truncate text-muted">{step(frame?.run)}</span>}
            <span className="block shrink-0 text-[11px] tabular-nums text-muted">
              {tile.video ? `Last frame at ${time(tile.video.at)}` : frame ? `Snapshot at ${time(frame.capturedAt)} · ${Math.max(0, Math.floor((now - frame.capturedAt) / 1000))}s ago` : "No screen yet"}
            </span>
          </span>
        </button>
        <div data-fixed className="absolute right-1.5 top-1.5 flex">
          {!focused && <Button size="icon" icon={Maximize2} aria-label={`Focus ${serial}`} title="Focus screen"
            onClick={() => { select(serial); setFocused(true); }} />}
          <Button size="icon" icon={X} aria-label={`Detach ${serial}`} title="Stop viewing"
            onClick={() => { stop(serial); setFocused(false); }} />
        </div>
      </article>
    );
  });


  return (
    <div className="flex h-full min-h-0 flex-col overflow-hidden rounded-xl border border-line bg-bg text-[12px] text-txt"
      onKeyDown={(e) => { if (e.key === "Escape") setFocused(false); }}>
      <header className="flex shrink-0 flex-wrap items-center gap-3 border-b border-line bg-surface px-4 py-2.5">
        <h1 className="flex items-center gap-2 text-[14px] font-semibold"><LayoutGrid size={16} />Live devices</h1>
        <Button icon={FlaskConical} onClick={() => useTraffic.getState().setActiveView("lab")}>Open Lab</Button>
        <span className="flex items-center gap-1.5 text-muted"><Eye size={14} />{isTauri ? "Observing" : "View only · Demo"}</span>
        <div className="ml-auto flex flex-wrap items-center gap-2">
          <PreviewButton from="canvas" />
          <RestoreButton from="canvas" />
          {isTauri && active && (
            <SegmentedControl options={modes} value={mode} onChange={changeMode} ariaLabel="Screen source"
              className="[&_button]:transition-none [&_[aria-checked=true]]:bg-accent/20 [&_[aria-checked=true]]:text-txt [&_[aria-checked=true]]:ring-1 [&_[aria-checked=true]]:ring-accent/60" />
          )}
          {!focused && tiles.length < screenLimit && (
            <select aria-label="Attach emulator" value="" onChange={(e) => add(e.target.value)}
              disabled={!available.length || !!error}
              className="focus-ring h-7 max-w-[220px] rounded-lg border border-line bg-surface px-2 disabled:text-muted">
              <option value="" disabled>{devices.isPending ? "Looking for emulators…" : available.length ? "Attach emulator…" : "No other emulators"}</option>
              {available.map((d) => <option key={d.transport} value={d.serial}>{d.serial} · {d.model}</option>)}
            </select>
          )}
          {focused ? (
            <Button size="sm" icon={Minimize2} onClick={() => setFocused(false)}>Overview · Esc</Button>
          ) : <SegmentedControl options={layouts} value={layout} onChange={setLayout} ariaLabel="Canvas layout" />}
        </div>
      </header>
      {error && <ErrorBox message={error} className="m-2" />}
      {!active ? (
        <div className="m-auto flex max-w-sm flex-col items-center gap-3 p-6 text-center">
          <MonitorSmartphone size={32} className="text-muted" />
          <h2 className="text-[15px] font-semibold">Compare up to four Android emulators</h2>
          <p className="leading-relaxed text-muted">Attach an emulator, then start a test in Lab. Switch from snapshots to live video whenever you need to see a transition.</p>
          {!available.length && !devices.isPending && <Button onClick={() => useTraffic.getState().setActiveView("emulators")}>Open Emulators</Button>}
        </div>
      ) : (
        <div className="flex min-h-0 flex-1">
          {layout === "free" ? (
            <CanvasBoard focused={focused} selected={active.serial} onHidden={setHidden} items={cards.map((content, i) => ({
              id: visible[i].serial, content, x: i * 390, y: 0, width: 310, height: 678,
            }))} />
          ) : <div className="flex min-w-0 flex-1 flex-col gap-3 overflow-auto p-3">
            <div className={clsx("gap-3", list ? "flex flex-col" : cards.length > 2 ? "grid grid-cols-2 grid-rows-2 min-h-[560px] flex-1" : "flex min-h-[280px] flex-1")}>
              {cards}
            </div>
            {list && <div className="flex min-h-[250px] flex-1"><Screen tile={active} now={now} mode={mode} report={report} /></div>}
          </div>}
          <Inspector key={active.since + active.serial} tile={active} now={now} retry={() => retryVideo(active.serial)} reattach={reattach} />
        </div>
      )}
    </div>
  );
}
