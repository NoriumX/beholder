import { formatBytes, formatMs } from "../../lib/format";
import type { ScreenStat } from "../metrics/report";
import { useEffect, useMemo, useRef, useState } from "react";
import clsx from "clsx";
import { Maximize, Minus, Plus } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { useScreenshot } from "../../queries/screenmap";
import { ElementMap } from "./ElementMap";
import type { ScreenChecks } from "./labChecks";
import { layoutScreenMap, NODE_HEIGHT, NODE_WIDTH, SHOT_HEIGHT } from "./layout";
import type { PlacedEdge } from "./layout";
import { isNewThisSession, plural, tappedElements } from "./summary";
import type { RouteChecks } from "./navigation";
import type { Screen, ScreenMap, Transition } from "./types";

const NEUTRAL = "color-mix(in srgb, var(--muted) 55%, var(--line))";
const GLOW = "drop-shadow(0 0 3px var(--accent))";

function visitsLabel(screen: Screen): string {
  return screen.visits === 0 ? "not visited" : plural(screen.visits, "visit");
}

function metaLine(screen: Screen): string {
  if (screen.visits === 0) return "declared in source";
  return `${plural(screen.visits, "visit")} · ${tappedElements(screen)} tapped`;
}

function ScreenNode({
  metric,
  app,
  screen,
  x,
  y,
  selected,
  order,
  dimmed,
  isNew,
  check,
  onSelect,
}: {
  app: string;
  metric?: ScreenStat;
  screen: Screen;
  x: number;
  y: number;
  selected: boolean;
  order: number;
  dimmed: boolean;
  isNew: boolean;
  check?: ScreenChecks["label"];
  onSelect: (name: string) => void;
}) {
  const shot = useScreenshot(app, screen.name, screen.lastSeen).data;
  return (
    <button
      type="button"
      aria-label={`${screen.name}, ${visitsLabel(screen)}${check ? ", " + check : ""}`}
      aria-pressed={selected}
      title={screen.name}
      onClick={() => onSelect(screen.name)}
      className={clsx(
        "press focus-ring absolute flex flex-col overflow-hidden rounded-[12px] border text-left shadow-[var(--shadow-2)] hover:border-accent",
        screen.visits === 0 ? "border-dashed border-muted/60 bg-transparent text-muted" : "border-line bg-surface-2 text-txt",
        selected && "ring-2 ring-accent",
        order > 0 && !selected && "border-accent",
      )}
      style={{ left: x, top: y, width: NODE_WIDTH, height: NODE_HEIGHT, opacity: dimmed ? 0.28 : 1 }}
    >
      <span className="relative block w-full shrink-0 border-b border-line bg-surface" style={{ height: SHOT_HEIGHT }}>
        {metric ? <span className="flex h-full flex-col justify-center gap-2 px-3 text-left tabular-nums">
          <span className="text-[12px] text-muted">{metric.loaded_ms == null ? "Per visit" : "Network load"}</span>
          <strong className="text-[17px]">{metric.loaded_ms == null ? formatBytes(metric.wire_bytes_per_visit) : formatMs(metric.loaded_ms)}</strong>
          <span className="text-[12px]">{metric.requests_per_visit} req / visit</span>
          {!!metric.failed && <span className="text-[12px] font-medium text-danger">{metric.failed} failed</span>}
        </span> : shot != null ? <img src={shot} alt="" className="h-full w-full object-cover object-top" /> : <ElementMap screen={screen} />}
        {check && (
          <span className={clsx("absolute bottom-2 left-2 rounded-md bg-surface px-2 py-1 text-[11px] font-semibold shadow-[var(--shadow-2)]",
            check === "Value checked" ? "text-ok" : check === "Visibility only" ? "text-accent" : "text-warn")}>
            {check}
          </span>
        )}
        {order > 0 && (
          <span
            className="anim-pop-in absolute left-2 top-2 grid size-6 place-items-center rounded-full bg-accent text-[12px] font-semibold text-accent-fg shadow-[var(--shadow-2)]"
            style={{ animationDelay: `${Math.min(order - 1, 6) * 55}ms` }}
          >
            {order}
          </span>
        )}
        {isNew && (
          <span className="absolute right-1.5 top-1.5 rounded-full bg-accent px-1.5 py-0.5 text-[10px] font-semibold leading-none text-accent-fg">
            New
          </span>
        )}
      </span>
      <span className="flex w-full flex-1 flex-col justify-center px-2.5">
        <span className="w-full truncate text-[12px] font-medium">{screen.name}</span>
        <span className="w-full truncate text-[11px] text-muted">{metric ? plural(metric.visits, "visit") : metaLine(screen)}</span>
      </span>
    </button>
  );
}

