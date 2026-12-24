import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Hand, Maximize, Minus, MousePointer2, Plus, RotateCcw } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { curve, extent, fit, move, onScreen, scaleAt, type Camera, type Frame, type Point } from "./board";

export interface BoardItem extends Frame { id: string; content: ReactNode }
export interface BoardLink { from: string; to: string; evidence?: boolean }
interface Drag extends Point { id?: string; origin: Point; camera: Camera; pointer: number }

export function CanvasBoard({ items, links = [], selected, focused = false, onHidden }: {
  items: BoardItem[]; links?: BoardLink[]; selected?: string; focused?: boolean;
  onHidden?: (ids: Set<string>) => void;
}) {
  const root = useRef<HTMLDivElement>(null);
  const dragging = useRef<Drag | null>(null);
  const moved = useRef(false);
  const marker = useId();
  const [hand, setHand] = useState(false);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const [positions, setPositions] = useState(new Map<string, Point>());
  const [overview, setOverview] = useState<Camera | null>(null);
  const [detail, setDetail] = useState<Camera | null>(null);
  const [manual, setManual] = focused ? [detail, setDetail] : [overview, setOverview];
  useEffect(() => { if (!focused) setDetail(null); }, [focused]);
  const nodes = items.map((item) => ({ ...item, ...positions.get(item.id) }));
  const lookup = new Map(nodes.map((n) => [n.id, n]));
  const camera = manual ?? fit(nodes, size.width, size.height);
  const { x, y, zoom } = camera;
  const hidden = onHidden && size.width && size.height
    ? JSON.stringify(nodes.filter((n) => !onScreen(n, camera, size.width, size.height)).map((n) => n.id)) : "[]";
  useEffect(() => { onHidden?.(new Set<string>(JSON.parse(hidden))); }, [hidden, onHidden]);
  const center = { x: size.width / 2, y: size.height / 2 };
  const area = extent([...nodes, { x: -x / zoom, y: -y / zoom, width: size.width / zoom, height: size.height / zoom }]);
  const zoomBy = (factor: number) => setManual(scaleAt(camera, center, factor));

  useEffect(() => {
    const el = root.current!;
    const observer = new ResizeObserver(() => setSize({ width: el.clientWidth, height: el.clientHeight }));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    const el = root.current!;
    function wheel(event: WheelEvent) {
      event.preventDefault();
      const rect = el.getBoundingClientRect();
      const point = { x: event.clientX - rect.left, y: event.clientY - rect.top };
      const factor = Math.exp(-event.deltaY * (event.ctrlKey ? 0.01 : event.deltaMode ? 0.05 : 0.002));
      setManual((prev) => scaleAt(prev ?? { x, y, zoom }, point, factor));
    }
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, [x, y, zoom]);

  return (
    <div className="relative min-h-0 min-w-0 flex-1 overflow-hidden bg-bg">
      <div ref={root} tabIndex={0} role="region" aria-label="Canvas workspace"
        className="focus-ring absolute inset-0 touch-none select-none overflow-hidden cursor-grab active:cursor-grabbing"
        style={{ backgroundImage: "radial-gradient(circle, color-mix(in srgb, var(--muted) 34%, transparent) 1px, transparent 1.2px)",
          backgroundSize: `${Math.max(10, 22 * zoom)}px ${Math.max(10, 22 * zoom)}px`, backgroundPosition: `${x}px ${y}px` }}
        onPointerDown={(e) => {
          if (e.button !== 0 && e.button !== 1) return;
          const el = e.target as HTMLElement;
          if (el.closest("[data-fixed]")) return;
          const id = !hand && !focused && e.button === 0 ? el.closest<HTMLElement>("[data-node]")?.dataset.node : undefined;
          const node = id ? lookup.get(id) : null;
          moved.current = false;
          dragging.current = { id, camera, pointer: e.pointerId, origin: { x: node?.x ?? x, y: node?.y ?? y }, x: e.clientX, y: e.clientY };
          el.setPointerCapture(e.pointerId);
        }}
        onPointerMove={(e) => {
          const drag = dragging.current;
          if (!drag || drag.pointer !== e.pointerId) return;
          const delta = { x: e.clientX - drag.x, y: e.clientY - drag.y };
          if (!moved.current && Math.hypot(delta.x, delta.y) < 4) return;
          moved.current = true;
          if (drag.id) {
            setManual(drag.camera);
            const next = move(drag.origin, delta, drag.camera.zoom);
            setPositions((prev) => new Map(prev).set(drag.id!, next));
          } else setManual({ ...drag.camera, ...move(drag.origin, delta, 1) });
        }}
        onLostPointerCapture={() => { dragging.current = null; }}
        onClickCapture={(e) => {
          if (e.detail && moved.current) { e.stopPropagation(); moved.current = false; }
        }}
        onKeyDown={(e) => {
          if (e.key === "+" || e.key === "=") zoomBy(1.2);
          else if (e.key === "-") zoomBy(1 / 1.2);
          else if (e.key === "0") setManual(null);
          else if (e.key.startsWith("Arrow")) {
            const dx = e.key === "ArrowRight" ? 40 : e.key === "ArrowLeft" ? -40 : 0;
            const dy = e.key === "ArrowDown" ? 40 : e.key === "ArrowUp" ? -40 : 0;
            const id = (e.target as HTMLElement).closest<HTMLElement>("[data-node]")?.dataset.node;
            const node = id && lookup.get(id);
            if (node && !focused && e.shiftKey) {
              setManual(camera);
              setPositions(new Map(positions).set(node.id, move(node, { x: dx, y: dy }, zoom)));
            } else setManual({ x: x - dx, y: y - dy, zoom });
          } else return;
          e.preventDefault();
        }}>
        <div className="pointer-events-none absolute origin-top-left" style={{ transform: `translate(${x}px,${y}px) scale(${zoom})` }}>
          <svg width="1" height="1" className="absolute overflow-visible" aria-hidden="true">
            <defs><marker id={marker} markerWidth="8" markerHeight="8" refX="7" refY="4" orient="auto"><path d="M0 0L8 4L0 8Z" fill="var(--accent)" /></marker></defs>
            {links.map(({ from, to, evidence }, i) => {
              const a = lookup.get(from), b = lookup.get(to);
              if (!a || !b) return null;
              const { d, x1, y1, x2, y2 } = curve(a, b);
              const color = evidence ? "var(--warn)" : "var(--accent)";
              return <g key={i}>
                <path d={d} stroke={color} strokeWidth="2" strokeOpacity={evidence ? 0.72 : 1}
                  fill="none" strokeDasharray={evidence ? "5 5" : undefined} markerEnd={evidence ? undefined : `url(#${marker})`} />
                <circle cx={x1} cy={y1} r="5" fill={color} />
                {evidence && <circle cx={x2} cy={y2} r="5" fill={color} />}
              </g>;
            })}
          </svg>
          {nodes.map((n) => <div key={n.id} data-node={n.id}
            className={hand ? "absolute" : "pointer-events-auto absolute cursor-grab active:cursor-grabbing"}
            style={{ left: n.x, top: n.y, width: n.width, height: n.height, zIndex: selected === n.id ? 1 : 0 }}>
            {n.content}
          </div>)}
        </div>
      </div>
      <div className="absolute bottom-4 left-1/2 flex -translate-x-1/2 items-center gap-0.5 rounded-xl border border-line bg-surface p-1 shadow-[var(--shadow-2)]">
        <Button size="icon" icon={MousePointer2} aria-label="Select and move" title="Select and move" aria-pressed={!hand} className={!hand ? "bg-accent/20 text-accent!" : ""} onClick={() => setHand(false)} />
        <Button size="icon" icon={Hand} aria-label="Pan canvas" title="Pan canvas" aria-pressed={hand} className={hand ? "bg-accent/20 text-accent!" : ""} onClick={() => setHand(true)} />
        <span className="mx-1 h-4 w-px bg-line"/>
        <Button size="icon" icon={Minus} aria-label="Zoom out" onClick={() => zoomBy(1 / 1.2)} />
        <button type="button" className="focus-ring w-12 text-xs tabular-nums" title="Actual size" onClick={() => zoomBy(1 / zoom)}>{Math.round(zoom * 100)}%</button>
        <Button size="icon" icon={Plus} aria-label="Zoom in" onClick={() => zoomBy(1.2)} />
        <Button size="icon" icon={Maximize} title="Fit to view (0)" aria-label="Fit to view" onClick={() => setManual(null)} />
        <Button size="icon" icon={RotateCcw} title="Restore layout" aria-label="Restore layout" onClick={() => { setManual(null); setPositions(new Map()); }} />
      </div>
      {size.width >= 610 && <svg className="pointer-events-none absolute bottom-3 right-3 h-16 w-28 rounded-lg border border-line bg-surface/90 p-1.5"
        viewBox={`${area.x} ${area.y} ${area.width} ${area.height}`} aria-label="Minimap">
        {nodes.map((n) => <rect key={n.id} x={n.x} y={n.y} width={n.width} height={n.height} rx={12}
          fill={n.id === selected ? "var(--accent)" : "var(--muted)"} opacity={0.7}/>)}
        <rect x={-x / zoom} y={-y / zoom} width={size.width / zoom} height={size.height / zoom}
          stroke="var(--accent)" vectorEffect="non-scaling-stroke" fill="var(--accent)" fillOpacity="0.07" />
      </svg>}
    </div>
  );
}
