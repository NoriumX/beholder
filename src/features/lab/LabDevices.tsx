import { useEffect, useMemo, useState, type ReactNode } from "react";
import clsx from "clsx";
import { Maximize2, Minimize2, MonitorSmartphone, Plus, RefreshCw, Video, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Menu } from "../../components/ui/Menu";
import { EmptyState } from "../../components/ui/primitives";
import { qError } from "../../lib/query";
import { isTauri } from "../../lib/tauri";
import { useAvdsQuery } from "../../queries/emulators";
import { labBusy } from "../../queries/lab";
import { useTraffic } from "../../store/traffic";
import { scenario, screenLimit, type Tile } from "../canvas/canvas";
import { CanvasBoard, type BoardItem, type BoardLink } from "../canvas/CanvasBoard";
import { DeviceInspector } from "../canvas/DeviceInspector";
import { Screen } from "../canvas/Screen";
import { useCanvas } from "../canvas/useCanvas";
import { columnTitle, explain, isProblem, picture, pictures, readable, type Picture, type Row } from "./combos";
import { titleOf } from "./environment";
import { deviceColumns, deviceName, laneOf, preparing, runningLine, wantedDevices, type Lane } from "./lanes";
import { RequestLine, Shot, StatePill } from "./LabPieces";
import { activeRuns } from "./summary";
import type { Lab, LabColumn } from "./types";

const CARD = { width: 236, height: 536 };
const PAST = { width: 112, height: 243 };

function useLanes(lab: Lab, rows: Row[], columns: LabColumn[], open: { id: string; column?: LabColumn } | null, focus: string | null, extra: string[], removed: string[]) {
  const [serials, setSerials] = useState<string[]>([]);
  const avds = useAvdsQuery().data;
  const wanted = useMemo(() => {
    const auto = wantedDevices(lab, columns, serials, avds ?? []).filter((w) => !removed.includes(w.serial));
    return [...auto, ...extra.filter((s) => !auto.some((w) => w.serial === s)).map((serial) => ({ serial }))];
  }, [lab, columns, serials, avds, extra, removed]);
  const canvas = useCanvas(Boolean(focus), wanted);
  const found = (canvas.devices.data ?? []).map((d) => d.serial);
  if (found.join() !== serials.join()) setSerials(found);
  const paired = deviceColumns(lab, columns, canvas.tiles.map((t) => t.serial), avds ?? [], open?.column);
  const lanes = canvas.tiles.map((tile) => ({ tile, name: deviceName(tile.serial, avds, tile.model), ...laneOf(lab, rows, tile.serial, paired.get(tile.serial), open?.id) }));
  return { ...canvas, lanes, avds };
}

type Shown = Lane & { tile: Tile; name: string };

const who = (lab: Lab, { column, name }: Shown) => (column ? titleOf(lab, column.profile || column.environment) : name);
const what = ({ row, running, state }: Shown) => row?.title ?? (running ? readable(scenario(running)) : state === "waiting" ? "Waiting for its turn" : "Ready");

function lineOf(lab: Lab, { running, run, state, column }: Shown): string {
  if (running) return runningLine(running);
  if (run && isProblem(state)) return explain(run).line;
  return column ? columnTitle(lab, column) : "";
}

function pastOf({ running, run, state }: Shown, limit: number): (Picture & { label: string; bad?: boolean })[] {
  if (running) return (running.trail ?? []).slice(-limit).map((path, i) => ({ path, taken: running.startedAt, label: `Screen ${i + 1}` }));
  if (!run) return [];
  const step = isProblem(state) ? explain(run).step : null;
  return pictures(run).slice(-limit).map((s) => ({ path: picture(s)!, taken: run.startedAt, label: s === step ? "The screen where it failed" : `Step ${s.index + 1}`, bad: s === step }));
}

function failedRequest({ running, run, state, tile }: Shown): { line: string; mock?: string } | null {
  if (run && isProblem(state)) return explain(run).request;
  const bad = running && tile.frame?.requests.filter((r) => r.startedAt >= running.startedAt && (r.failed || (r.status ?? 0) >= 400)).sort((a, b) => b.startedAt - a.startedAt)[0];
  return bad ? { line: `${bad.method} ${bad.path} ${bad.status ?? "failed"}` } : null;
}