function Chevron({ x, y, angle, color, glow }: { x: number; y: number; angle: number; color: string; glow: boolean }) {
  return (
    <path
      d="M -6 -4.5 L 0 0 L -6 4.5"
      fill="none"
      strokeWidth={2}
      strokeLinecap="round"
      strokeLinejoin="round"
      transform={`translate(${x} ${y}) rotate(${angle})`}
      style={{ stroke: color, filter: glow ? GLOW : undefined }}
    />
  );
}

function EdgeLines({ edge, touches, dimmed }: { edge: PlacedEdge; touches: boolean; dimmed: boolean }) {
  const twoWay = edge.back !== null;
  const color = touches ? "var(--accent)" : NEUTRAL;
  return (
    <g data-edge={`${edge.transition.from}>${edge.transition.to}`} style={{ opacity: dimmed ? 0.28 : 1 }}>
      <path
        d={edge.d}
        fill="none"
        strokeWidth={2}
        strokeLinecap="round"
        style={{ stroke: edge.seen ? color : NEUTRAL, opacity: touches ? 1 : edge.seen ? 0.55 : 0.7 }}
        strokeDasharray={edge.seen ? undefined : "2 7"}
      />
      {edge.seen && !twoWay && (
        <path
          d={edge.d}
          fill="none"
          strokeWidth={2.5}
          strokeLinecap="round"
          strokeDasharray="2 12"
          className="screen-flow"
          style={{ stroke: touches ? "var(--accent)" : "var(--muted)", filter: touches ? GLOW : undefined }}
        />
      )}
      {!twoWay && <circle cx={edge.start.x} cy={edge.start.y} r={3.5} style={{ fill: color }} />}
      <Chevron x={edge.end.x} y={edge.end.y} angle={edge.endAngle} color={color} glow={touches && edge.seen} />
      {twoWay && <Chevron x={edge.start.x} y={edge.start.y} angle={edge.startAngle + 180} color={color} glow={touches && edge.seen} />}
    </g>
  );
}

function Pill({ edge, routes, text, x, y, active, dimmed }: {
  edge: Transition; routes?: RouteChecks; text: string; x: number; y: number; active: boolean; dimmed: boolean;
}) {
  const route = routes?.get(edge);
  const label = route ? (route.size ? "Checked" : "Needs test") : text;
  const title = route ? `${edge.from} → ${edge.to} · ${label} · ${text}` : text;
  return (
    <span
      title={title}
      aria-label={route ? title : undefined}
      className={clsx(
        "pointer-events-none absolute z-10 max-w-[132px] -translate-x-1/2 -translate-y-1/2 truncate rounded-[10px] px-2 py-[2px] font-mono text-[10px] leading-[14px]",
        route
          ? clsx("bg-surface font-semibold shadow-[var(--shadow-2)] ring-1 ring-current/30", route.size ? "text-ok" : "text-warn")
          : active
          ? "bg-accent font-semibold text-accent-fg shadow-[0_0_0_1px_var(--accent),0_1px_3px_rgb(0_0_0/0.28)]"
          : "bg-surface-2 text-muted shadow-[inset_0_0_0_1px_var(--line),0_1px_3px_rgb(0_0_0/0.28)]",
      )}
      style={{ left: x, top: y, opacity: dimmed ? 0.28 : 1 }}
    >
      {label}
    </span>
  );
}

