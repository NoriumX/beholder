import type { Screen, ScreenMap, Transition } from "./types";

export const NODE_WIDTH = 144;
export const SHOT_HEIGHT = 288;
export const NODE_HEIGHT = SHOT_HEIGHT + 44;
const COLUMN_GAP = 136;
const ROW_GAP = 72;
const PADDING = 16;
const LOOP = 44;
const GRID_COLUMNS = 4;

export interface PlacedScreen {
  screen: Screen;
  x: number;
  y: number;
}

export interface PlacedEdge {
  transition: Transition;
  back: Transition | null;
  d: string;
  start: { x: number; y: number };
  end: { x: number; y: number };
  startAngle: number;
  endAngle: number;
  label: string;
  backLabel: string | null;
  anchor: { x: number; y: number };
  seen: boolean;
}

export interface ScreenLayout {
  nodes: PlacedScreen[];
  edges: PlacedEdge[];
  width: number;
  height: number;
}

function column(index: number): number {
  return PADDING + index * (NODE_WIDTH + COLUMN_GAP);
}

function row(index: number): number {
  return PADDING + index * (NODE_HEIGHT + ROW_GAP);
}

function rankColumns(screens: Screen[], transitions: Transition[]): Screen[][] {
  const byName = new Map(screens.map((s) => [s.name, s]));
  const next = new Map<string, string[]>();
  const incoming = new Set<string>();
  for (const { from, to } of transitions) {
    next.set(from, [...(next.get(from) ?? []), to]);
    incoming.add(to);
  }
  const roots = [...screens].sort(
    (a, b) =>
      Number(incoming.has(a.name)) - Number(incoming.has(b.name)) ||
      b.visits - a.visits ||
      a.name.localeCompare(b.name),
  );
  const placed = new Set<string>();
  const columns: Screen[][] = [];
  for (const root of roots) {
    if (placed.has(root.name) || (!next.has(root.name) && !incoming.has(root.name))) continue;
    placed.add(root.name);
    const queue = [{ screen: root, rank: 0 }];
    for (const { screen, rank } of queue) {
      (columns[rank] ??= []).push(screen);
      for (const name of next.get(screen.name) ?? []) {
        const target = byName.get(name);
        if (!target || placed.has(name)) continue;
        placed.add(name);
        queue.push({ screen: target, rank: rank + 1 });
      }
    }
  }
  return columns;
}

interface Point {
  x: number;
  y: number;
}

interface EdgeGeometry {
  d: string;
  start: Point;
  end: Point;
  startAngle: number;
  endAngle: number;
  mid: Point;
}

function cubicMid(p0: Point, p1: Point, p2: Point, p3: Point): Point {
  return {
    x: (p0.x + 3 * p1.x + 3 * p2.x + p3.x) / 8,
    y: (p0.y + 3 * p1.y + 3 * p2.y + p3.y) / 8,
  };
}

function edgeGeometry(from: PlacedScreen, to: PlacedScreen): EdgeGeometry {
  if (to.x > from.x) {
    const start = { x: from.x + NODE_WIDTH, y: from.y + NODE_HEIGHT / 2 };
    const end = { x: to.x, y: to.y + NODE_HEIGHT / 2 };
    const bend = COLUMN_GAP / 2;
    const c1 = { x: start.x + bend, y: start.y };
    const c2 = { x: end.x - bend, y: end.y };
    return {
      d: `M ${start.x} ${start.y} C ${c1.x} ${c1.y}, ${c2.x} ${c2.y}, ${end.x} ${end.y}`,
      start,
      end,
      startAngle: 0,
      endAngle: 0,
      mid: cubicMid(start, c1, c2, end),
    };
  }
  const x2 = to.x + NODE_WIDTH / 2 + COLUMN_GAP / 4;
  const start = { x: from.x + NODE_WIDTH / 2, y: from.y + NODE_HEIGHT };
  const end = { x: x2, y: to.y + NODE_HEIGHT };
  const low = Math.max(start.y, end.y) + LOOP;
  const c1 = { x: start.x, y: low };
  const c2 = { x: x2, y: low };
  return {
    d: `M ${start.x} ${start.y} C ${c1.x} ${c1.y}, ${c2.x} ${c2.y}, ${end.x} ${end.y}`,
    start,
    end,
    startAngle: 90,
    endAngle: -90,
    mid: cubicMid(start, c1, c2, end),
  };
}

export const AUTO_LABEL = "auto";
export const UNSEEN_LABEL = "not seen";

export function edgeLabel(transition: Transition): string {
  if (transition.count === 0) return UNSEEN_LABEL;
  let top: { element: string; count: number } | null = null;
  for (const via of transition.via) {
    if (top === null || via.count > top.count) top = via;
  }
  return top?.element ?? AUTO_LABEL;
}

function pairEdges(links: Transition[]): { transition: Transition; back: Transition | null }[] {
  const pairs = new Map<string, { transition: Transition; back: Transition | null }>();
  for (const link of links) {
    const reverse = pairs.get(JSON.stringify([link.to, link.from]));
    if (reverse && link.from !== link.to) reverse.back = link;
    else pairs.set(JSON.stringify([link.from, link.to]), { transition: link, back: null });
  }
  return [...pairs.values()];
}

export function layoutScreenMap(map: ScreenMap): ScreenLayout {
  const known = new Set(map.screens.map((s) => s.name));
  const links = map.transitions.filter((t) => known.has(t.from) && known.has(t.to));
  const columns = rankColumns(map.screens, links);
  const nodes: PlacedScreen[] = columns.flatMap((screens, x) =>
    screens.map((screen, y) => ({ screen, x: column(x), y: row(y) })),
  );
  const placed = new Set(nodes.map((n) => n.screen.name));
  const top = Math.max(0, ...columns.map((c) => c.length));
  const gridColumns = Math.max(GRID_COLUMNS, columns.length);
  map.screens
    .filter((s) => !placed.has(s.name))
    .forEach((screen, i) => {
      nodes.push({ screen, x: column(i % gridColumns), y: row(top + Math.floor(i / gridColumns)) });
    });
  const at = new Map(nodes.map((n) => [n.screen.name, n]));
  return {
    nodes,
    edges: pairEdges(links).map(({ transition, back }) => {
      const [from, to] = [at.get(transition.from)!, at.get(transition.to)!];
      const flip = back !== null && to.x < from.x;
      const primary = flip ? back : transition;
      const other = flip ? transition : back;
      const geometry = flip ? edgeGeometry(to, from) : edgeGeometry(from, to);
      return {
        transition: primary,
        back: other,
        d: geometry.d,
        start: geometry.start,
        end: geometry.end,
        startAngle: geometry.startAngle,
        endAngle: geometry.endAngle,
        label: edgeLabel(primary),
        backLabel: other ? edgeLabel(other) : null,
        anchor: geometry.mid,
        seen: primary.count > 0 || (other?.count ?? 0) > 0,
      };
    }),
    width: Math.max(0, ...nodes.map((n) => n.x + NODE_WIDTH)) + PADDING,
    height: Math.max(0, ...nodes.map((n) => n.y + NODE_HEIGHT)) + PADDING + LOOP,
  };
}
