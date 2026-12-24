import { useCallback, useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { invoke, isTauri } from "../../lib/tauri";
import { qError } from "../../lib/query";
import { attach, reconnect, screenLimit, screenSources, updateTile, updateVideo, type Emulator, type Mode, type Sample, type Tile } from "./canvas";
import type { VideoStats } from "./video";
import { demoDevices, demoFrame } from "./demo";

function useSampler(tile: Tile | undefined, visible: boolean, receive: (session: Tile, result: Sample) => void) {
  const { serial, transport, since, offline, model } = tile ?? {};
  const observeOnly = !!tile?.video || (!visible && !!tile?.frame);
  useEffect(() => {
    if (!serial || !transport || since == null || offline) return;
    const session = attach({ serial, transport, model: model ?? "" }, since);
    let stopped = false;
    let timer: number;
    let getBuild = true;
    async function sample() {
      try {
        const frame = isTauri
          ? await invoke<Sample>(observeOnly ? "canvas_observe" : "canvas_frame", { serial, transport, since, getBuild })
          : demoFrame(session);
        if (stopped) return;
        receive(session, frame);
        if (!frame) return;
        getBuild = false;
      } catch (error) {
        if (stopped) return;
        receive(session, qError(error) ?? "Screen unavailable");
      }
      timer = window.setTimeout(sample, 1500);
    }
    void sample();
    return () => {
      stopped = true;
      window.clearTimeout(timer);
    };
  }, [serial, transport, since, model, offline, receive, observeOnly]);
}

const noneHidden = new Set<string>();

export function useCanvas(focused: boolean, wanted: { serial: string; since?: number }[]) {
  const [hidden, setHidden] = useState(noneHidden);
  const [tiles, setTiles] = useState<Tile[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now);
  const [mode, setMode] = useState<Mode>("snapshots");
  const report = useCallback((session: Tile, result: VideoStats | string | null) => {
    setTiles((current) => current.map((tile) => updateVideo(tile, session, result)));
  }, []);
  function changeMode(next: Mode) {
    if (mode === next) return;
    setMode(next);
    setTiles((current) => current.map((tile) => ({ ...tile, video: undefined, videoError: undefined })));
  }
  function retryVideo(serial: string) {
    setTiles((current) => current.map((tile) => tile.serial === serial ? { ...tile, videoError: undefined } : tile));
  }
  const devices = useQuery({
    queryKey: ["canvas-devices"],
    queryFn: () => isTauri ? invoke<Emulator[]>("canvas_devices") : Promise.resolve(demoDevices),
    refetchInterval: 2000, staleTime: 0, gcTime: 0, retry: false,
  });
  const receive = useCallback((session: Tile, result: Sample) => {
    setTiles((current) => current.map((tile) => updateTile(tile, session, result)));
  }, []);
  const active = tiles.find((tile) => tile.serial === selected) ?? tiles[0];
  const sources = screenSources(tiles, active, mode, focused, hidden);
  useSampler(tiles[0], sources[0] !== "paused", receive);
  useSampler(tiles[1], sources[1] !== "paused", receive);
  useSampler(tiles[2], sources[2] !== "paused", receive);
  useSampler(tiles[3], sources[3] !== "paused", receive);

  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);

  const available = (devices.data ?? []).filter((d) => !tiles.some((t) => t.serial === d.serial));
  const arriving = wanted.filter((w) => available.some((d) => d.serial === w.serial));
  if (arriving.length && tiles.length < screenLimit) {
    const devices = arriving.map((w) => attach(available.find((d) => d.serial === w.serial)!, w.since ?? now));
    setTiles([...tiles, ...devices].slice(0, screenLimit));
  }
  function reattach(tile: Tile) {
    const back = tile.offline && !devices.error ? devices.data?.find((d) => d.serial === tile.serial) : undefined;
    return back && (() => {
      const at = Date.now();
      setTiles((current) => current.map((t) => reconnect(t, back, at)));
    });
  }
  function stop(serial: string) {
    setTiles((current) => current.filter((t) => t.serial !== serial));
    if (selected === serial) setSelected(null);
  }
  return { tiles, now, available, devices, stop, select: setSelected, mode, changeMode, report, retryVideo, reattach,
    setHidden, source: (tile: Tile) => sources[tiles.indexOf(tile)] };
}