export function LabCanvas({ lab, rows, columns, open, onOpen, bar }: {
  lab: Lab; rows: Row[]; columns: LabColumn[]; open: { id: string; column?: LabColumn } | null; onOpen: (id: string | null, column?: LabColumn) => void; bar: (summary: string, controls: ReactNode) => ReactNode;
}) {
  const [focus, setFocus] = useState<string | null>(null);
  const [extra, setExtra] = useState<string[]>([]);
  const [removed, setRemoved] = useState<string[]>([]);
  const { lanes, avds, now, available, devices, stop, select, mode, changeMode, report, retryVideo, reattach, setHidden, source } = useLanes(lab, rows, columns, open, focus, extra, removed);
  const focused = lanes.find((l) => l.serial === focus);
  const shown = focused ? [focused] : lanes;
  const error = qError(devices.error);

  function look(serial: string | null) {
    setFocus(serial);
    select(serial);
    if (serial) onOpen(null);
  }
  useEffect(() => {
    if (!focus) return;
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") setFocus(null);
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [focus]);
  function add(serial: string) {
    setRemoved(removed.filter((s) => s !== serial));
    setExtra([...extra.filter((s) => s !== serial), serial]);
  }
  function remove(serial: string) {
    setExtra(extra.filter((s) => s !== serial));
    setRemoved([...removed, serial]);
    stop(serial);
    look(null);
  }

  const items: BoardItem[] = [];
  const links: BoardLink[] = [];
  const limit = Math.max(2, Math.floor(6 / Math.max(1, shown.length)));
  let x = 0;
  for (const lane of shown) {
    const { serial, tile, row, state, running, run, column } = lane;
    const past = focused ? [] : pastOf(lane, limit);
    const bad = focused ? null : failedRequest(lane);
    const live = source(tile) === "video";
    past.forEach((shot, i) => {
      items.push({ id: `${serial}-${i}`, x, y: 146, ...PAST, content: <Shot path={shot.path} taken={shot.taken} label={shot.label} width={PAST.width} bad={shot.bad} /> });
      links.push({ from: `${serial}-${i}`, to: i + 1 < past.length ? `${serial}-${i + 1}` : serial });
      x += PAST.width + 52;
    });
    if (bad) {
      const at = past.length ? x - 276 : x;
      items.push({ id: `${serial}-request`, x: at, y: 440, width: 224, height: 34, content: <div className="flex h-full items-center rounded-[10px] border border-line bg-surface px-2"><RequestLine line={bad.line} mock={Boolean(bad.mock)} /></div> });
      links.push({ from: `${serial}-request`, to: serial, evidence: true });
      if (!past.length) x += 276;
    }
    items.push({ id: serial, x, y: 0, ...CARD, content: (
      <article className={clsx("relative h-full overflow-hidden rounded-xl border bg-surface text-[12px]", row && open?.id === row.id ? "border-accent" : "border-line")}>
        <button type="button" aria-label={`${who(lab, lane)} on ${lane.name}, ${what(lane)}`} title={run ? "See this result" : undefined}
          onClick={() => {
            look(run && row || focused ? null : serial);
            if (run && row) onOpen(row.id, column);
          }} className="focus-ring flex h-full w-full cursor-[inherit] flex-col text-left">
          <span className="w-full px-3 pb-2.5 pr-16 pt-3">
            <span className="block truncate text-[13px] font-semibold text-txt">{who(lab, lane)}</span>
            <span className="block truncate text-muted">{who(lab, lane) === lane.name ? serial : lane.name}</span>
          </span>
          <Screen tile={tile} now={now} mode={live ? "video" : "snapshots"} report={report} />
          <span className="flex w-full flex-col items-start gap-1 px-3 py-2.5">
            <span className="flex w-full items-center justify-between gap-2"><span className="truncate text-[13px] font-medium text-txt">{what(lane)}</span>{(running || run) && <StatePill state={state} />}</span>
            <span className="line-clamp-2 w-full break-words text-muted">{lineOf(lab, lane)}</span>
          </span>
        </button>
        <span data-fixed className="absolute right-1.5 top-1.5 flex">
          <Button size="icon" icon={focused ? Minimize2 : Maximize2} aria-label={focused ? "Show all devices" : `Focus ${lane.name}`} title={focused ? "Show all devices" : "Focus"} onClick={() => look(focused ? null : serial)} />
          <Button size="icon" icon={X} aria-label={`Remove ${lane.name}`} title="Remove from the canvas" onClick={() => remove(serial)} />
        </span>
        {reattach(tile) && <Button data-fixed icon={RefreshCw} className="absolute! left-1/2 top-[60%] -translate-x-1/2 bg-surface!" onClick={reattach(tile)}>Reconnect</Button>}
      </article>
    ) });
    x += CARD.width + 84;
  }

  const controls = (
    <>
      {isTauri && lanes.length > 0 && (
        <Button icon={Video} aria-pressed={mode === "video"} className={mode === "video" ? "bg-accent/14 text-accent!" : ""} onClick={() => changeMode(mode === "video" ? "snapshots" : "video")}>Live video</Button>
      )}
      {available.length > 0 && lanes.length < screenLimit && (
        <Menu width={230} onClose={() => {}} items={available.map((d) => ({ key: d.serial, label: deviceName(d.serial, avds, d.model), icon: MonitorSmartphone, onSelect: () => add(d.serial) }))}
          trigger={(t) => <Button {...t} icon={Plus} className="whitespace-nowrap">Add device</Button>} />
      )}
    </>
  );
  return (
    <>
      {bar(`${lanes.length} ${lanes.length === 1 ? "device" : "devices"}`, controls)}
      {error && <ErrorBox message={error} className="m-2" />}
      {lanes.length ? (
        <div className="mx-px mb-px flex min-h-0 flex-1 overflow-hidden rounded-b-[11px]">
          <CanvasBoard key={shown.map((l) => l.serial).join()} focused={Boolean(focused)} items={items} links={links} onHidden={setHidden} />
          {focused && <DeviceInspector key={focused.tile.since + focused.serial} tile={focused.tile} now={now} retry={() => retryVideo(focused.serial)} reattach={reattach(focused.tile)} />}
        </div>
      ) : labBusy(lab) && !available.length ? (
        <div role="status" className="flex flex-1 flex-col items-center justify-center">
          <EmptyState icon={<MonitorSmartphone size={18} />} title={preparing(lab)} hint="Your tests appear here as soon as it is ready" />
        </div>
      ) : devices.isPending ? <div className="flex-1" /> : (
        <div className="flex flex-1 flex-col items-center justify-center">
          <EmptyState icon={<MonitorSmartphone size={18} />} title={available.length ? "No devices on the canvas" : "No emulator is running"} hint={available.length ? "Add one to watch it here" : "Start one to watch your tests here"} />
          {!available.length && <Button onClick={() => useTraffic.getState().setActiveView("emulators")}>Open Emulators</Button>}
        </div>
      )}
    </>
  );
}

export function LabLive({ lab, rows, columns }: { lab: Lab; rows: Row[]; columns: LabColumn[] }) {
  const none = useMemo(() => [], []);
  const { lanes, now, report } = useLanes(lab, rows, columns, null, null, none, none);
  const live = lanes.filter((l) => l.running);
  const phase = activeRuns(lab)[0]?.phase ?? preparing(lab);
  return (
    <section aria-label="Running now" className="panel anim-slide-in-right flex w-[430px] shrink-0 flex-col text-[12px]">
      <header className="flex h-[51px] shrink-0 items-center gap-2.5 border-b border-line px-4">
        <span className="live-pulse h-1.5 w-1.5 rounded-full bg-accent" />
        <h3 className="text-[13px] font-semibold text-txt">Running now</h3>
      </header>
      <div className={clsx("grid min-h-0 flex-1 content-start gap-3 overflow-y-auto p-4", live.length > 1 && "grid-cols-2")}>
        {live.map((lane) => (
          <div key={lane.serial} className="flex flex-col gap-3 rounded-[10px] bg-surface-2/60 p-3">
            <div className="flex h-[300px] overflow-hidden rounded-[8px]"><Screen tile={lane.tile} now={now} mode="snapshots" report={report} /></div>
            <div className="min-w-0">
              <p className="truncate text-[13px] font-medium text-txt">{what(lane)}</p>
              <p className="truncate text-txt">{lineOf(lab, lane)}</p>
              <p className="mt-1.5 truncate text-muted">{who(lab, lane)}</p>
              <p className="truncate text-muted">{lane.name}</p>
            </div>
          </div>
        ))}
        {!live.length && <p className="text-muted">{phase}</p>}
      </div>
    </section>
  );
}
