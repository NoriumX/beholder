import type { AvdInfo } from "../../store/types";
import { isProblem, joined, readable, runsItem, sameColumn, subject, type CellState, type Row } from "./combos";
import { activeRuns } from "./summary";
import type { Lab, LabColumn, LabRun, LabRunning } from "./types";

export interface Lane {
  serial: string;
  column?: LabColumn;
  row?: Row;
  state: CellState;
  running?: LabRunning;
  run: LabRun | null;
}

type Avd = Pick<AvdInfo, "name" | "serial">;

const serialOf = (run: LabRunning) => run.serial ?? run.device;

export function deviceName(serial: string, avds: Avd[] = [], model = ""): string {
  return avds.find((a) => a.serial === serial)?.name.replace(/_/g, " ") || model || serial;
}

function runsOn(name: string | undefined, avd: string): boolean {
  return name === avd || Boolean(name?.startsWith(avd) && /^_\d+$/.test(name.slice(avd.length)));
}

export function deviceColumns(lab: Lab, columns: LabColumn[], serials: string[], avds: Avd[], first?: LabColumn): Map<string, LabColumn> {
  const taken = new Map<string, LabColumn>();
  const put = (serial: string | null | undefined, column: LabColumn | null | undefined) => {
    if (serial && column && serials.includes(serial) && !taken.has(serial)) taken.set(serial, column);
  };
  for (const run of activeRuns(lab)) put(serialOf(run), run.column);
  const order = first ? [...columns].sort((a, b) => Number(sameColumn(b, first)) - Number(sameColumn(a, first))) : columns;
  const ran = lab.queue?.columns ?? [];
  for (const column of order) put(ran.find((c) => sameColumn(c, column))?.serial, column);
  const free = () => order.filter((c) => ![...taken.values()].some((t) => sameColumn(t, c)));
  const avdOf = (c: LabColumn) => lab.profiles?.find((p) => p.file === c.profile)?.avd || lab.environments?.find((e) => e.file === c.environment)?.avd;
  for (const column of free()) {
    const avd = avdOf(column);
    if (avd) put(serials.find((s) => !taken.has(s) && runsOn(avds.find((a) => a.serial === s)?.name, avd)), column);
  }
  for (const column of free()) if (!avdOf(column)) put(serials.find((s) => !taken.has(s)), column);
  return taken;
}

export function wantedDevices(lab: Lab, columns: LabColumn[], serials: string[], avds: Avd[]): { serial: string; since?: number }[] {
  const running = activeRuns(lab).flatMap((run) => {
    const serial = serialOf(run);
    return serial ? [{ serial, since: run.startedAt - 1 }] : [];
  });
  const matched = [...deviceColumns(lab, columns, serials, avds).keys()].filter((s) => !running.some((r) => r.serial === s)).map((serial) => ({ serial }));
  const wanted = [...running, ...matched];
  return wanted.length ? wanted : serials.slice(0, 1).map((serial) => ({ serial }));
}

export function laneOf(lab: Lab, rows: Row[], serial: string, column?: LabColumn, open?: string): Lane {
  const running = activeRuns(lab).find((r) => serialOf(r) === serial);
  if (running) return { serial, column: running.column ?? column, running, state: "running", run: null, row: rows.find((r) => runsItem(running, r)) };
  const cellOf = (row: Row) => row.cells.find((c) => column && sameColumn(c.column, column));
  if (rows.some((r) => cellOf(r)?.state === "waiting")) return { serial, column, state: "waiting", run: null };
  const known = rows.filter((r) => {
    const run = cellOf(r)?.run;
    return run && (!run.device || run.device === serial);
  }).sort((a, b) => cellOf(b)!.run!.startedAt - cellOf(a)!.run!.startedAt);
  const row = known.find((r) => r.id === open) ?? known.find((r) => isProblem(cellOf(r)!.state)) ?? known[0];
  const cell = row && cellOf(row);
  return { serial, column, row, state: cell?.state ?? "untested", run: cell?.run ?? null };
}

export function preparing(lab: Lab): string {
  const starting = lab.queue && !lab.queue.done ? lab.queue.columns.filter((c) => c.state === "starting" && c.avd) : [];
  return starting.length ? `Starting ${joined(starting.map((c) => readable(c.avd!)))}` : "Getting the devices ready";
}

export function runningLine(run: LabRunning): string {
  if (!run.step) return run.phase || "Preparing";
  return `Step ${run.step}${run.target ? `, ${subject(run.target)}` : ""}`;
}
