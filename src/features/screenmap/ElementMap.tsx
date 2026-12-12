import clsx from "clsx";
import { Smartphone } from "lucide-react";
import type { Screen } from "./types";

export function ElementMap({ screen }: { screen: Screen }) {
  const bounded = screen.elements.filter((element) => element.bounds);
  if (!bounded.length) {
    return (
      <span className="flex h-full flex-col items-center justify-center gap-2 px-3 text-center text-[11px] text-muted">
        <Smartphone size={24} strokeWidth={1.4} />
        {screen.visits ? "No screenshot" : "Not visited"}
      </span>
    );
  }
  return (
    <span className="relative block h-full w-full bg-surface" aria-label={`Tap locations on ${screen.name}`}>
      {bounded.map(
        ({ id, kind, bounds, taps }) =>
          bounds && (
            <span
              key={`${kind}:${id}`}
              title={`${id} · ${taps} taps`}
              data-location={id}
              className={clsx(
                "absolute grid place-items-center overflow-hidden rounded-[5px] border text-[10px] font-semibold tabular-nums",
                taps ? "border-accent/50 bg-accent/15 text-accent" : "border-dashed border-muted/60 bg-surface-2 text-muted",
              )}
              style={{ left: `${bounds[0] * 100}%`, top: `${bounds[1] * 100}%`, width: `${bounds[2] * 100}%`, height: `${bounds[3] * 100}%` }}
            >
              {taps > 0 && bounds[2] > 0.1 && bounds[3] >= 0.05 && taps}
            </span>
          ),
      )}
    </span>
  );
}
