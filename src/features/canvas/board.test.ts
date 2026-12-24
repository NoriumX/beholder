import { describe, expect, it } from "vitest";
import { curve, fit, move, onScreen, scaleAt } from "./board";

const node = { x: 300, y: 200, width: 200, height: 400 };

describe("freeform canvas", () => {
  it("separates the incoming arrow from the next step on the same edge", () => {
    const first = { x: 0, y: 0, width: 232, height: 126 };
    const second = { ...first, x: 294, y: 112 };
    const third = { ...first, y: 224 };
    const incoming = curve(first, second);
    const outgoing = curve(second, third);
    expect(incoming.x2).toBe(outgoing.x1);
    expect(outgoing.y1 - incoming.y2).toBeGreaterThan(16);
    expect(curve(first, { ...first, x: 294 })).toMatchObject({ y1: 63, y2: 63 });
  });

  it("keeps a partially visible screen active at the edge of the viewport", () => {
    expect(onScreen(node, { x: -249, y: 0, zoom: 0.5 }, 300, 500)).toBe(true);
    expect(onScreen(node, { x: -250, y: 0, zoom: 0.5 }, 300, 500)).toBe(false);
    expect(onScreen(node, { x: 0, y: 300, zoom: 1 }, 400, 500)).toBe(false);
  });

  it("keeps the world point under the cursor when zooming and at the limits", () => {
    const start = { x: 34, y: -140, zoom: 0.8 };
    const cursor = { x: 320, y: 450 };
    for (const factor of [0.01, 1.2, 10]) {
      const next = scaleAt(start, cursor, factor);
      expect((cursor.x - next.x) / next.zoom).toBeCloseTo((cursor.x - start.x) / start.zoom);
      expect((cursor.y - next.y) / next.zoom).toBeCloseTo((cursor.y - start.y) / start.zoom);
      expect(next.zoom).toBeGreaterThanOrEqual(0.05);
      expect(next.zoom).toBeLessThanOrEqual(3);
    }
  });

  it("converts drag movement to board coordinates and fits negative positions", () => {
    const moved = { ...node, ...move(node, { x: -400, y: -200 }, 0.5) };
    expect(moved).toMatchObject({ x: -500, y: -200 });
    const { x, y, zoom } = fit([moved, node], 800, 500);
    expect(moved.x * zoom + x).toBeGreaterThan(0);
    expect(moved.y * zoom + y).toBeGreaterThan(0);
    expect((node.x + node.width) * zoom + x).toBeLessThan(800);
    expect((node.y + node.height) * zoom + y).toBeLessThan(460);
    expect(curve(moved, node)).toMatchObject({ x1: -300, x2: 300 });
    expect(curve(node, moved)).toMatchObject({ x1: 300, x2: -300 });
  });
});
