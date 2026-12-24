import type { LabRunning } from "../lab/types";
import type { UiScreen } from "../uitree/types";
import type { VideoStats } from "./video";

export interface Emulator {
  serial: string;
  transport: string;
  model: string;
}

export interface Observation {
  id: number;
  startedAt: number;
  method: string;
  host: string;
  path: string;
  status: number | null;
  failed: boolean;
  duration: number | null;
}

export interface Frame extends UiScreen {
  capturedAt: number;
  build: string | null;
  run: (LabRunning & { runId?: number; stepFailure?: { step: number; reason?: string | null } | null }) | null;
  requests: Observation[];
}

export interface Tile extends Emulator {
  since: number;
  offline: boolean;
  frame?: Frame;
  error?: string;
  video?: VideoStats;
  videoError?: string;
}

export type Sample = Frame | Pick<Frame, "run" | "requests"> | string | null;
export type Mode = "snapshots" | "video";

export const screenLimit = 4;

export function screenSources(tiles: Tile[], active: Tile | undefined, mode: Mode, single: boolean, hidden: ReadonlySet<string>) {
  const visible = tiles.filter((tile) => !tile.offline && (single ? tile === active : !hidden.has(tile.serial)));
  const candidates = visible.filter((tile) => !tile.videoError);
  const priority = (tile: Tile) => tile === active ? 2 : tile.video ? 1 : 0;
  const live = mode === "video" ? candidates.sort((a, b) => priority(b) - priority(a)).slice(0, 2) : [];
  return tiles.map((tile) => !visible.includes(tile) ? "paused" : live.includes(tile) ? "video" : "snapshots");
}

export function attach(device: Emulator, since: number): Tile {
  return { serial: device.serial, transport: device.transport, model: device.model, since, offline: false };
}

export function reconnect(tile: Tile, device: Emulator, since: number): Tile {
  return tile.offline && tile.serial === device.serial ? attach(device, since) : tile;
}

export function settle(tiles: Tile[], devices: Emulator[], wanted: { serial: string; since?: number }[], now: number): Tile[] {
  const device = (serial: string) => devices.find((d) => d.serial === serial);
  const shown = (serial: string) => tiles.some((t) => t.serial === serial);
  const start = (found: Emulator) => attach(found, wanted.find((w) => w.serial === found.serial)?.since ?? now);
  const back = tiles.map((tile) => {
    const found = tile.offline && device(tile.serial);
    return found && found.transport !== tile.transport ? start(found) : tile;
  });
  const first = wanted.map((w) => w.serial).filter((serial) => shown(serial) || device(serial)).slice(0, screenLimit);
  const added = first.flatMap((serial) => (shown(serial) ? [] : [start(device(serial)!)]));
  if (!added.length && back.every((tile, i) => tile === tiles[i])) return tiles;
  const spare = back.filter((t) => !first.includes(t.serial)).sort((a, b) => Number(Boolean(b.offline)) - Number(Boolean(a.offline)));
  const leaving = spare.slice(0, Math.max(0, back.length + added.length - screenLimit));
  return [...back.filter((t) => !leaving.includes(t)), ...added];
}

function current(tile: Tile, session: Tile) {
  return !tile.offline && tile.since === session.since && tile.serial === session.serial && tile.transport === session.transport;
}

export function updateVideo(tile: Tile, session: Tile, result: VideoStats | string | null): Tile {
  if (!current(tile, session)) return tile;
  if (typeof result === "string") return { ...tile, video: undefined, videoError: result };
  return { ...tile, video: result ?? undefined };
}

export function updateTile(tile: Tile, session: Tile, result: Sample): Tile {
  if (!current(tile, session)) return tile;
  if (result === null) return { ...tile, offline: true, video: undefined };
  if (typeof result === "string") return { ...tile, error: result };
  if (!("capturedAt" in result)) {
    return tile.frame ? { ...tile, error: undefined, frame: { ...tile.frame, ...result } } : tile;
  }
  return { ...tile, error: undefined, frame: { ...result, build: result.build ?? tile.frame?.build ?? null } };
}

export function health(tile: Tile, now: number) {
  if (tile.offline) return "Offline";
  if (tile.video) return now - tile.video.at >= 3000 ? "Waiting" : "Live";
  if (tile.error) return tile.frame ? "Stale" : "Unavailable";
  if (!tile.frame) return "Connecting";
  return now - tile.frame.capturedAt >= 5000 ? "Stale" : "Connected";
}

export function tapFrame(tile: Tile, now: number) {
  const at = tile.video?.at ?? tile.frame?.capturedAt;
  const run = tile.frame?.run;
  if (tile.offline || tile.error || (run && !run.done) || at == null || at < tile.since || now - at >= 3000) return null;
  return at;
}

export function stopTarget(tile: Tile) {
  const run = tile.frame?.run;
  if (tile.offline || tile.error || !run?.runId || run.done || run.stopped || run.startedAt <= tile.since ||
    (run.serial ?? run.device) !== tile.serial || (run.device && run.device !== tile.serial)) return null;
  return { serial: tile.serial, transport: tile.transport, runId: run.runId, startedAt: run.startedAt };
}

export function outcome(run?: LabRunning | null) {
  if (!run) return "Idle";
  if (run.stopped) return "Stopped";
  if (run.error) return "Failed";
  if (!run.done) return "Running";
  const results = run.results?.filter((r) => !r.skipped);
  if (!results?.length) return "No verdict";
  return results.every((r) => r.ok) ? "Passed" : "Failed";
}

export function scenario(run?: LabRunning | null) {
  const file = run?.test || run?.matrix || run?.suite || run?.catalog;
  return file?.split("/").pop()?.replace(/\.ya?ml$/, "") || (run ? "Lab run" : "No Lab run");
}

export function labMessages(run: Frame["run"] | undefined) {
  const failure = run?.stepFailure;
  const message = failure && `Step ${failure.step} · ${failure.reason || "Failed"}`;
  const entries = [message, run?.error, ...(run?.warnings ?? []), ...(run?.results ?? []).map((r) => r.error)];
  return [...new Set(entries.filter((entry): entry is string => !!entry))];
}

export function textMismatch(reason?: string | null) {
  const match = reason?.match(/^element matched .+ but its text was ("(?:[^"\\]|\\.)*") \(wanted to equal ("(?:[^"\\]|\\.)*")\)$/);
  if (!match) return null;
  try {
    return { actual: JSON.parse(match[1]) as string, expected: JSON.parse(match[2]) as string };
  } catch {
    return null;
  }
}

export function step(run?: LabRunning | null) {
  if (!run) return "Waiting for Lab";
  if (!run.step) return run.done ? "No step recorded" : run.phase || "Preparing";
  return [`Step ${run.step}`, run.target].filter(Boolean).join(" · ");
}