export function ScreenGraph({
  metrics,
  map,
  checks,
  routes,
  selected,
  matches,
  path,
  sessionStartedAt,
  onSelect,
}: {
  map: ScreenMap;
  metrics?: Map<string, ScreenStat>;
  checks?: Map<string, ScreenChecks>;
  routes?: RouteChecks;
  selected: string | null;
  matches: Set<string>;
  path: string[];
  sessionStartedAt: number | null;
  onSelect: (name: string) => void;
}) {
  const layout = useMemo(() => layoutScreenMap(map), [map]);
  const viewport = useRef<HTMLDivElement>(null);
  const [zoom, setZoom] = useState(1);
  const order = new Map(path.map((name, i) => [name, i + 1]));
  const edges = layout.edges.map((edge) => {
    const { from, to } = edge.transition;
    const start = order.get(from);
    const end = order.get(to);
    const forward = start != null && end === start + 1;
    const backward = edge.back != null && end != null && start === end + 1;
    const touches = Boolean(forward || backward || (!path.length && (selected === from || selected === to)));
    const gap = (selected === from && routes?.get(edge.transition)?.size === 0) ||
      (selected === to && edge.back && routes?.get(edge.back)?.size === 0);
    const dimmed = !touches && !gap && ((!matches.has(from) && !matches.has(to)) || path.length > 1);
    return { edge, touches, dimmed, forward, backward, key: JSON.stringify([from, to]) };
  });
  useEffect(() => {
    if (selected) viewport.current?.querySelector('[aria-pressed="true"]')?.scrollIntoView({ block: "nearest", inline: "center" });
  }, [selected, zoom]);
  function fit() {
    const el = viewport.current;
    if (el) setZoom(Math.min(1, el.clientWidth / layout.width, (el.clientHeight - 54) / layout.height));
  }
  return (
    <div className="map-canvas relative min-h-0 min-w-0 flex-1">
      <div
        ref={viewport}
        role="region"
        aria-label="Screen graph"
        tabIndex={0}
        className="focus-ring grid h-full scroll-pb-14 overflow-auto pb-14 motion-safe:scroll-smooth"
      >
        <div className="relative m-auto" style={{ width: layout.width, height: layout.height, zoom }}>
          <svg width={layout.width} height={layout.height} className="absolute inset-0" aria-hidden="true">
            {edges.map(({ key, edge, touches, dimmed }) => (
              <EdgeLines key={key} edge={edge} touches={touches} dimmed={dimmed} />
            ))}
          </svg>
          {layout.nodes.map(({ screen, x, y }) => (
            <ScreenNode
              key={screen.name}
              app={map.app}
              screen={screen}
              metric={metrics?.get(screen.name)}
              check={checks?.get(screen.name)?.label}
              x={x}
              y={y}
              selected={selected === screen.name}
              order={order.get(screen.name) ?? 0}
              dimmed={!matches.has(screen.name) && !order.has(screen.name)}
              isNew={isNewThisSession(screen, sessionStartedAt)}
              onSelect={onSelect}
            />
          ))}
          {edges.map(({ key, edge, dimmed, forward, backward }) => {
            return (
              <div key={key}>
                <Pill edge={edge.transition} routes={routes} text={edge.label} x={edge.anchor.x} y={edge.anchor.y} active={forward} dimmed={dimmed} />
                {edge.back && edge.backLabel != null && (
                  <Pill edge={edge.back} routes={routes} text={edge.backLabel} x={edge.anchor.x} y={edge.anchor.y + 20} active={backward} dimmed={dimmed} />
                )}
              </div>
            );
          })}
        </div>
      </div>
      <div className="absolute bottom-3 left-3 flex items-center gap-0.5 rounded-[10px] bg-surface p-1 shadow-[var(--shadow-2)] ring-1 ring-line">
        <Button size="icon" icon={Minus} aria-label="Zoom out" disabled={zoom <= 0.25} onClick={() => setZoom(Math.max(0.25, zoom - 0.15))} />
        <button
          type="button"
          aria-label="Actual size"
          title="Actual size"
          onClick={() => setZoom(1)}
          className="focus-ring w-12 rounded-md py-1 text-[11px] tabular-nums hover:bg-surface-2"
        >
          {zoom === 1 ? "1×" : `${Math.round(zoom * 100)}%`}
        </button>
        <Button size="icon" icon={Plus} aria-label="Zoom in" disabled={zoom >= 1.6} onClick={() => setZoom(Math.min(1.6, zoom + 0.15))} />
        <span className="mx-1 h-4 w-px bg-line" />
        <Button size="icon" icon={Maximize} aria-label="Fit map" title="Fit map" onClick={fit} />
      </div>
    </div>
  );
}
