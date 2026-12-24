import { useEffect, useRef } from "react";
import { attach, health, type Mode, type Tile } from "./canvas";
import { playVideo, type VideoStats } from "./video";

interface ScreenProps {
  tile: Tile;
  now: number;
  mode: Mode;
  report: (session: Tile, result: VideoStats | string | null) => void;
}

export function Screen({ tile, now, mode, report }: ScreenProps) {
  const ref = useRef<HTMLCanvasElement>(null);
  const { serial, transport, since, model, offline, frame, videoError } = tile;
  const enabled = mode === "video" && !videoError && !offline && !!frame;
  const state = health(tile, now);
  useEffect(() => {
    if (!enabled || !ref.current) return;
    const session = attach({ serial, transport, model }, since);
    const stop = playVideo(ref.current, serial, transport, (result) => report(session, result));
    return () => {
      stop?.();
      report(session, null);
    };
  }, [enabled, serial, transport, model, since, report]);

  return (
    <span className="relative flex min-h-0 w-full flex-1 items-center justify-center overflow-hidden bg-bg p-3">
      {frame && !tile.video && (
        <img className="h-full min-h-0 w-full object-contain" src={frame.src} draggable={false}
          alt={`Snapshot of ${serial}`} />
      )}
      {enabled && (
        <canvas ref={ref} aria-label={`Live screen of ${serial}`}
          className={tile.video ? "h-full min-h-0 w-full object-contain" : "absolute h-px w-px opacity-0"} />
      )}
      {state !== "Connected" && state !== "Live" && (
        <span className="absolute inset-0 grid place-items-center bg-bg/65">
          <span className="rounded-md border border-line bg-surface px-3 py-1.5 font-medium">
            {state}{frame && !tile.video ? " · Last snapshot" : ""}
          </span>
        </span>
      )}
    </span>
  );
}
